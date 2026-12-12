//! Gestione dei dizionari `.tcwl`/`.cwl` e dei file utente `supersede.tcwl` e `scores.tcwl`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use telchar_core::cwl::{
    create_if_missing, load_dictionary, now_unix_secs, parse_supersede, read_to_string_opt,
    write_atomic, DictEntry, ScoresConfig, DEFAULT_SCORES, DEFAULT_SUPERSEDE,
};
use telchar_core::parse_magic_comments;
use telchar_syntax::SyntaxTree;

/// Dizionari sempre caricati, indipendentemente dal preambolo (stessa dotazione di base di
/// TeXstudio: comandi del documento e simboli matematici). Includono ricorsivamente quanto
/// dichiarano con `#include:`. I file mancanti sono ignorati.
pub const DIZIONARI_BASE: &[&str] = &["latex-core", "latex-document", "latex-mathsymbols"];

/// Pacchetti matematici sempre attivi: `\begin{cases}`, `\begin{Bmatrix}`, `\dfrac`... si
/// propongono anche quando `amsmath` e' caricato da una classe o da un file non raggiungibile
/// (classe personale, file in TEXMF, buffer non ancora salvato).
pub const PACCHETTI_SEMPRE_ATTIVI: &[&str] = &["amsmath", "amssymb", "amsfonts"];

/// Nomi dei dizionari da caricare per i `pacchetti` dichiarati: normalizzati, senza doppioni,
/// seguiti da `PACCHETTI_SEMPRE_ATTIVI`.
pub fn elenco_pacchetti_attivi(pacchetti: &[String]) -> Vec<String> {
    let mut visti = HashSet::new();
    let mut out = Vec::new();
    let sempre = PACCHETTI_SEMPRE_ATTIVI.iter().map(|p| (*p).to_string());
    for pkg in pacchetti.iter().cloned().chain(sempre) {
        let nome = normalizza_nome_pacchetto(&pkg);
        if !nome.is_empty() && visti.insert(nome.clone()) {
            out.push(nome);
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct CachedTexMeta {
    pub mtime: Option<SystemTime>,
    pub root_hint: Option<PathBuf>,
    pub packages: Vec<String>,
    pub classes: Vec<String>,
    pub includes: Vec<String>,
}

pub struct CwlState {
    /// Voci del dizionario base (`latex-core.tcwl` + eventuali `#include`).
    pub base_entries: Vec<DictEntry>,
    /// Cache dei dizionari di pacchetto automatici gia' caricati (`nome_pacchetto -> voci`).
    pub package_cache: HashMap<String, Vec<DictEntry>>,
    /// Cache dei dizionari utente (`<config_dir>/user_cwl`) gia' caricati (`nome -> voci`).
    pub user_package_cache: HashMap<String, Vec<DictEntry>>,
    /// Cache su disco dei metadati di preambolo dei file `.tex` esterni (`path -> CachedTexMeta`).
    pub tex_meta_cache: HashMap<PathBuf, CachedTexMeta>,
    /// Cartelle dei dizionari automatici (inclusa `imported` solo se esistente).
    pub auto_dirs: Vec<PathBuf>,
    /// Cartella permanente dei dizionari utente (`<config_dir>/user_cwl`).
    pub user_cwl_dir: PathBuf,
    /// Comandi prioritari da `supersede.tcwl`.
    pub supersede: Vec<String>,
    /// Punteggi `[override]` e frecency `[frequent]` da `scores.tcwl`.
    pub scores: ScoresConfig,
    /// Se `true`, blocca l'aggiornamento automatico dei pesi (`scores.tcwl`).
    pub lock_scores: bool,
    /// Percorso su disco di `supersede.tcwl`.
    pub supersede_path: PathBuf,
    /// Percorso su disco di `scores.tcwl`.
    pub scores_path: PathBuf,
    /// Token per accorpare le scritture di `scores.tcwl` con debounce.
    pub save_token: u64,
}

impl CwlState {
    /// Carica all'avvio dizionario base, dizionari utente, `supersede.tcwl` e `scores.tcwl`,
    /// generando i file utente di default se non esistono ancora.
    pub fn load() -> Self {
        let config_dir = cartella_config_utente();
        let auto_dirs = cartelle_automatiche(&config_dir);
        let user_cwl_dir = config_dir.join("user_cwl");
        let _ = fs::create_dir_all(&user_cwl_dir);

        let supersede_path = config_dir.join("supersede.tcwl");
        let scores_path = config_dir.join("scores.tcwl");

        let supersede_iniziale = trova_file_dizionario(&auto_dirs, "supersede")
            .and_then(|p| read_to_string_opt(&p).ok().flatten())
            .unwrap_or_else(|| DEFAULT_SUPERSEDE.to_string());

        let _ = create_if_missing(&supersede_path, &supersede_iniziale);
        let _ = create_if_missing(&scores_path, DEFAULT_SCORES);

        let supersede_text = read_to_string_opt(&supersede_path)
            .ok()
            .flatten()
            .unwrap_or(supersede_iniziale);
        let supersede = parse_supersede(&supersede_text).commands;

        let scores_text = read_to_string_opt(&scores_path)
            .ok()
            .flatten()
            .unwrap_or_else(|| DEFAULT_SCORES.to_string());
        let scores = ScoresConfig::parse(&scores_text);

        let mut caricati = HashSet::new();
        let mut base_entries: Vec<DictEntry> = Vec::new();
        for nome in DIZIONARI_BASE {
            base_entries.extend(carica_dizionario_ricorsivo(&auto_dirs, nome, &mut caricati));
        }

        let mut state = Self {
            base_entries,
            package_cache: HashMap::new(),
            user_package_cache: HashMap::new(),
            tex_meta_cache: HashMap::new(),
            auto_dirs,
            user_cwl_dir,
            supersede,
            scores,
            lock_scores: false,
            supersede_path,
            scores_path,
            save_token: 0,
        };
        state.ricarica_dizionari_utente();
        state
    }

    /// Ricarica tutti i file `.tcwl` e `.cwl` presenti in `user_cwl_dir`.
    pub fn ricarica_dizionari_utente(&mut self) {
        self.user_package_cache.clear();
        let Ok(entries) = fs::read_dir(&self.user_cwl_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || !ha_estensione_dizionario(&path) {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Ok(dict) = load_dictionary(&path) {
                self.user_package_cache.insert(stem.to_string(), dict.entries);
            }
        }
    }

    /// Crea un nuovo file `.tcwl` vuoto (senza pesi) in `user_cwl_dir` e restituisce il percorso.
    pub fn crea_tcwl_vuoto(&mut self, nome: &str) -> Result<PathBuf, std::io::Error> {
        let stem = nome
            .trim()
            .trim_end_matches(".tcwl")
            .trim_end_matches(".cwl");
        let target = self.user_cwl_dir.join(format!("{stem}.tcwl"));
        if !target.exists() {
            scrivi_atomico(&target, "")?;
        }
        self.ricarica_dizionari_utente();
        Ok(target)
    }

    /// Importa manualmente i file `.tcwl`/`.cwl` da `origine` dentro `user_cwl_dir`,
    /// sovrascrivendo eventuali file con lo stesso nome, e ricarica la cache utente.
    pub fn importa_preset_utente(&mut self, origine: &Path) -> Result<usize, std::io::Error> {
        fs::create_dir_all(&self.user_cwl_dir)?;
        let mut importati = 0usize;

        for entry in fs::read_dir(origine)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() || !ha_estensione_dizionario(&path) {
                continue;
            }
            let Some(file_name) = path.file_name() else {
                continue;
            };
            let contenuto = fs::read_to_string(&path)?;
            let dest = self.user_cwl_dir.join(file_name);
            scrivi_atomico(&dest, &contenuto)?;
            importati += 1;
        }

        self.ricarica_dizionari_utente();
        Ok(importati)
    }

    /// Esporta i file `.tcwl` di `user_cwl_dir` verso `destinazione` (opzionalmente convertiti
    /// in `.cwl` compatibile con TeXstudio senza pesi `@` ne' flag `env:`).
    pub fn esporta_preset_utente(
        &self,
        destinazione: &Path,
        come_cwl: bool,
    ) -> Result<usize, std::io::Error> {
        fs::create_dir_all(destinazione)?;
        let mut esportati = 0usize;

        for entry in fs::read_dir(&self.user_cwl_dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() || !ha_estensione_dizionario(&path) {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let testo = fs::read_to_string(&path)?;
            if come_cwl {
                let out = destinazioni_cwl_path(destinazione, stem);
                scrivi_atomico(&out, &tcwl_to_cwl(&testo))?;
            } else {
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("tcwl");
                let out = destinazione.join(format!("{stem}.{ext}"));
                scrivi_atomico(&out, &testo)?;
            }
            esportati += 1;
        }

        Ok(esportati)
    }

    /// Attiva o disattiva il blocco dell'aggiornamento automatico dei pesi.
    pub fn imposta_blocco_pesi(&mut self, bloccato: bool) {
        self.lock_scores = bloccato;
    }

    /// Ricarica `supersede.tcwl`, `scores.tcwl` o un dizionario in `user_cwl_dir` se `path`
    /// corrisponde a un file utente. Restituisce `true` se gestito.
    pub fn ricarica_se_file_utente(&mut self, path: &Path) -> bool {
        if path == self.supersede_path {
            if let Ok(Some(testo)) = read_to_string_opt(&self.supersede_path) {
                self.supersede = parse_supersede(&testo).commands;
            }
            true
        } else if path == self.scores_path {
            if let Ok(Some(testo)) = read_to_string_opt(&self.scores_path) {
                self.scores = ScoresConfig::parse(&testo);
            }
            true
        } else if path.parent() == Some(self.user_cwl_dir.as_path()) && ha_estensione_dizionario(path)
        {
            self.ricarica_dizionari_utente();
            true
        } else {
            false
        }
    }

    /// Raccoglie i pacchetti del file corrente e ricorsivamente quelli dei file esterni
    /// collegati tramite `% !TeX root` e `\input` / `\include`, rileggendo da disco solo
    /// i file la cui data di modifica (`mtime`) e' cambiata.
    pub fn raccolta_pacchetti_progetto(
        &mut self,
        file_corrente: Option<&Path>,
        radice_build: Option<&Path>,
        testo_corrente: &str,
        pacchetti_correnti: &[String],
        classi_correnti: &[String],
        inclusi_correnti: &[String],
    ) -> Vec<String> {
        let mut risultato = Vec::new();
        let mut visti_pkg = HashSet::new();
        let mut aggiungi_pkg = |raw: &str| {
            let norm = normalizza_nome_pacchetto(raw);
            if !norm.is_empty() && visti_pkg.insert(norm.clone()) {
                risultato.push(norm);
            }
        };

        let mut visitati = HashSet::new();
        if let Some(curr) = file_corrente {
            visitati.insert(canonicalizza_soft(curr));
        }

        let dir_corrente = file_corrente.and_then(Path::parent);
        let mut root_dir = radice_build.and_then(Path::parent).map(Path::to_path_buf);
        let mut coda: Vec<PathBuf> = Vec::new();

        if let Some(radice) = radice_build {
            let canon = canonicalizza_soft(radice);
            if !visitati.contains(&canon) {
                coda.push(canon);
            }
        }

        let mc = parse_magic_comments(testo_corrente);
        if let Some(root_hint) = mc.root {
            if let Some(resolved) = risolvi_file_locale(
                dir_corrente,
                root_dir.as_deref(),
                &root_hint.to_string_lossy(),
                &["tex"],
            ) {
                if root_dir.is_none() {
                    root_dir = resolved.parent().map(Path::to_path_buf);
                }
                if !visitati.contains(&resolved) {
                    coda.push(resolved);
                }
            }
        }

        for inc in inclusi_correnti {
            if let Some(resolved) =
                risolvi_file_locale(dir_corrente, root_dir.as_deref(), inc, &["tex"])
            {
                if !visitati.contains(&resolved) {
                    coda.push(resolved);
                }
            }
        }

        for pkg in pacchetti_correnti {
            aggiungi_pkg(pkg);
            if let Some(resolved) =
                risolvi_file_locale(dir_corrente, root_dir.as_deref(), pkg, &["sty", "tex"])
            {
                if !visitati.contains(&resolved) {
                    coda.push(resolved);
                }
            }
        }

        for cls in classi_correnti {
            // Dizionario della classe (`class-amsart.cwl`...), come in TeXstudio.
            aggiungi_pkg(&format!("class-{}", normalizza_nome_pacchetto(cls)));
            if let Some(resolved) =
                risolvi_file_locale(dir_corrente, root_dir.as_deref(), cls, &["cls"])
            {
                if !visitati.contains(&resolved) {
                    coda.push(resolved);
                }
            }
        }

        while let Some(path) = coda.pop() {
            if !visitati.insert(path.clone()) {
                continue;
            }
            let Some(meta) = self.leggi_meta_file_esterno(&path) else {
                continue;
            };
            let parent = path.parent();
            if let Some(ref hint) = meta.root_hint {
                if let Some(resolved) = risolvi_file_locale(
                    parent,
                    root_dir.as_deref(),
                    &hint.to_string_lossy(),
                    &["tex"],
                ) {
                    if root_dir.is_none() {
                        root_dir = resolved.parent().map(Path::to_path_buf);
                    }
                    if !visitati.contains(&resolved) {
                        coda.push(resolved);
                    }
                }
            }
            for inc in &meta.includes {
                if let Some(resolved) =
                    risolvi_file_locale(parent, root_dir.as_deref(), inc, &["tex"])
                {
                    if !visitati.contains(&resolved) {
                        coda.push(resolved);
                    }
                }
            }
            for pkg in &meta.packages {
                aggiungi_pkg(pkg);
                if let Some(resolved) =
                    risolvi_file_locale(parent, root_dir.as_deref(), pkg, &["sty", "tex"])
                {
                    if !visitati.contains(&resolved) {
                        coda.push(resolved);
                    }
                }
            }
            for cls in &meta.classes {
                aggiungi_pkg(&format!("class-{}", normalizza_nome_pacchetto(cls)));
                if let Some(resolved) =
                    risolvi_file_locale(parent, root_dir.as_deref(), cls, &["cls"])
                {
                    if !visitati.contains(&resolved) {
                        coda.push(resolved);
                    }
                }
            }
        }

        risultato
    }

    fn leggi_meta_file_esterno(&mut self, path: &Path) -> Option<CachedTexMeta> {
        let mtime = fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some(cached) = self.tex_meta_cache.get(path) {
            if cached.mtime.is_some() && cached.mtime == mtime {
                return Some(cached.clone());
            }
        }

        let bytes = fs::read(path).ok()?;
        let testo = String::from_utf8_lossy(&bytes);
        let root_hint = parse_magic_comments(&testo).root;

        let mut tree = SyntaxTree::new().ok()?;
        let _ = tree.parse_str(&testo);
        let packages = tree.extract_packages();
        let classes = tree.extract_classes();
        let includes = tree.extract_inputs();

        let meta = CachedTexMeta {
            mtime,
            root_hint,
            packages,
            classes,
            includes,
        };
        self.tex_meta_cache.insert(path.to_path_buf(), meta.clone());
        Some(meta)
    }

    /// Restituisce le voci attive dando priorita' ai dizionari utente (`user_package_cache`),
    /// seguite dal dizionario base e dai pacchetti del preambolo (`auto_dirs`).
    pub fn voci_attive(&mut self, pacchetti: &[String]) -> Vec<DictEntry> {
        let mut tutte = Vec::new();

        for voci in self.user_package_cache.values() {
            tutte.extend(voci.iter().cloned());
        }

        tutte.extend(self.base_entries.iter().cloned());

        for nome in elenco_pacchetti_attivi(pacchetti) {
            if !self.package_cache.contains_key(&nome) {
                let mut caricati = HashSet::new();
                caricati.insert("latex-core".to_string());
                let voci = carica_dizionario_ricorsivo(&self.auto_dirs, &nome, &mut caricati);
                self.package_cache.insert(nome.clone(), voci);
            }
            if let Some(voci) = self.package_cache.get(&nome) {
                tutte.extend(voci.iter().cloned());
            }
        }
        tutte
    }

    /// Registra l'accettazione di una chiave canonica (`\comando`) in memoria e restituisce
    /// un nuovo token per il salvataggio debounced su `scores.tcwl` (salvo se `lock_scores` e' attivo).
    pub fn registra_uso(&mut self, chiave: &str) -> Option<u64> {
        if self.lock_scores || !chiave.starts_with('\\') {
            return None;
        }
        self.scores.record_use(chiave, now_unix_secs());
        self.save_token += 1;
        Some(self.save_token)
    }

    /// Scrive `scores.tcwl` su disco in modo atomico se il token corrisponde all'ultima modifica
    /// e l'aggiornamento dei pesi non e' bloccato.
    pub fn salva_scores_se_corrente(&mut self, token: u64) {
        if self.lock_scores || token != self.save_token || !self.scores.is_dirty() {
            return;
        }
        let testo = self.scores.render();
        if write_atomic(&self.scores_path, &testo).is_ok() {
            self.scores.mark_saved();
        }
    }
}

impl Drop for CwlState {
    fn drop(&mut self) {
        if !self.lock_scores && self.scores.is_dirty() {
            let _ = write_atomic(&self.scores_path, &self.scores.render());
        }
    }
}

fn destinazioni_cwl_path(dir: &Path, stem: &str) -> PathBuf {
    dir.join(format!("{stem}.cwl"))
}

fn ha_estensione_dizionario(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    ext.eq_ignore_ascii_case("tcwl") || ext.eq_ignore_ascii_case("cwl")
}

pub fn tcwl_to_cwl(testo_tcwl: &str) -> String {
    let mut righe_out = Vec::new();

    for riga in testo_tcwl.lines() {
        let trimmed = riga.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || !trimmed.starts_with('\\') {
            righe_out.push(riga.to_string());
            continue;
        }

        let sep = riga.char_indices().rev().find(|&(i, c)| {
            if c != '#' {
                return false;
            }
            let bs = riga[..i].chars().rev().take_while(|&b| b == '\\').count();
            bs % 2 == 0
        });

        let Some((idx, _)) = sep else {
            righe_out.push(riga.to_string());
            continue;
        };

        let firma = &riga[..idx];
        let spec = &riga[idx + 1..];

        let senza_peso = match spec.rfind('@') {
            Some(at)
                if !spec[at + 1..].is_empty()
                    && spec[at + 1..].bytes().all(|b| b.is_ascii_digit()) =>
            {
                &spec[..at]
            }
            _ => spec,
        };

        let flag_standard: Vec<&str> = senza_peso
            .split(',')
            .map(str::trim)
            .filter(|f| !f.is_empty() && !f.starts_with("env:"))
            .collect();

        if flag_standard.is_empty() {
            righe_out.push(firma.to_string());
        } else {
            righe_out.push(format!("{firma}#{}", flag_standard.join(",")));
        }
    }

    righe_out.join("\n")
}

pub(crate) fn cartella_config_utente() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("telchar");
    }

    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("telchar");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("telchar");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".config").join("telchar");
        }
    }

    std::env::temp_dir().join("telchar_config")
}

fn cartelle_automatiche(config_dir: &Path) -> Vec<PathBuf> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));

    let mut base_candidati = vec![
        config_dir.join("cwl").join("auto"),
        config_dir.join("cwl"),
    ];

    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            base_candidati.push(exe_dir.join("cwl").join("auto"));
            base_candidati.push(exe_dir.join("assets").join("cwl").join("auto"));
            base_candidati.push(exe_dir.join("cwl"));
            base_candidati.push(exe_dir.join("assets").join("cwl"));
        }
    }

    base_candidati.extend([
        manifest.join("cwl").join("auto"),
        manifest.join("assets").join("cwl").join("auto"),
        manifest.join("../../cwl").join("auto"),
        manifest.join("../../assets").join("cwl").join("auto"),
        manifest.join("../core/cwl").join("auto"),
        manifest.join("../core/assets").join("cwl").join("auto"),
        manifest.join("cwl"),
        manifest.join("assets").join("cwl"),
        manifest.join("../../cwl"),
        manifest.join("../../assets").join("cwl"),
        manifest.join("../core/cwl"),
        manifest.join("../core/assets").join("cwl"),
    ]);

    let mut dirs: Vec<PathBuf> = base_candidati;

    // La cartella `imported` e' opzionale: viene aggiunta solo se esiste gia' su disco.
    let mut imported_candidati = vec![
        config_dir.join("cwl").join("imported"),
        manifest.join("assets").join("cwl").join("imported"),
        PathBuf::from("crates/app/assets/cwl/imported"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            imported_candidati.push(exe_dir.join("assets").join("cwl").join("imported"));
            imported_candidati.push(exe_dir.join("cwl").join("imported"));
        }
    }
    for path in imported_candidati {
        if path.is_dir() && !dirs.contains(&path) {
            dirs.push(path);
        }
    }

    dirs
}

fn trova_file_dizionario(dirs: &[PathBuf], nome: &str) -> Option<PathBuf> {
    let stem = nome
        .strip_suffix(".tcwl")
        .or_else(|| nome.strip_suffix(".cwl"))
        .unwrap_or(nome);
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let tcwl = dir.join(format!("{stem}.tcwl"));
        if tcwl.is_file() {
            return Some(tcwl);
        }
        let cwl = dir.join(format!("{stem}.cwl"));
        if cwl.is_file() {
            return Some(cwl);
        }
    }
    None
}

fn scrivi_atomico(path: &Path, testo: &str) -> std::io::Result<()> {
    write_atomic(path, testo)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))
}

fn trova_tutti_file_dizionario(dirs: &[PathBuf], nome: &str) -> Vec<PathBuf> {
    let stem = nome
        .strip_suffix(".tcwl")
        .or_else(|| nome.strip_suffix(".cwl"))
        .unwrap_or(nome);
    let mut trovati = Vec::new();
    let mut canonici = HashSet::new();
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        for ext in ["tcwl", "cwl"] {
            let candidato = dir.join(format!("{stem}.{ext}"));
            if candidato.is_file() {
                let chiave = std::fs::canonicalize(&candidato).unwrap_or_else(|_| candidato.clone());
                if canonici.insert(chiave) {
                    trovati.push(candidato);
                }
            }
        }
    }
    trovati
}

fn carica_dizionario_ricorsivo(
    dirs: &[PathBuf],
    nome: &str,
    caricati: &mut HashSet<String>,
) -> Vec<DictEntry> {
    let stem = nome
        .strip_suffix(".tcwl")
        .or_else(|| nome.strip_suffix(".cwl"))
        .unwrap_or(nome);
    if !caricati.insert(stem.to_string()) {
        return Vec::new();
    }
    let percorsi = trova_tutti_file_dizionario(dirs, stem);
    if percorsi.is_empty() {
        return Vec::new();
    }
    let mut voci = Vec::new();
    let mut includes = Vec::new();
    for path in percorsi {
        if let Ok(dizionario) = load_dictionary(&path) {
            voci.extend(dizionario.entries);
            includes.extend(dizionario.includes);
        }
    }
    for inc in includes {
        voci.extend(carica_dizionario_ricorsivo(dirs, &inc, caricati));
    }
    voci
}

fn normalizza_nome_pacchetto(raw: &str) -> String {
    let trimmed = raw.trim();
    Path::new(trimmed)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(trimmed)
        .to_string()
}

fn canonicalizza_soft(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn risolvi_file_locale(
    primary_dir: Option<&Path>,
    fallback_dir: Option<&Path>,
    raw: &str,
    estensioni: &[&str],
) -> Option<PathBuf> {
    let cleaned = raw.trim().trim_matches('"').trim_matches('\'');
    if cleaned.is_empty() {
        return None;
    }
    let p = Path::new(cleaned);
    let mut basi: Vec<PathBuf> = Vec::new();
    if p.is_absolute() {
        basi.push(p.to_path_buf());
    } else {
        if let Some(d) = primary_dir {
            basi.push(d.join(p));
        }
        if let Some(d) = fallback_dir {
            if primary_dir != Some(d) {
                basi.push(d.join(p));
            }
        }
    }

    for candidato in basi {
        if candidato.is_file() {
            return Some(canonicalizza_soft(&candidato));
        }
        for ext in estensioni {
            let con_ext = PathBuf::from(format!("{}.{ext}", candidato.display()));
            if con_ext.is_file() {
                return Some(canonicalizza_soft(&con_ext));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacchetti_matematici_sempre_attivi_e_senza_doppioni() {
        let e = elenco_pacchetti_attivi(&["graphicx".to_string(), "amsmath".to_string()]);
        assert_eq!(e, vec!["graphicx", "amsmath", "amssymb", "amsfonts"]);
        let e = elenco_pacchetti_attivi(&[]);
        assert_eq!(e, vec!["amsmath", "amssymb", "amsfonts"]);
        // Percorsi ed estensioni si riducono al nome del pacchetto.
        let e = elenco_pacchetti_attivi(&["./mio/stile.sty".to_string(), " ".to_string()]);
        assert_eq!(e[0], "stile");
        assert_eq!(e.len(), 4);
    }

    #[test]
    fn dizionari_base_di_texstudio() {
        assert!(DIZIONARI_BASE.contains(&"latex-core"));
        assert!(DIZIONARI_BASE.contains(&"latex-document"));
        assert!(DIZIONARI_BASE.contains(&"latex-mathsymbols"));
    }
}

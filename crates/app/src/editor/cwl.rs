//! Gestione dei dizionari `.tcwl`/`.cwl` e dei file utente `supersede.tcwl` e `scores.tcwl`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use telchar_core::cwl::{
    create_if_missing, load_dictionary, now_unix_secs, parse_supersede, read_to_string_opt,
    write_atomic, DictEntry, ScoresConfig, DEFAULT_SCORES, DEFAULT_SUPERSEDE,
};

pub struct CwlState {
    /// Voci del dizionario base (`latex-core.tcwl` + eventuali `#include`).
    pub base_entries: Vec<DictEntry>,
    /// Cache dei dizionari di pacchetto gia' caricati (`nome_pacchetto -> voci`).
    pub package_cache: HashMap<String, Vec<DictEntry>>,
    /// Cartelle in cui cercare i file `.tcwl` / `.cwl`.
    pub dict_dirs: Vec<PathBuf>,
    /// Comandi prioritari da `supersede.tcwl`.
    pub supersede: Vec<String>,
    /// Punteggi `[override]` e frecency `[frequent]` da `scores.tcwl`.
    pub scores: ScoresConfig,
    /// Percorso su disco di `supersede.tcwl`.
    pub supersede_path: PathBuf,
    /// Percorso su disco di `scores.tcwl`.
    pub scores_path: PathBuf,
    /// Token per accorpare le scritture di `scores.tcwl` con debounce.
    pub save_token: u64,
}

impl CwlState {
    /// Carica all'avvio dizionario base, `supersede.tcwl` e `scores.tcwl`, generando i file
    /// utente di default se non esistono ancora.
    pub fn load() -> Self {
        let config_dir = cartella_config_utente();
        let dict_dirs = cartelle_dizionari(&config_dir);

        let supersede_path = config_dir.join("supersede.tcwl");
        let scores_path = config_dir.join("scores.tcwl");

        let supersede_iniziale = trova_file_dizionario(&dict_dirs, "supersede")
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
        let base_entries = carica_dizionario_ricorsivo(&dict_dirs, "latex-core", &mut caricati);

        Self {
            base_entries,
            package_cache: HashMap::new(),
            dict_dirs,
            supersede,
            scores,
            supersede_path,
            scores_path,
            save_token: 0,
        }
    }

    /// Ricarica `supersede.tcwl` o `scores.tcwl` se `path` corrisponde a uno dei due file utente.
    /// Restituisce `true` se il file e' stato ricaricato.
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
        } else {
            false
        }
    }

    /// Restituisce le voci del dizionario base unite a quelle dei `pacchetti` dichiarati nel
    /// preambolo (caricando ciascun pacchetto da disco una sola volta).
    pub fn voci_attive(&mut self, pacchetti: &[String]) -> Vec<DictEntry> {
        let mut tutte = self.base_entries.clone();
        for pkg in pacchetti {
            let nome = pkg.trim();
            if nome.is_empty() {
                continue;
            }
            if !self.package_cache.contains_key(nome) {
                let mut caricati = HashSet::new();
                caricati.insert("latex-core".to_string());
                let voci = carica_dizionario_ricorsivo(&self.dict_dirs, nome, &mut caricati);
                self.package_cache.insert(nome.to_string(), voci);
            }
            if let Some(voci) = self.package_cache.get(nome) {
                tutte.extend(voci.iter().cloned());
            }
        }
        tutte
    }

    /// Registra l'accettazione di una chiave canonica (`\comando`) in memoria e restituisce
    /// un nuovo token per programmare il salvataggio debounced su `scores.tcwl`.
    pub fn registra_uso(&mut self, chiave: &str) -> Option<u64> {
        if !chiave.starts_with('\\') {
            return None;
        }
        self.scores.record_use(chiave, now_unix_secs());
        self.save_token += 1;
        Some(self.save_token)
    }

    /// Scrive `scores.tcwl` su disco in modo atomico se il token corrisponde all'ultima modifica.
    pub fn salva_scores_se_corrente(&mut self, token: u64) {
        if token != self.save_token || !self.scores.is_dirty() {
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
        if self.scores.is_dirty() {
            let _ = write_atomic(&self.scores_path, &self.scores.render());
        }
    }
}

fn cartella_config_utente() -> PathBuf {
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

fn cartelle_dizionari(config_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![config_dir.join("cwl")];

    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            dirs.push(exe_dir.join("cwl"));
            dirs.push(exe_dir.join("assets").join("cwl"));
        }
    }

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    dirs.push(manifest.join("cwl"));
    dirs.push(manifest.join("assets").join("cwl"));
    dirs.push(manifest.join("../../cwl"));
    dirs.push(manifest.join("../../assets").join("cwl"));
    dirs.push(manifest.join("../core/cwl"));
    dirs.push(manifest.join("../core/assets").join("cwl"));

    dirs
}

fn trova_file_dizionario(dirs: &[PathBuf], nome: &str) -> Option<PathBuf> {
    let stem = nome
        .strip_suffix(".tcwl")
        .or_else(|| nome.strip_suffix(".cwl"))
        .unwrap_or(nome);
    for dir in dirs {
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
    let Some(path) = trova_file_dizionario(dirs, stem) else {
        return Vec::new();
    };
    let Ok(dizionario) = load_dictionary(&path) else {
        return Vec::new();
    };
    let mut voci = dizionario.entries;
    for inc in dizionario.includes {
        voci.extend(carica_dizionario_ricorsivo(dirs, &inc, caricati));
    }
    voci
}
//! Impostazioni (CONTRACTS.md §8): `Settings`, `BuildSettings`, `ToolPaths`, `BuildOptions`.
//!
//! Il caricamento dei file e' compito di `app` (qui nessun I/O): si passano i *testi* TOML.
//! Precedenza, dal piu' forte al piu' debole:
//! 1. magic comments nel file (solo `engine`/`root`: vedi [`risolvi_motore`] e `risolvi_radice`);
//! 2. `telchar.toml` nella cartella del progetto (`Project::dir()`);
//! 3. impostazioni globali (cartella di configurazione dell'OS);
//! 4. valori predefiniti compilati (`BuildProfile::builtin_*`).
//!
//! Il formato e' tollerante: chiavi sconosciute (es. `pipeline`, prevista dal contratto ma non
//! ancora nel codice) si ignorano; valori non validi producono un avviso e si saltano.
//! La dimensione/il font dell'editor NON sono impostazioni (invariante I6).

use crate::build_options::BuildOptions;
use crate::keybindings::{descriptor_by_id, KeyStrokeSpec};
use crate::paths::resolve_in;
use crate::profile::{BuildProfile, Engine, Preset};
use crate::project::MagicComments;
use crate::theme::EditorTheme;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub build: BuildSettings,
    /// Configurazione stile TeXstudio (meta-comandi, comandi utente, opzioni di compilazione).
    pub build_options: BuildOptions,
    pub paths: ToolPaths,
    /// File da usare come template di un nuovo documento (sostituisce il `template.tex` incluso).
    pub template: Option<PathBuf>,
    /// Identificatore del tema attivo dell'editor (es. `"texstudio-classic"`).
    pub editor_theme: String,
    /// Temi personalizzati / importati salvati nella configurazione o nella cartella `themes/`.
    pub custom_themes: Vec<EditorTheme>,
    /// Se `true`, mostra un avviso di conferma prima di sovrascrivere un tema esistente.
    pub warn_theme_overwrite: bool,
    /// Se `true`, mostra i warning di sintassi provenienti dal server LSP nel pannello Problemi.
    pub mostra_warning_sintassi: bool,
    /// Override personalizzati delle scorciatoie da tastiera (`None` = scorciatoia rimossa).
    pub keybindings: BTreeMap<String, Option<KeyStrokeSpec>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BuildSettings {
    pub default_profile: String,
    pub profiles: Vec<BuildProfile>,
}

/// Percorsi dei programmi esterni. `None` = si cerca accanto all'eseguibile e nel `PATH`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ToolPaths {
    pub texlab: Option<PathBuf>,
    pub pdfium: Option<PathBuf>,
    pub synctex: Option<PathBuf>,
    /// Aggiunta in M5 (additiva): server ortografico. Se `None`, `ltex-ls` non si avvia.
    pub ltex: Option<PathBuf>,
}

// ----------------------------------------------------------------------------- formato su file

/// Contenuto di un file TOML (globale o di progetto). Tutto opzionale: si sovrappone a `Settings`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SettingsFile {
    pub build: BuildFile,
    pub build_options: Option<BuildOptions>,
    pub paths: ToolPaths,
    pub template: Option<PathBuf>,
    pub editor_theme: Option<String>,
    #[serde(rename = "theme")]
    pub themes: Vec<EditorTheme>,
    pub warn_theme_overwrite: Option<bool>,
    pub mostra_warning_sintassi: Option<bool>,
    pub keybindings: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct BuildFile {
    pub default_profile: Option<String>,
    #[serde(rename = "profile")]
    pub profiles: Vec<ProfileFile>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ProfileFile {
    pub name: String,
    pub preset: Option<String>,
    pub engine: Option<String>,
    pub extra_args: Option<Vec<String>>,
    pub inject_before_input: Option<Vec<String>>,
    pub output_dir: Option<PathBuf>,
    pub jobname: Option<String>,
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    Parse(String),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::Parse(m) => write!(f, "TOML non valido: {m}"),
        }
    }
}

impl std::error::Error for SettingsError {}

impl SettingsFile {
    pub fn parse(testo: &str) -> Result<SettingsFile, SettingsError> {
        toml::from_str(testo).map_err(|e| SettingsError::Parse(e.to_string().replace('\n', " ")))
    }
}

/// Aggiorna (o inserisce) la chiave `editor_theme` in un testo TOML esistente preservando
/// tutte le altre sezioni e impostazioni dell'utente.
pub fn aggiorna_tema_in_toml(
    esistente: Option<&str>,
    theme_id: &str,
) -> Result<String, SettingsError> {
    let mut tabella: toml::Table = match esistente {
        Some(testo) if !testo.trim().is_empty() => toml::from_str(testo)
            .map_err(|e| SettingsError::Parse(e.to_string().replace('\n', " ")))?,
        _ => toml::Table::new(),
    };
    tabella.insert(
        "editor_theme".to_string(),
        toml::Value::String(theme_id.to_string()),
    );
    toml::to_string_pretty(&tabella)
        .map_err(|e| SettingsError::Parse(e.to_string().replace('\n', " ")))
}

/// Aggiorna (o inserisce) la chiave `warn_theme_overwrite` in un testo TOML esistente
/// preservando tutte le altre sezioni e impostazioni dell'utente.
pub fn aggiorna_avviso_sovrascrittura_tema_in_toml(
    esistente: Option<&str>,
    warn: bool,
) -> Result<String, SettingsError> {
    let mut tabella: toml::Table = match esistente {
        Some(testo) if !testo.trim().is_empty() => toml::from_str(testo)
            .map_err(|e| SettingsError::Parse(e.to_string().replace('\n', " ")))?,
        _ => toml::Table::new(),
    };
    tabella.insert(
        "warn_theme_overwrite".to_string(),
        toml::Value::Boolean(warn),
    );
    toml::to_string_pretty(&tabella)
        .map_err(|e| SettingsError::Parse(e.to_string().replace('\n', " ")))
}

/// Aggiorna (o inserisce) la chiave `mostra_warning_sintassi` in un testo TOML esistente
/// preservando tutte le altre sezioni e impostazioni dell'utente.
pub fn aggiorna_mostra_warning_sintassi_in_toml(
    esistente: Option<&str>,
    mostra: bool,
) -> Result<String, SettingsError> {
    let mut tabella: toml::Table = match esistente {
        Some(testo) if !testo.trim().is_empty() => toml::from_str(testo)
            .map_err(|e| SettingsError::Parse(e.to_string().replace('\n', " ")))?,
        _ => toml::Table::new(),
    };
    tabella.insert(
        "mostra_warning_sintassi".to_string(),
        toml::Value::Boolean(mostra),
    );
    toml::to_string_pretty(&tabella)
        .map_err(|e| SettingsError::Parse(e.to_string().replace('\n', " ")))
}

/// Aggiorna (o inserisce) la sezione `[build_options]` in un testo TOML esistente
/// preservando tutte le altre impostazioni (`[build]`, `editor_theme`, `[paths]`, ecc.).
pub fn aggiorna_build_options_in_toml(
    esistente: Option<&str>,
    build_options: &BuildOptions,
) -> Result<String, SettingsError> {
    let mut tabella: toml::Table = match esistente {
        Some(testo) if !testo.trim().is_empty() => toml::from_str(testo)
            .map_err(|e| SettingsError::Parse(e.to_string().replace('\n', " ")))?,
        _ => toml::Table::new(),
    };
    let valore = toml::Value::try_from(build_options)
        .map_err(|e| SettingsError::Parse(e.to_string().replace('\n', " ")))?;
    tabella.insert("build_options".to_string(), valore);
    toml::to_string_pretty(&tabella)
        .map_err(|e| SettingsError::Parse(e.to_string().replace('\n', " ")))
}

/// Aggiorna (o inserisce) la sezione `[keybindings]` in un testo TOML esistente
/// preservando tutte le altre impostazioni.
///
/// Il valore `""` (stringa vuota) rappresenta la rimozione esplicita della scorciatoia
/// predefinita (`None`), distinguendola dall'assenza della chiave (che eredita il default).
pub fn aggiorna_keybindings_in_toml(
    contenuto_toml: &str,
    overrides: &BTreeMap<String, Option<KeyStrokeSpec>>,
) -> Result<String, String> {
    let mut tabella: toml::Table = if contenuto_toml.trim().is_empty() {
        toml::Table::new()
    } else {
        toml::from_str(contenuto_toml)
            .map_err(|e| format!("TOML non valido: {}", e.to_string().replace('\n', " ")))?
    };

    if overrides.is_empty() {
        tabella.remove("keybindings");
    } else {
        let mut kb_table = toml::Table::new();
        for (id, spec) in overrides {
            let valore = match spec {
                Some(s) => s.to_string(),
                None => String::new(),
            };
            kb_table.insert(id.clone(), toml::Value::String(valore));
        }
        tabella.insert("keybindings".to_string(), toml::Value::Table(kb_table));
    }

    toml::to_string_pretty(&tabella)
        .map_err(|e| format!("TOML non valido: {}", e.to_string().replace('\n', " ")))
}

// ----------------------------------------------------------------------------- applicazione

fn risolvi(base: Option<&Path>, p: &Path) -> PathBuf {
    match base {
        Some(b) => resolve_in(b, p),
        None => p.to_path_buf(),
    }
}

fn applica_override(
    p: &mut BuildProfile,
    f: &ProfileFile,
    base: Option<&Path>,
    avvisi: &mut Vec<String>,
) {
    if let Some(n) = &f.preset {
        match Preset::from_name(n) {
            Some(x) => p.preset = x,
            None => avvisi.push(format!("profilo «{}»: preset sconosciuto «{n}»", f.name)),
        }
    }
    if let Some(n) = &f.engine {
        match Engine::from_name(n) {
            Some(e) => p.engine = e,
            None => avvisi.push(format!("profilo «{}»: motore sconosciuto «{n}»", f.name)),
        }
    }
    if let Some(a) = &f.extra_args {
        p.extra_args = a.clone();
    }
    if let Some(i) = &f.inject_before_input {
        p.inject_before_input = i.clone();
    }
    if let Some(o) = &f.output_dir {
        p.output_dir = Some(risolvi(base, o));
    }
    if let Some(j) = &f.jobname {
        p.jobname = Some(j.clone());
    }
    if let Some(t) = f.timeout_secs {
        p.timeout_secs = t;
    }
}

impl Settings {
    /// Livello 4: i profili e il tema predefiniti.
    pub fn builtin() -> Self {
        Self {
            build: BuildSettings {
                default_profile: Preset::Final.name().to_string(),
                profiles: vec![
                    BuildProfile::builtin_final(),
                    BuildProfile::builtin_draft(),
                    BuildProfile::builtin_fast(),
                ],
            },
            build_options: BuildOptions::default(),
            paths: ToolPaths::default(),
            template: None,
            editor_theme: EditorTheme::DEFAULT_ID.to_string(),
            custom_themes: Vec::new(),
            warn_theme_overwrite: true,
            mostra_warning_sintassi: true,
            keybindings: BTreeMap::new(),
        }
    }

    pub fn profile(&self, nome: &str) -> Option<&BuildProfile> {
        self.build.profiles.iter().find(|p| p.name == nome)
    }

    pub fn profile_names(&self) -> Vec<String> {
        self.build.profiles.iter().map(|p| p.name.clone()).collect()
    }

    /// Profilo predefinito; se il nome e' sparito ripiega sul primo profilo o su `final`.
    pub fn default_profile(&self) -> BuildProfile {
        self.profile(&self.build.default_profile)
            .or_else(|| self.build.profiles.first())
            .cloned()
            .unwrap_or_else(BuildProfile::builtin_final)
    }

    /// Registra o aggiorna un elenco di temi personalizzati/importati in memoria.
    pub fn register_custom_themes(&mut self, themes: Vec<EditorTheme>) {
        for th in themes {
            if th.id.trim().is_empty() {
                continue;
            }
            match self.custom_themes.iter_mut().find(|t| t.id == th.id) {
                Some(esistente) => *esistente = th,
                None => self.custom_themes.push(th),
            }
        }
    }

    /// Cerca un tema per `id` prima tra i temi personalizzati/importati e poi tra i predefiniti.
    pub fn find_theme(&self, id: &str) -> Option<EditorTheme> {
        self.custom_themes
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .or_else(|| EditorTheme::builtin_by_id(id))
    }

    /// Restituisce il tema attivo dell'editor (con ripiego sicuro sul tema predefinito).
    pub fn active_theme(&self) -> EditorTheme {
        self.find_theme(&self.editor_theme)
            .unwrap_or_else(EditorTheme::default_theme)
    }

    /// Restituisce tutti i temi disponibili (predefiniti + eventuali temi personalizzati/importati).
    pub fn available_themes(&self) -> Vec<EditorTheme> {
        let mut elenco = EditorTheme::builtin_themes();
        for custom in &self.custom_themes {
            if let Some(esistente) = elenco.iter_mut().find(|t| t.id == custom.id) {
                *esistente = custom.clone();
            } else {
                elenco.push(custom.clone());
            }
        }
        elenco
    }

    /// Sovrappone un file. `base` = cartella rispetto a cui si risolvono i percorsi relativi
    /// (cartella del progetto per `telchar.toml`; `None` per la configurazione globale).
    /// Restituisce gli avvisi (valori ignorati).
    pub fn apply(&mut self, file: SettingsFile, base: Option<&Path>) -> Vec<String> {
        let mut avvisi = Vec::new();

        if let Some(n) = file.build.default_profile {
            self.build.default_profile = n;
        }
        for pf in &file.build.profiles {
            if pf.name.trim().is_empty() {
                avvisi.push("profilo senza `name`: ignorato".to_string());
                continue;
            }
            match self.build.profiles.iter_mut().find(|p| p.name == pf.name) {
                Some(esistente) => applica_override(esistente, pf, base, &mut avvisi),
                None => {
                    let preset = match pf.preset.as_deref() {
                        Some(n) => Preset::from_name(n).unwrap_or(Preset::Final),
                        None => Preset::Final,
                    };
                    let mut nuovo = BuildProfile::from_preset(preset);
                    nuovo.name = pf.name.clone();
                    applica_override(&mut nuovo, pf, base, &mut avvisi);
                    self.build.profiles.push(nuovo);
                }
            }
        }

        if let Some(opts) = file.build_options {
            self.build_options = opts;
        }

        let p = &file.paths;
        if let Some(x) = &p.texlab {
            self.paths.texlab = Some(risolvi(base, x));
        }
        if let Some(x) = &p.pdfium {
            self.paths.pdfium = Some(risolvi(base, x));
        }
        if let Some(x) = &p.synctex {
            self.paths.synctex = Some(risolvi(base, x));
        }
        if let Some(x) = &p.ltex {
            self.paths.ltex = Some(risolvi(base, x));
        }
        if let Some(t) = &file.template {
            self.template = Some(risolvi(base, t));
        }
        for th in file.themes {
            if th.id.trim().is_empty() {
                avvisi.push("tema senza `id`: ignorato".to_string());
                continue;
            }
            match self.custom_themes.iter_mut().find(|t| t.id == th.id) {
                Some(esistente) => *esistente = th,
                None => self.custom_themes.push(th),
            }
        }
        if let Some(id_tema) = file.editor_theme {
            if !id_tema.trim().is_empty() {
                self.editor_theme = id_tema;
            }
        }
        if let Some(avviso_sovrascrittura) = file.warn_theme_overwrite {
            self.warn_theme_overwrite = avviso_sovrascrittura;
        }
        if let Some(mostra_warning) = file.mostra_warning_sintassi {
            self.mostra_warning_sintassi = mostra_warning;
        }
        if let Some(kb) = file.keybindings {
            for (id_raw, raw_stroke) in kb {
                let id = id_raw.trim().to_string();
                if id.is_empty() {
                    continue;
                }
                let s = raw_stroke.trim();
                if s.is_empty() {
                    self.keybindings.insert(id, None);
                } else {
                    match KeyStrokeSpec::parse(s) {
                        Ok(spec) => {
                            self.keybindings.insert(id, Some(spec));
                        }
                        Err(err) => {
                            avvisi.push(format!(
                                "keybinding «{id}»: combinazione «{s}» non valida ({err})"
                            ));
                        }
                    }
                }
            }
        }
        avvisi
    }

    /// Controlla che `default_profile` ed `editor_theme` esistano; altrimenti ripiega sui valori predefiniti.
    pub fn valida(&mut self) -> Vec<String> {
        let mut avvisi = Vec::new();
        if self.profile(&self.build.default_profile).is_none() {
            avvisi.push(format!(
                "profilo predefinito «{}» inesistente: uso «{}»",
                self.build.default_profile,
                Preset::Final.name()
            ));
            self.build.default_profile = Preset::Final.name().to_string();
        }
        if self.find_theme(&self.editor_theme).is_none() {
            avvisi.push(format!(
                "tema editor «{}» inesistente: uso «{}»",
                self.editor_theme,
                EditorTheme::DEFAULT_ID
            ));
            self.editor_theme = EditorTheme::DEFAULT_ID.to_string();
        }
        if self.build_options.opzioni.max_cicli_compilazione == 0 {
            self.build_options.opzioni.max_cicli_compilazione = 1;
        }
        let mut sconosciuti = Vec::new();
        for id in self.keybindings.keys() {
            if descriptor_by_id(id).is_none() {
                sconosciuti.push(id.clone());
            }
        }
        for id in sconosciuti {
            self.keybindings.remove(&id);
            avvisi.push(format!("keybinding sconosciuto «{id}»: ignorato"));
        }
        avvisi
    }

    /// Costruisce le impostazioni dai livelli 4 -> 3 -> 2 (i magic comments, livello 1, si
    /// applicano al momento della build). `cartella_progetto` risolve i percorsi relativi di
    /// `telchar.toml`. Un TOML non valido si salta con un avviso: gli altri livelli restano.
    pub fn layered(
        globale: Option<&str>,
        progetto: Option<&str>,
        cartella_progetto: Option<&Path>,
    ) -> (Settings, Vec<String>) {
        Self::layered_with_themes(globale, progetto, cartella_progetto, &[])
    }

    /// Variante di [`Settings::layered`] che include i temi permanenti caricati dalla
    /// cartella `<config_dir>/themes/` prima della validazione di `editor_theme`.
    pub fn layered_with_themes(
        globale: Option<&str>,
        progetto: Option<&str>,
        cartella_progetto: Option<&Path>,
        external_themes: &[EditorTheme],
    ) -> (Settings, Vec<String>) {
        let mut s = Settings::builtin();
        s.register_custom_themes(external_themes.to_vec());
        let mut avvisi = Vec::new();
        if let Some(t) = globale {
            match SettingsFile::parse(t) {
                Ok(f) => avvisi.extend(s.apply(f, None)),
                Err(e) => avvisi.push(format!("configurazione globale: {e}")),
            }
        }
        if let Some(t) = progetto {
            match SettingsFile::parse(t) {
                Ok(f) => avvisi.extend(s.apply(f, cartella_progetto)),
                Err(e) => avvisi.push(format!("telchar.toml: {e}")),
            }
        }
        avvisi.extend(s.valida());
        (s, avvisi)
    }
}

/// Livello 1 della precedenza: il magic comment `% !TeX program` batte il motore scelto
/// (profilo o selettore della toolbar).
pub fn risolvi_motore(magic: &MagicComments, scelto: Engine) -> Engine {
    magic.program.unwrap_or(scelto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_options::UserCommand;

    #[test]
    fn roundtrip_toml_build_options_preserva_altre_chiavi() {
        let mut opts = BuildOptions::default();
        opts.meta.compilatore_predefinito = "txs:///CompilazioneCustom".to_string();
        opts.comandi_utente.push(UserCommand::preset_fmt_veloce());
        opts.opzioni.max_cicli_compilazione = 7;

        let iniziale = "editor_theme = \"texstudio-dark\"\n[build]\ndefault_profile = \"draft\"\n";
        let aggiornato = aggiorna_build_options_in_toml(Some(iniziale), &opts).unwrap();
        let (s, avvisi) = Settings::layered(Some(&aggiornato), None, None);
        assert!(avvisi.is_empty(), "{avvisi:?}");
        assert_eq!(s.editor_theme, "texstudio-dark");
        assert_eq!(s.build.default_profile, "draft");
        assert_eq!(s.build_options, opts);
    }

    #[test]
    fn roundtrip_toml_mostra_warning_sintassi_preserva_altre_chiavi() {
        let (default_s, _) = Settings::layered(None, None, None);
        assert!(default_s.mostra_warning_sintassi);

        let iniziale = "editor_theme = \"texstudio-dark\"\n";
        let aggiornato = aggiorna_mostra_warning_sintassi_in_toml(Some(iniziale), false).unwrap();
        let (s, avvisi) = Settings::layered(Some(&aggiornato), None, None);
        assert!(avvisi.is_empty(), "{avvisi:?}");
        assert_eq!(s.editor_theme, "texstudio-dark");
        assert!(!s.mostra_warning_sintassi);
    }

    #[test]
    fn roundtrip_toml_keybindings_e_validazione() {
        let mut overrides = BTreeMap::new();
        overrides.insert(
            "file.new".to_string(),
            Some(KeyStrokeSpec::parse("Ctrl+Alt+N").unwrap()),
        );
        overrides.insert("file.close_tab".to_string(), None);

        let iniziale = "editor_theme = \"texstudio-dark\"\n";
        let aggiornato = aggiorna_keybindings_in_toml(iniziale, &overrides).unwrap();
        let (s, avvisi) = Settings::layered(Some(&aggiornato), None, None);
        assert!(avvisi.is_empty(), "{avvisi:?}");
        assert_eq!(s.editor_theme, "texstudio-dark");
        assert_eq!(s.keybindings, overrides);

        // Verifica ignoranza chiavi sconosciute / invalide con avvisi non fatali
        let sporco = r#"
[keybindings]
"azione.inesistente" = "Ctrl+Q"
"file.save" = "ModificatoreSconosciuto+S"
"#;
        let (s2, avvisi2) = Settings::layered(Some(sporco), None, None);
        assert_eq!(avvisi2.len(), 2);
        assert!(s2.keybindings.is_empty());
    }
}

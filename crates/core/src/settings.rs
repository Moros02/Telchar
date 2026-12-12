//! Impostazioni (CONTRACTS.md §8): `Settings`, `BuildSettings`, `ToolPaths`.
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

use crate::paths::resolve_in;
use crate::profile::{BuildProfile, Engine, Preset};
use crate::project::MagicComments;
use crate::theme::EditorTheme;
use serde::Deserialize;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub build: BuildSettings,
    pub paths: ToolPaths,
    /// File da usare come template di un nuovo documento (sostituisce il `template.tex` incluso).
    pub template: Option<PathBuf>,
    /// Identificatore del tema attivo dell'editor (es. `"texstudio-classic"`).
    pub editor_theme: String,
    /// Temi personalizzati / importati salvati nella configurazione.
    pub custom_themes: Vec<EditorTheme>,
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
    pub paths: ToolPaths,
    pub template: Option<PathBuf>,
    pub editor_theme: Option<String>,
    #[serde(rename = "theme")]
    pub themes: Vec<EditorTheme>,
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
            paths: ToolPaths::default(),
            template: None,
            editor_theme: EditorTheme::DEFAULT_ID.to_string(),
            custom_themes: Vec::new(),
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
        let mut s = Settings::builtin();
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

    const ESEMPIO_CONTRATTO: &str = r#"
[build]
default_profile = "final"

[[build.profile]]
name = "draft"
engine = "pdflatex"
inject_before_input = ['\PassOptionsToPackage{draft}{graphicx}']
pipeline = [{ engine = { draftmode = false } }]
timeout_secs = 45

[[build.profile]]
name = "final"
engine = "pdflatex"
pipeline = [
  { engine = { draftmode = true } },
  { post = "biber" },
]
"#;

    #[test]
    fn builtin_ha_i_tre_profili_e_il_tema_predefinito() {
        let s = Settings::builtin();
        assert_eq!(s.profile_names(), vec!["final", "draft", "fast"]);
        assert_eq!(s.default_profile().name, "final");
        assert_eq!(s.paths, ToolPaths::default());
        assert_eq!(s.template, None);
        assert_eq!(s.editor_theme, EditorTheme::DEFAULT_ID);
        assert_eq!(s.active_theme().id, EditorTheme::DEFAULT_ID);
    }

    #[test]
    fn l_esempio_del_contratto_si_legge_e_pipeline_si_ignora() {
        let (s, avvisi) = Settings::layered(None, Some(ESEMPIO_CONTRATTO), Some(Path::new("/p")));
        assert!(avvisi.is_empty(), "{avvisi:?}");
        assert_eq!(s.profile("draft").unwrap().timeout_secs, 45);
        assert_eq!(
            s.profile("draft").unwrap().inject_before_input,
            vec![r"\PassOptionsToPackage{draft}{graphicx}".to_string()]
        );
        // `final` esiste gia': nessun doppione.
        assert_eq!(s.build.profiles.iter().filter(|p| p.name == "final").count(), 1);
    }

    #[test]
    fn il_progetto_batte_il_globale_che_batte_il_predefinito() {
        let globale = r#"
editor_theme = "texstudio-dark"
[build]
default_profile = "draft"
[[build.profile]]
name = "draft"
timeout_secs = 30
[[build.profile]]
name = "fast"
timeout_secs = 10
engine = "xelatex"
"#;
        let progetto = r#"
editor_theme = "telchar-slate"
[build]
default_profile = "fast"
[[build.profile]]
name = "fast"
timeout_secs = 5
"#;
        let (s, avvisi) = Settings::layered(Some(globale), Some(progetto), Some(Path::new("/p")));
        assert!(avvisi.is_empty(), "{avvisi:?}");
        assert_eq!(s.editor_theme, "telchar-slate");
        assert_eq!(s.active_theme().id, "telchar-slate");
        assert_eq!(s.build.default_profile, "fast");
        let fast = s.profile("fast").unwrap();
        assert_eq!(fast.timeout_secs, 5); // progetto
        assert_eq!(fast.engine, Engine::XeLatex); // globale
        assert_eq!(s.profile("draft").unwrap().timeout_secs, 30); // globale
        assert_eq!(s.profile("final").unwrap().timeout_secs, 120); // predefinito
    }

    #[test]
    fn profilo_nuovo_parte_dal_preset() {
        let t = r#"
[[build.profile]]
name = "tesi"
preset = "draft"
engine = "lualatex"
extra_args = ["-shell-escape"]
jobname = "tesi"
"#;
        let (s, avvisi) = Settings::layered(None, Some(t), Some(Path::new("/p")));
        assert!(avvisi.is_empty());
        let p = s.profile("tesi").unwrap();
        assert_eq!(p.preset, Preset::Draft);
        assert_eq!(p.engine, Engine::LuaLatex);
        assert_eq!(p.extra_args, vec!["-shell-escape".to_string()]);
        assert_eq!(p.jobname.as_deref(), Some("tesi"));
        assert_eq!(p.inject_before_input.len(), 1); // dal preset draft
        assert_eq!(s.profile_names().len(), 4);
    }

    #[test]
    fn percorsi_relativi_del_progetto_si_risolvono() {
        let t = r#"
template = "modelli/tesi.tex"
[paths]
ltex = "../tools/ltex-ls/bin/ltex-ls"
texlab = "/opt/texlab"
[[build.profile]]
name = "final"
output_dir = "build"
"#;
        let (s, _) = Settings::layered(None, Some(t), Some(Path::new("/home/u/tesi")));
        assert_eq!(s.template, Some(PathBuf::from("/home/u/tesi/modelli/tesi.tex")));
        assert_eq!(s.paths.ltex, Some(PathBuf::from("/home/u/tools/ltex-ls/bin/ltex-ls")));
        assert_eq!(s.paths.texlab, Some(PathBuf::from("/opt/texlab")));
        assert_eq!(
            s.profile("final").unwrap().output_dir,
            Some(PathBuf::from("/home/u/tesi/build"))
        );
    }

    #[test]
    fn percorsi_della_config_globale_restano_com_e() {
        let (s, _) = Settings::layered(Some("[paths]\ntexlab = \"texlab-nightly\"\n"), None, None);
        assert_eq!(s.paths.texlab, Some(PathBuf::from("texlab-nightly")));
    }

    #[test]
    fn valori_non_validi_producono_avvisi_ma_non_errori() {
        let t = r#"
editor_theme = "tema-che-non-esiste"
[build]
default_profile = "inesistente"
[[build.profile]]
name = "final"
engine = "foolatex"
[[build.profile]]
preset = "draft"
"#;
        let (s, avvisi) = Settings::layered(None, Some(t), Some(Path::new("/p")));
        assert_eq!(avvisi.len(), 4, "{avvisi:?}");
        assert_eq!(s.build.default_profile, "final");
        assert_eq!(s.editor_theme, EditorTheme::DEFAULT_ID);
        assert_eq!(s.profile("final").unwrap().engine, Engine::PdfLatex);
    }

    #[test]
    fn aggiorna_tema_preserva_il_toml_esistente() {
        let iniziale = "[build]\ndefault_profile = \"draft\"\n";
        let aggiornato = aggiorna_tema_in_toml(Some(iniziale), "texstudio-dark").unwrap();
        let (s, avvisi) = Settings::layered(Some(&aggiornato), None, None);
        assert!(avvisi.is_empty());
        assert_eq!(s.build.default_profile, "draft");
        assert_eq!(s.editor_theme, "texstudio-dark");
    }

    #[test]
    fn toml_rotto_si_salta_e_gli_altri_livelli_restano() {
        let globale = "[[build.profile]]\nname = \"fast\"\ntimeout_secs = 7\n";
        let (s, avvisi) = Settings::layered(Some(globale), Some("[build\nrotto"), Some(Path::new("/p")));
        assert_eq!(avvisi.len(), 1);
        assert!(avvisi[0].starts_with("telchar.toml:"));
        assert_eq!(s.profile("fast").unwrap().timeout_secs, 7);
    }

    #[test]
    fn senza_file_si_hanno_i_predefiniti() {
        let (s, avvisi) = Settings::layered(None, None, None);
        assert!(avvisi.is_empty());
        assert_eq!(s, Settings::builtin());
    }

    #[test]
    fn il_magic_comment_batte_il_motore_scelto() {
        let mc = MagicComments {
            program: Some(Engine::XeLatex),
            ..MagicComments::default()
        };
        assert_eq!(risolvi_motore(&mc, Engine::PdfLatex), Engine::XeLatex);
        assert_eq!(
            risolvi_motore(&MagicComments::default(), Engine::LuaLatex),
            Engine::LuaLatex
        );
    }

    #[test]
    fn default_profile_ripiega_se_il_nome_e_sparito() {
        let mut s = Settings::builtin();
        s.build.default_profile = "boh".into();
        assert_eq!(s.default_profile().name, "final");
        assert_eq!(s.valida().len(), 1);
        assert_eq!(s.build.default_profile, "final");
    }
}

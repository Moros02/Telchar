//! Caricamento delle impostazioni e dei temi permanenti da disco (il TOML e la logica
//! di precedenza stanno in `telchar_core::settings`; qui solo I/O).

use crate::editor::cwl::cartella_config_utente;
use std::path::{Path, PathBuf};
use telchar_core::cwl::write_atomic;
use telchar_core::theme_import::slugify_theme_id;
use telchar_core::{BuildOptions, EditorTheme, Settings};

/// Template minimale e generico incluso nel binario: ripiego se `Settings.template` manca
/// o non e' leggibile.
pub const TEMPLATE_FALLBACK: &str = include_str!("template.tex");

pub const NOME_CONFIG: &str = "telchar.toml";
/// Sottocartella permanente dentro `<cartella di configurazione>` che raccoglie tutti i temi
/// importati gia' convertiti in formato nativo, pronta anche per future esportazioni complete.
pub const DIR_TEMI: &str = "themes";

/// `<cartella di configurazione>/telchar.toml`.
pub fn percorso_config_globale() -> PathBuf {
    cartella_config_utente().join(NOME_CONFIG)
}

/// `<cartella di configurazione>/themes/`.
pub fn cartella_temi_permanenti() -> PathBuf {
    cartella_config_utente().join(DIR_TEMI)
}

/// Percorso canonico di un tema permanente salvato in `<cartella di configurazione>/themes/<id>.toml`.
pub fn percorso_tema_permanente(theme_id: &str) -> PathBuf {
    let slug = slugify_theme_id(theme_id);
    cartella_temi_permanenti().join(format!("{slug}.toml"))
}

/// Carica tutti i temi nativi `.toml` / `.ttheme` presenti in `<cartella di configurazione>/themes/`.
/// Non effettua alcuna conversione all'avvio: i file sono gia' salvati in formato nativo canonico.
pub fn carica_temi_permanenti() -> Vec<EditorTheme> {
    carica_temi_da_cartella(&cartella_temi_permanenti())
}

fn carica_temi_da_cartella(cartella: &Path) -> Vec<EditorTheme> {
    let mut temi = Vec::new();
    let Ok(entries) = std::fs::read_dir(cartella) else {
        return temi;
    };
    let mut percorsi: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("toml") || ext.eq_ignore_ascii_case("ttheme")
                    })
        })
        .collect();
    percorsi.sort();

    for percorso in percorsi {
        let Ok(testo) = std::fs::read_to_string(&percorso) else {
            continue;
        };
        if let Ok(mut tema) = toml::from_str::<EditorTheme>(&testo) {
            if tema.id.trim().is_empty() {
                if let Some(stem) = percorso.file_stem().and_then(|s| s.to_str()) {
                    tema.id = slugify_theme_id(stem);
                }
            }
            if !tema.id.trim().is_empty() {
                temi.push(tema);
            }
        }
    }
    temi
}

/// Salva in modo atomico un tema gia' normalizzato/convertito nella cartella permanente
/// `<cartella di configurazione>/themes/<id>.toml`, sovrascrivendo l'eventuale file omonimo.
pub fn salva_tema_permanente(theme_id: &str, canonical_toml: &str) -> Result<PathBuf, String> {
    let cartella = cartella_temi_permanenti();
    std::fs::create_dir_all(&cartella).map_err(|e| e.to_string())?;
    let destinazione = percorso_tema_permanente(theme_id);
    write_atomic(&destinazione, canonical_toml).map_err(|e| e.to_string())?;
    Ok(destinazione)
}

/// Elimina un tema personalizzato dalla cartella permanente `<cartella di configurazione>/themes/<id>.toml`.
pub fn elimina_tema_permanente(theme_id: &str) -> Result<(), String> {
    let percorso = percorso_tema_permanente(theme_id);
    if percorso.exists() {
        std::fs::remove_file(&percorso).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Esporta un tema serializzato in `.toml` in qualsiasi percorso scelto dall'utente.
pub async fn esporta_tema_su_file(path: PathBuf, canonical_toml: String) -> Result<PathBuf, String> {
    write_atomic(&path, &canonical_toml).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Elenca i file e le sottocartelle della configurazione utente (inclusa `themes/`)
/// come coppie `(percorso_relativo_archivio, percorso_assoluto_disco)` per la futura
/// funzionalita' di esportazione completa delle impostazioni di Telchar.
pub fn elenca_file_configurazione_esportabili() -> Vec<(PathBuf, PathBuf)> {
    let base = cartella_config_utente();
    let mut out = Vec::new();
    for nome in [NOME_CONFIG, "supersede.tcwl", "scores.tcwl"] {
        let p = base.join(nome);
        if p.is_file() {
            out.push((PathBuf::from(nome), p));
        }
    }
    for sub in [DIR_TEMI, "user_cwl"] {
        let dir = base.join(sub);
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if let Some(file_name) = p.file_name() {
                        out.push((Path::new(sub).join(file_name), p));
                    }
                }
            }
        }
    }
    out
}

/// Lettura sincrona all'avvio (file piccolo, una volta sola). `None` se non esiste.
pub fn leggi_config_globale() -> Option<String> {
    std::fs::read_to_string(percorso_config_globale()).ok()
}

/// Lettura asincrona di un file opzionale: `None` se manca o non e' leggibile.
pub async fn leggi_se_esiste(path: PathBuf) -> Option<String> {
    tokio::fs::read_to_string(path).await.ok()
}

/// Livelli 4 -> 3 -> 2 della precedenza (vedi `Settings::layered_with_themes`), includendo
/// automaticamente i temi permanenti salvati in `<cartella di configurazione>/themes/`.
pub fn costruisci(
    globale: Option<&str>,
    progetto: Option<&str>,
    cartella_progetto: Option<&Path>,
) -> (Settings, Vec<String>) {
    let temi_permanenti = carica_temi_permanenti();
    Settings::layered_with_themes(globale, progetto, cartella_progetto, &temi_permanenti)
}

/// Template per un nuovo documento: `Settings.template` se leggibile, altrimenti il ripiego.
pub fn carica_template(s: &Settings) -> String {
    match &s.template {
        Some(p) => std::fs::read_to_string(p).unwrap_or_else(|_| TEMPLATE_FALLBACK.to_string()),
        None => TEMPLATE_FALLBACK.to_string(),
    }
}

/// Aggiorna `editor_theme` nel file di configurazione globale `telchar.toml`
/// preservando le altre impostazioni esistenti, e restituisce il nuovo contenuto TOML.
pub fn salva_tema_globale(
    globale_esistente: Option<&str>,
    theme_id: &str,
) -> Result<String, String> {
    let aggiornato = telchar_core::settings::aggiorna_tema_in_toml(globale_esistente, theme_id)
        .map_err(|e| e.to_string())?;
    let percorso = percorso_config_globale();
    if let Some(cartella) = percorso.parent() {
        std::fs::create_dir_all(cartella).map_err(|e| e.to_string())?;
    }
    write_atomic(&percorso, &aggiornato).map_err(|e| e.to_string())?;
    Ok(aggiornato)
}

/// Aggiorna `warn_theme_overwrite` nel file di configurazione globale `telchar.toml`
/// preservando le altre impostazioni esistenti, e restituisce il nuovo contenuto TOML.
pub fn salva_avviso_sovrascrittura_tema(
    globale_esistente: Option<&str>,
    warn: bool,
) -> Result<String, String> {
    let aggiornato = telchar_core::settings::aggiorna_avviso_sovrascrittura_tema_in_toml(
        globale_esistente,
        warn,
    )
    .map_err(|e| e.to_string())?;
    let percorso = percorso_config_globale();
    if let Some(cartella) = percorso.parent() {
        std::fs::create_dir_all(cartella).map_err(|e| e.to_string())?;
    }
    write_atomic(&percorso, &aggiornato).map_err(|e| e.to_string())?;
    Ok(aggiornato)
}

/// Aggiorna la sezione `[build_options]` nel file di configurazione globale `telchar.toml`
/// preservando tutte le altre impostazioni esistenti, e restituisce il nuovo contenuto TOML.
pub fn salva_build_options_globale(
    globale_esistente: Option<&str>,
    build_options: &BuildOptions,
) -> Result<String, String> {
    let aggiornato =
        telchar_core::aggiorna_build_options_in_toml(globale_esistente, build_options)
            .map_err(|e| e.to_string())?;
    let percorso = percorso_config_globale();
    if let Some(cartella) = percorso.parent() {
        std::fs::create_dir_all(cartella).map_err(|e| e.to_string())?;
    }
    write_atomic(&percorso, &aggiornato).map_err(|e| e.to_string())?;
    Ok(aggiornato)
}

/// Aggiorna `mostra_warning_sintassi` nel file di configurazione globale `telchar.toml`
/// preservando le altre impostazioni esistenti, e restituisce il nuovo contenuto TOML.
pub fn salva_mostra_warning_sintassi(
    globale_esistente: Option<&str>,
    mostra: bool,
) -> Result<String, String> {
    let aggiornato = telchar_core::settings::aggiorna_mostra_warning_sintassi_in_toml(
        globale_esistente,
        mostra,
    )
    .map_err(|e| e.to_string())?;
    let percorso = percorso_config_globale();
    if let Some(cartella) = percorso.parent() {
        std::fs::create_dir_all(cartella).map_err(|e| e.to_string())?;
    }
    write_atomic(&percorso, &aggiornato).map_err(|e| e.to_string())?;
    Ok(aggiornato)
}

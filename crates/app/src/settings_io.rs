//! Caricamento delle impostazioni da disco (il TOML e la logica di precedenza stanno in
//! `telchar_core::settings`; qui solo I/O).

use crate::editor::cwl::cartella_config_utente;
use std::path::{Path, PathBuf};
use telchar_core::Settings;

/// Template minimale e generico incluso nel binario: ripiego se `Settings.template` manca
/// o non e' leggibile.
pub const TEMPLATE_FALLBACK: &str = include_str!("template.tex");

pub const NOME_CONFIG: &str = "telchar.toml";

/// `<cartella di configurazione>/telchar.toml`.
pub fn percorso_config_globale() -> PathBuf {
    cartella_config_utente().join(NOME_CONFIG)
}

/// Lettura sincrona all'avvio (file piccolo, una volta sola). `None` se non esiste.
pub fn leggi_config_globale() -> Option<String> {
    std::fs::read_to_string(percorso_config_globale()).ok()
}

/// Lettura asincrona di un file opzionale: `None` se manca o non e' leggibile.
pub async fn leggi_se_esiste(path: PathBuf) -> Option<String> {
    tokio::fs::read_to_string(path).await.ok()
}

/// Livelli 4 -> 3 -> 2 della precedenza (vedi `Settings::layered`).
pub fn costruisci(
    globale: Option<&str>,
    progetto: Option<&str>,
    cartella_progetto: Option<&Path>,
) -> (Settings, Vec<String>) {
    Settings::layered(globale, progetto, cartella_progetto)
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
    std::fs::write(&percorso, &aggiornato).map_err(|e| e.to_string())?;
    Ok(aggiornato)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn il_ripiego_e_un_documento_valido() {
        assert!(TEMPLATE_FALLBACK.contains("\\documentclass"));
        assert!(TEMPLATE_FALLBACK.contains("\\begin{document}"));
        assert!(!TEMPLATE_FALLBACK.contains("Theogonia"));
    }

    #[test]
    fn senza_template_configurato_si_usa_il_ripiego() {
        assert_eq!(carica_template(&Settings::builtin()), TEMPLATE_FALLBACK);
    }

    #[test]
    fn template_configurato_ma_illeggibile_ripiega() {
        let mut s = Settings::builtin();
        s.template = Some(std::env::temp_dir().join("telchar_template_inesistente.tex"));
        assert_eq!(carica_template(&s), TEMPLATE_FALLBACK);
    }

    #[test]
    fn template_configurato_si_legge() {
        let p = std::env::temp_dir().join("telchar_template_prova.tex");
        std::fs::write(&p, "\\documentclass{book}\n").unwrap();
        let mut s = Settings::builtin();
        s.template = Some(p.clone());
        let t = carica_template(&s);
        let _ = std::fs::remove_file(&p);
        assert_eq!(t, "\\documentclass{book}\n");
    }

    #[test]
    fn costruzione_dei_livelli() {
        let (s, avvisi) = costruisci(
            Some("[[build.profile]]\nname = \"draft\"\ntimeout_secs = 9\n"),
            None,
            None,
        );
        assert!(avvisi.is_empty());
        assert_eq!(s.profile("draft").unwrap().timeout_secs, 9);
    }
}

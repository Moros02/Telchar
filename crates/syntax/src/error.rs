//! Tipi di errore espliciti per il sottosistema sintattico `telchar-syntax`.

use std::fmt;

/// Errori che possono verificarsi durante l'inizializzazione o il parsing incrementale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxError {
    /// Errore nel caricamento della grammatica `tree-sitter-latex` nel parser.
    LanguageInit(String),
    /// Il parser non ha restituito un albero sintattico (es. stato interno non valido).
    ParseFailed,
    /// Intervallo o indice di riga non valido fornito dal chiamante durante la lettura a righe.
    InvalidLineIndex {
        /// Indice di riga richiesto (0-based).
        requested: usize,
        /// Numero totale di righe dichiarato dal documento.
        line_count: usize,
    },
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LanguageInit(msg) => {
                write!(f, "errore di inizializzazione della grammatica LaTeX: {msg}")
            }
            Self::ParseFailed => {
                write!(f, "parsing sintattico LaTeX fallito: nessun albero prodotto")
            }
            Self::InvalidLineIndex {
                requested,
                line_count,
            } => write!(
                f,
                "indice di riga fuori intervallo: richiesta riga {requested} su {line_count} righe"
            ),
        }
    }
}

impl std::error::Error for SyntaxError {}

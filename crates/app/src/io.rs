use std::fmt;
use std::path::Path;

/// Distingue l'annullamento (non e' un errore da mostrare) da un errore vero.
#[derive(Debug, Clone)]
pub enum IoError {
    Annullato,
    Fallito(String),
}

impl fmt::Display for IoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IoError::Annullato => write!(f, "Operazione annullata"),
            IoError::Fallito(msg) => write!(f, "{msg}"),
        }
    }
}

pub async fn leggi(path: &Path) -> Result<String, IoError> {
    tokio::fs::read_to_string(path).await.map_err(|e| {
        IoError::Fallito(format!(
            "Impossibile leggere {} (serve UTF-8): {e}",
            path.display()
        ))
    })
}

pub async fn scrivi(path: &Path, testo: String) -> Result<(), IoError> {
    tokio::fs::write(path, testo)
        .await
        .map_err(|e| IoError::Fallito(format!("Errore scrittura {}: {e}", path.display())))
}

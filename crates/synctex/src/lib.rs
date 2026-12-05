//! SyncTeX bidirezionale tramite il CLI `synctex`. Nessuna dipendenza da GUI o da `telchar-pdf`.
//!
//! Coordinate: pagine 0-based nei tipi pubblici (il CLI usa 1-based), punti tipografici con
//! origine in alto a sinistra [DA VERIFICARE con `synctex help` sulla distribuzione in uso].

mod cli;
mod parse;

use std::fmt;
use std::path::{Path, PathBuf};
use telchar_core::{BuildArtifacts, PdfLocation, SourceLocation};

#[derive(Debug, Clone, PartialEq)]
pub enum SyncTexError {
    /// Binario o file `.synctex.gz` mancante.
    NotAvailable(String),
    /// Posizione senza corrispondenza.
    NoMatch,
    Parse(String),
    Io(String),
}

impl fmt::Display for SyncTexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SyncTexError::NotAvailable(m) => write!(f, "non disponibile ({m})"),
            SyncTexError::NoMatch => write!(f, "nessuna corrispondenza"),
            SyncTexError::Parse(m) => write!(f, "output non riconosciuto ({m})"),
            SyncTexError::Io(m) => write!(f, "errore di esecuzione ({m})"),
        }
    }
}

impl std::error::Error for SyncTexError {}

fn verifica_artefatti(artifacts: &BuildArtifacts) -> Result<(), SyncTexError> {
    if !artifacts.synctex.is_file() {
        return Err(SyncTexError::NotAvailable(format!(
            "{} non trovato (serve -synctex=1)",
            artifacts.synctex.display()
        )));
    }
    Ok(())
}

/// Forme del percorso sorgente da provare: il `.synctex.gz` registra i nomi come passati a TeX
/// (spesso relativi alla radice), quindi si prova prima l'assoluto e poi le versioni relative.
pub(crate) fn candidati_input(sorgente: &Path, pdf: &Path) -> Vec<PathBuf> {
    let mut candidati = vec![sorgente.to_path_buf()];
    let dir_pdf = pdf.parent();
    for dir in [dir_pdf, dir_pdf.and_then(Path::parent)].into_iter().flatten() {
        if let Ok(relativo) = sorgente.strip_prefix(dir) {
            candidati.push(relativo.to_path_buf());
        }
    }
    if let Some(nome) = sorgente.file_name() {
        candidati.push(PathBuf::from(nome));
    }
    let mut visti: Vec<PathBuf> = Vec::new();
    for c in candidati {
        if !visti.contains(&c) {
            visti.push(c);
        }
    }
    visti
}

fn normalizza(p: &Path) -> PathBuf {
    p.components().collect()
}

/// Rende assoluto (se possibile) il file riportato da `synctex edit`.
pub(crate) fn risolvi_input(input: &str, pdf: &Path) -> PathBuf {
    let input = normalizza(Path::new(input));
    if input.is_absolute() {
        return input;
    }
    let dir_pdf = pdf.parent();
    let candidati: Vec<PathBuf> = [dir_pdf, dir_pdf.and_then(Path::parent)]
        .into_iter()
        .flatten()
        .map(|d| normalizza(&d.join(&input)))
        .collect();
    if let Some(c) = candidati.iter().find(|c| c.is_file()) {
        return c.clone();
    }
    candidati.into_iter().next().unwrap_or(input)
}

/// Editor -> PDF. Puo' restituire piu' rettangoli.
pub async fn forward(
    artifacts: &BuildArtifacts,
    at: &SourceLocation,
) -> Result<Vec<PdfLocation>, SyncTexError> {
    verifica_artefatti(artifacts)?;
    let cwd = artifacts.pdf.parent();
    for input in candidati_input(&at.file, &artifacts.pdf) {
        let args = vec![
            "view".to_string(),
            "-i".to_string(),
            format!("{}:{}:{}", at.line.max(1), at.column.unwrap_or(0), input.display()),
            "-o".to_string(),
            artifacts.pdf.display().to_string(),
        ];
        let uscita = cli::esegui(&args, cwd).await?;
        match parse::parse_view(&uscita) {
            Ok(posizioni) => return Ok(posizioni),
            Err(SyncTexError::NoMatch) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(SyncTexError::NoMatch)
}

/// PDF -> Editor. `x_pt`, `y_pt` in punti sulla pagina 0-based `page`, origine in alto a sinistra.
pub async fn inverse(
    artifacts: &BuildArtifacts,
    page: usize,
    x_pt: f32,
    y_pt: f32,
) -> Result<SourceLocation, SyncTexError> {
    verifica_artefatti(artifacts)?;
    let args = vec![
        "edit".to_string(),
        "-o".to_string(),
        format!(
            "{}:{:.3}:{:.3}:{}",
            page + 1,
            x_pt,
            y_pt,
            artifacts.pdf.display()
        ),
    ];
    let uscita = cli::esegui(&args, artifacts.pdf.parent()).await?;
    let grezzo = parse::parse_edit(&uscita)?;
    Ok(SourceLocation {
        file: risolvi_input(&grezzo.input, &artifacts.pdf),
        line: grezzo.line,
        column: grezzo.column,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidati_assoluto_relativo_e_nome() {
        let c = candidati_input(
            Path::new("/tmp/doc/sez/a.tex"),
            Path::new("/tmp/doc/out/main.pdf"),
        );
        assert_eq!(
            c,
            vec![
                PathBuf::from("/tmp/doc/sez/a.tex"),
                PathBuf::from("sez/a.tex"),
                PathBuf::from("a.tex"),
            ]
        );
    }

    #[test]
    fn candidati_senza_duplicati() {
        let c = candidati_input(Path::new("/tmp/doc/main.tex"), Path::new("/tmp/doc/main.pdf"));
        assert_eq!(
            c,
            vec![
                PathBuf::from("/tmp/doc/main.tex"),
                PathBuf::from("main.tex"),
                PathBuf::from("doc/main.tex"),
            ]
        );
    }

    #[test]
    fn input_assoluto_resta_tale() {
        let assoluto = std::env::temp_dir().join("x.tex");
        let r = risolvi_input(assoluto.to_str().unwrap(), Path::new("/a/b/main.pdf"));
        assert_eq!(r, assoluto);
    }

    #[test]
    fn input_relativo_si_risolve_rispetto_al_pdf() {
        let r = risolvi_input("./sez/intro.tex", Path::new("/telchar_inesistente/out/main.pdf"));
        assert_eq!(r, PathBuf::from("/telchar_inesistente/out/sez/intro.tex"));
    }

    #[test]
    fn errori_hanno_una_descrizione() {
        assert!(SyncTexError::NoMatch.to_string().contains("corrispondenza"));
        assert!(SyncTexError::NotAvailable("x".into()).to_string().contains('x'));
    }
}

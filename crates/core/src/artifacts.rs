use std::path::{Path, PathBuf};

/// Percorsi dei file prodotti da una build (rispettano `-output-directory` e `-jobname`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildArtifacts {
    pub pdf: PathBuf,
    pub log: PathBuf,
    pub synctex: PathBuf, // .synctex.gz
    pub aux: PathBuf,
    pub bcf: PathBuf,
    pub bbl: PathBuf,
}

impl BuildArtifacts {
    /// Costruisce gli artefatti a partire da un PDF già esistente (aperto a mano o compilato in
    /// una sessione precedente). Funzione pura: nessun accesso al disco.
    ///
    /// Gli altri file si assumono nella stessa cartella del PDF e con lo stesso nome base
    /// (`<stem>.synctex.gz`, `<stem>.log`, `<stem>.aux`, `<stem>.bcf`, `<stem>.bbl`).
    pub fn from_pdf(pdf_path: PathBuf) -> Self {
        let cartella = pdf_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let nome = pdf_path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let accanto = |estensione: &str| cartella.join(format!("{nome}.{estensione}"));

        Self {
            synctex: accanto("synctex.gz"),
            log: accanto("log"),
            aux: accanto("aux"),
            bcf: accanto("bcf"),
            bbl: accanto("bbl"),
            pdf: pdf_path,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_pdf_deriva_i_file_accanto_al_pdf() {
        let a = BuildArtifacts::from_pdf(PathBuf::from("/tmp/doc/main.pdf"));
        assert_eq!(a.pdf, PathBuf::from("/tmp/doc/main.pdf"));
        assert_eq!(a.synctex, PathBuf::from("/tmp/doc/main.synctex.gz"));
        assert_eq!(a.log, PathBuf::from("/tmp/doc/main.log"));
        assert_eq!(a.aux, PathBuf::from("/tmp/doc/main.aux"));
        assert_eq!(a.bcf, PathBuf::from("/tmp/doc/main.bcf"));
        assert_eq!(a.bbl, PathBuf::from("/tmp/doc/main.bbl"));
    }

    #[test]
    fn from_pdf_con_percorso_relativo() {
        let a = BuildArtifacts::from_pdf(PathBuf::from("main.pdf"));
        assert_eq!(a.pdf, PathBuf::from("main.pdf"));
        assert_eq!(a.synctex, PathBuf::from("main.synctex.gz"));
        assert_eq!(a.log, PathBuf::from("main.log"));
        assert_eq!(a.aux, PathBuf::from("main.aux"));
    }

    #[test]
    fn from_pdf_con_punti_nel_nome() {
        let a = BuildArtifacts::from_pdf(PathBuf::from("/x/tesi.v2.pdf"));
        assert_eq!(a.synctex, PathBuf::from("/x/tesi.v2.synctex.gz"));
        assert_eq!(a.log, PathBuf::from("/x/tesi.v2.log"));
    }

    #[test]
    fn from_pdf_con_cartella_di_output() {
        let a = BuildArtifacts::from_pdf(PathBuf::from("/tmp/doc/out/tesi.pdf"));
        assert_eq!(a.log, PathBuf::from("/tmp/doc/out/tesi.log"));
        assert_eq!(a.bbl, PathBuf::from("/tmp/doc/out/tesi.bbl"));
    }
}

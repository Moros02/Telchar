use std::path::PathBuf;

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

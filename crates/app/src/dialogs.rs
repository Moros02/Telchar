//! Dialoghi nativi del sistema operativo (unica parte che dipende da `rfd`).
//! Restituiscono `None` se l'utente annulla.

use std::path::PathBuf;

pub async fn scegli_file_da_aprire() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .add_filter("File LaTeX", &["tex"])
        .pick_file()
        .await
        .map(|h| h.path().to_path_buf())
}

pub async fn scegli_file_da_salvare() -> Option<PathBuf> {
    let path = rfd::AsyncFileDialog::new()
        .add_filter("File LaTeX", &["tex"])
        .set_file_name("documento.tex")
        .save_file()
        .await?
        .path()
        .to_path_buf();

    // pdflatex vuole l'estensione: se l'utente l'ha omessa, la aggiungiamo.
    Some(if path.extension().is_none() {
        path.with_extension("tex")
    } else {
        path
    })
}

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

/// Dialogo per aprire un PDF già compilato. `cartella_iniziale` (cartella del file o del
/// progetto corrente, se nota) è la cartella da cui parte la selezione.
pub async fn scegli_pdf(cartella_iniziale: Option<PathBuf>) -> Option<PathBuf> {
    let mut dialogo = rfd::AsyncFileDialog::new().add_filter("File PDF", &["pdf"]);
    if let Some(cartella) = cartella_iniziale {
        dialogo = dialogo.set_directory(cartella);
    }
    dialogo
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

/// Dialogo per selezionare una cartella (usato per importare o esportare preset CWL).
pub async fn scegli_cartella(cartella_iniziale: Option<PathBuf>) -> Option<PathBuf> {
    let mut dialogo = rfd::AsyncFileDialog::new();
    if let Some(cartella) = cartella_iniziale {
        dialogo = dialogo.set_directory(cartella);
    }
    dialogo
        .pick_folder()
        .await
        .map(|h| h.path().to_path_buf())
}

/// Dialogo per creare un nuovo dizionario `.tcwl` vuoto nella cartella utente `user_cwl`.
pub async fn scegli_nuovo_tcwl(cartella_utente: PathBuf) -> Option<PathBuf> {
    let path = rfd::AsyncFileDialog::new()
        .add_filter("Dizionario Telchar", &["tcwl"])
        .set_directory(cartella_utente)
        .set_file_name("nuovo_dizionario.tcwl")
        .save_file()
        .await?
        .path()
        .to_path_buf();

    Some(if path.extension().is_none() {
        path.with_extension("tcwl")
    } else {
        path
    })
}

/// Dialogo per selezionare un file tema da importare (Telchar `.toml`/`.ttheme` o VS Code `.json`/`.jsonc`).
pub async fn scegli_tema_da_importare() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .add_filter(
            "Temi Telchar / VS Code",
            &["toml", "ttheme", "json", "jsonc"],
        )
        .add_filter("Tutti i file", &["*"])
        .pick_file()
        .await
        .map(|h| h.path().to_path_buf())
}

/// Dialogo per esportare un tema personalizzato in formato `.toml`.
/// Accetta un `impl AsRef<str>` (`&str` o `String`) per consentire il passaggio owned nei future `'static`.
pub async fn scegli_file_esporta_tema(nome_predefinito: impl AsRef<str>) -> Option<PathBuf> {
    let path = rfd::AsyncFileDialog::new()
        .add_filter("Tema Telchar", &["toml"])
        .set_file_name(nome_predefinito.as_ref())
        .save_file()
        .await?
        .path()
        .to_path_buf();

    Some(if path.extension().is_none() {
        path.with_extension("toml")
    } else {
        path
    })
}

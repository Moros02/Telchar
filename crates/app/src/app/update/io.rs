use crate::app::{id_scroll_editor, IoMessage, Message, Telchar};
use crate::dialogs;
use crate::io::{leggi, scrivi, IoError};
use iced::widget::{scrollable, text_editor};
use iced::Task;
use std::path::{Path, PathBuf};
use telchar_core::{parse_magic_comments, BuildArtifacts};

// --- Funzioni pure ---

/// Radice di compilazione di un `.tex` appena aperto: `% !TeX root = ...` (relativo alla
/// cartella del file) oppure il file stesso. Stessa regola usata da `avvia_esecuzione`.
pub(crate) fn radice_per(path: &Path, testo: &str) -> PathBuf {
    match parse_magic_comments(testo).root {
        Some(r) => match path.parent() {
            Some(cartella) => cartella.join(r),
            None => r,
        },
        None => path.to_path_buf(),
    }
}

/// PDF atteso accanto alla radice di compilazione del `.tex` aperto (profili predefiniti:
/// nessun `-output-directory` né `-jobname`).
pub(crate) fn pdf_atteso(path: &Path, testo: &str) -> PathBuf {
    radice_per(path, testo).with_extension("pdf")
}

// --- Operazioni asincrone composte (dialogo + file system) ---

async fn apri() -> Result<(PathBuf, String), IoError> {
    let path = dialogs::scegli_file_da_aprire()
        .await
        .ok_or(IoError::Annullato)?;
    let testo = leggi(&path).await?;
    Ok((path, testo))
}

pub(crate) async fn salva(
    path_esistente: Option<PathBuf>,
    testo: String,
) -> Result<PathBuf, IoError> {
    let path = match path_esistente {
        Some(p) => p,
        None => dialogs::scegli_file_da_salvare()
            .await
            .ok_or(IoError::Annullato)?,
    };
    scrivi(&path, testo).await?;
    Ok(path)
}

impl Telchar {
    pub(crate) fn apri_file(&self) -> Task<Message> {
        Task::perform(apri(), |r| Message::Io(IoMessage::FileAperto(r)))
    }

    pub(crate) fn salva_file(&self) -> Task<Message> {
        Task::perform(
            salva(self.file_corrente.clone(), self.contenuto.text()),
            |r| Message::Io(IoMessage::FileSalvato(r)),
        )
    }

    pub(crate) fn update_io(&mut self, messaggio: IoMessage) -> Task<Message> {
        match messaggio {
            IoMessage::FileAperto(Ok((path, testo))) => {
                let pdf = pdf_atteso(&path, &testo);
                self.contenuto = text_editor::Content::with_text(&testo);
                crate::editor::sintassi::aggiorna_albero_intero(&mut self.syntax, &self.contenuto);
                self.stato = path.display().to_string();
                self.file_corrente = Some(path.clone());
                self.modificato = false;
                self.build_diagnostics.clear();
                self.lsp_diagnostics.clear();
                self.diagnostics.clear();
                self.ultimo_output = None;
                self.menu_editor = None;
                self.completamento = None;
                // Chiude il documento precedente presso il server, apre il nuovo e chiede l'Outline.
                self.lsp_apri_documento(path, testo);

                match self.riga_pendente.take() {
                    // Salto da SyncTeX (ricerca inversa) o da Go to Definition: si resta nello
                    // stesso progetto, quindi il PDF mostrato resta com'e' (e con lui gli
                    // artefatti SyncTeX).
                    Some(riga) => self.vai_a_riga(riga),
                    None => {
                        self.azzera_pdf();
                        // PDF gia' compilato accanto alla radice: lo si carica subito.
                        let carica_pdf = if pdf.is_file() {
                            self.carica_pdf(BuildArtifacts::from_pdf(pdf))
                        } else {
                            Task::none()
                        };
                        let in_cima = scrollable::scroll_to(
                            id_scroll_editor(),
                            scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
                        );
                        Task::batch([in_cima, carica_pdf])
                    }
                }
            }
            IoMessage::FileAperto(Err(IoError::Annullato)) => {
                self.riga_pendente = None;
                Task::none()
            }
            IoMessage::FileAperto(Err(e)) => {
                self.riga_pendente = None;
                self.stato = e.to_string();
                Task::none()
            }
            IoMessage::FileSalvato(Ok(path)) => {
                self.stato = path.display().to_string();
                self.file_corrente = Some(path.clone());
                self.modificato = false;
                if self.cwl.ricarica_se_file_utente(&path) {
                    self.stato = format!("Configurazione CWL ricaricata: {}", path.display());
                }
                self.lsp_dopo_salvataggio(&path);
                Task::none()
            }
            IoMessage::FileSalvato(Err(IoError::Annullato)) => Task::none(),
            IoMessage::FileSalvato(Err(e)) => {
                self.stato = e.to_string();
                Task::none()
            }
            IoMessage::SalvatoPerCompilare(id, risultato) => {
                self.salvato_per_compilare(id, risultato)
            }
            IoMessage::NuovoTcwlScelto(Some(path)) => {
                let nome = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("nuovo_dizionario");
                match self.cwl.crea_tcwl_vuoto(nome) {
                    Ok(creato) => self.apri_file_config_cwl(creato),
                    Err(e) => {
                        self.stato = format!("Errore creazione .tcwl: {e}");
                        Task::none()
                    }
                }
            }
            IoMessage::NuovoTcwlScelto(None) => Task::none(),

            IoMessage::CartellaImportScelta(Some(dir)) => {
                match self.cwl.importa_preset_utente(&dir) {
                    Ok(n) => {
                        self.stato = format!("Importati {n} file preset in user_cwl");
                    }
                    Err(e) => {
                        self.stato = format!("Errore importazione preset: {e}");
                    }
                }
                Task::none()
            }
            IoMessage::CartellaImportScelta(None) => Task::none(),

            IoMessage::CartellaExportScelta {
                cartella: Some(dir),
                come_cwl,
            } => {
                match self.cwl.esporta_preset_utente(&dir, come_cwl) {
                    Ok(n) => {
                        let fmt = if come_cwl { ".cwl" } else { ".tcwl" };
                        self.stato = format!("Esportati {n} file ({fmt}) in {}", dir.display());
                    }
                    Err(e) => {
                        self.stato = format!("Errore esportazione preset: {e}");
                    }
                }
                Task::none()
            }
            IoMessage::CartellaExportScelta {
                cartella: None, ..
            } => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn senza_magic_comment_la_radice_e_il_file_stesso() {
        let path = Path::new("/tmp/doc/main.tex");
        assert_eq!(radice_per(path, "\\documentclass{article}\n"), path);
    }

    #[test]
    fn root_relativo_si_risolve_rispetto_alla_cartella_del_file() {
        let path = Path::new("/tmp/doc/sez/intro.tex");
        let radice = radice_per(path, "% !TeX root = ../main.tex\n\\section{A}\n");
        assert_eq!(radice, PathBuf::from("/tmp/doc/sez").join("../main.tex"));
    }

    #[test]
    fn root_nella_stessa_cartella() {
        let path = Path::new("/tmp/doc/cap1.tex");
        let radice = radice_per(path, "%!TEX root = main.tex\n");
        assert_eq!(radice, PathBuf::from("/tmp/doc/main.tex"));
    }

    #[test]
    fn root_assoluto_resta_tale() {
        let assoluto = std::env::temp_dir().join("progetto").join("main.tex");
        let testo = format!("% !TeX root = {}\n", assoluto.display());
        let radice = radice_per(Path::new("/tmp/doc/sez/a.tex"), &testo);
        assert_eq!(radice, assoluto);
    }

    #[test]
    fn pdf_atteso_accanto_al_file() {
        assert_eq!(
            pdf_atteso(Path::new("/tmp/doc/main.tex"), "\\begin{document}\n"),
            PathBuf::from("/tmp/doc/main.pdf")
        );
    }

    #[test]
    fn pdf_atteso_segue_la_radice_dei_magic_comments() {
        assert_eq!(
            pdf_atteso(Path::new("/tmp/doc/sez/a.tex"), "% !TeX root = ../main.tex\n"),
            PathBuf::from("/tmp/doc/sez").join("../main.pdf")
        );
    }

    #[test]
    fn pdf_atteso_con_percorso_senza_cartella() {
        assert_eq!(
            pdf_atteso(Path::new("main.tex"), ""),
            PathBuf::from("main.pdf")
        );
    }

    #[test]
    fn magic_comment_oltre_le_prime_50_righe_si_ignora() {
        let mut testo = "\n".repeat(60);
        testo.push_str("% !TeX root = altro.tex\n");
        assert_eq!(
            pdf_atteso(Path::new("/tmp/doc/main.tex"), &testo),
            PathBuf::from("/tmp/doc/main.pdf")
        );
    }
}

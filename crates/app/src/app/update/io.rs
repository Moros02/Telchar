use crate::app::{id_scroll_editor, IoMessage, Message, Telchar};
use crate::dialogs;
use crate::io::{leggi, scrivi, IoError};
use iced::widget::{scrollable, text_editor};
use iced::Task;
use std::path::PathBuf;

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
                self.contenuto = text_editor::Content::with_text(&testo);
                self.stato = path.display().to_string();
                self.file_corrente = Some(path);
                self.modificato = false;
                self.diagnostics.clear();
                self.ultimo_output = None;
                self.azzera_pdf();
                scrollable::scroll_to(
                    id_scroll_editor(),
                    scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
                )
            }
            IoMessage::FileAperto(Err(IoError::Annullato)) => Task::none(),
            IoMessage::FileAperto(Err(e)) => {
                self.stato = e.to_string();
                Task::none()
            }
            IoMessage::FileSalvato(Ok(path)) => {
                self.stato = path.display().to_string();
                self.file_corrente = Some(path);
                self.modificato = false;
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
        }
    }
}

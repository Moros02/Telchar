use crate::command::Command;
use crate::io::IoError;
use iced::widget::{scrollable, text_editor};
use iced::Point;
use std::path::PathBuf;
use std::sync::Arc;
use telchar_build::{BuildEvent, BuildId};
use telchar_core::{BuildArtifacts, PdfLocation, SourceLocation};
use telchar_pdf::PdfEvent;
use telchar_synctex::SyncTexError;

#[derive(Debug, Clone)]
pub enum Message {
    Command(Command),
    Editor(EditorMessage),
    Io(IoMessage),
    Build(BuildEventMsg),
    Pdf(PdfEventMsg),
}

#[derive(Debug, Clone)]
pub enum EditorMessage {
    Action(text_editor::Action),
    Scrolled(scrollable::Viewport),
    LogAction(text_editor::Action),
}

#[derive(Debug, Clone)]
pub enum IoMessage {
    FileAperto(Result<(PathBuf, String), IoError>),
    FileSalvato(Result<PathBuf, IoError>),
    SalvatoPerCompilare(BuildId, Result<PathBuf, IoError>),
}

#[derive(Debug, Clone)]
pub enum BuildEventMsg {
    Evento(BuildEvent),
}

#[derive(Debug, Clone)]
pub enum PdfEventMsg {
    /// PDF letto in RAM: (generation, artefatti della build che lo ha prodotto, byte).
    FileLetto(Result<(u64, BuildArtifacts, Arc<[u8]>), String>),
    /// Evento del worker pdfium.
    Worker(PdfEvent),
    /// Scorrimento del viewer continuo.
    Scrolled(scrollable::Viewport),
    /// Posizione del mouse nel contenuto dello scrollable (origine = angolo della pila di pagine).
    Moved(Point),
    Clicked,
    ForwardResult(Result<Vec<PdfLocation>, SyncTexError>),
    InverseResult(Result<SourceLocation, SyncTexError>),
    /// Scadenza dell'overlay con il token con cui e' stato creato.
    OverlayScaduto(u64),
}

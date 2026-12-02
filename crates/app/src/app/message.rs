use crate::command::Command;
use crate::io::IoError;
use iced::widget::{scrollable, text_editor};
use std::path::PathBuf;
use std::sync::Arc;
use telchar_build::{BuildEvent, BuildId};
use telchar_pdf::PdfPageData;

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
    Loaded(Result<(Arc<Vec<u8>>, PdfPageData), String>),
    Rendered(Result<PdfPageData, String>),
}

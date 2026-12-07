use crate::command::Command;
use crate::io::IoError;
use iced::widget::{scrollable, text_editor};
use iced::Point;
use std::path::PathBuf;
use std::sync::Arc;
use telchar_build::{BuildEvent, BuildId};
use telchar_core::{BuildArtifacts, PdfLocation, SourceLocation};
use telchar_lsp::LspEvent;
use telchar_pdf::PdfEvent;
use telchar_synctex::SyncTexError;

#[derive(Debug, Clone)]
pub enum Message {
    Command(Command),
    Editor(EditorMessage),
    Io(IoMessage),
    Build(BuildEventMsg),
    Pdf(PdfEventMsg),
    Lsp(LspEventMsg),
    Layout(crate::ui::layout::LayoutMessage),
}

#[derive(Debug, Clone)]
pub enum EditorMessage {
    Action(text_editor::Action),
    Scrolled(scrollable::Viewport),
    LogAction(text_editor::Action),
    /// Posizione del mouse relativa al pannello dell'editor (serve al menu contestuale).
    Moved(Point),
    /// Tasto destro sull'editor: apre il menu contestuale nell'ultima posizione nota.
    RightClicked,
    /// Chiude il menu contestuale dell'editor.
    ChiudiMenu,
}

#[derive(Debug, Clone)]
pub enum IoMessage {
    FileAperto(Result<(PathBuf, String), IoError>),
    FileSalvato(Result<PathBuf, IoError>),
    SalvatoPerCompilare(BuildId, Result<PathBuf, IoError>),
    NuovoTcwlScelto(Option<PathBuf>),
    CartellaImportScelta(Option<PathBuf>),
    CartellaExportScelta {
        cartella: Option<PathBuf>,
        come_cwl: bool,
    },
}

#[derive(Debug, Clone)]
pub enum BuildEventMsg {
    Evento(BuildEvent),
}

#[derive(Debug, Clone)]
pub enum LspEventMsg {
    /// Evento del client LSP.
    Evento(LspEvent),
    /// Scadenza del debounce di `didChange`, con il token con cui e' stato programmato.
    DebounceScaduto(u64),
    SalvaScores(u64),
}

#[derive(Debug, Clone)]
pub enum PdfEventMsg {
    /// PDF letto in RAM: (generation, artefatti della build che lo ha prodotto, byte).
    FileLetto(Result<(u64, BuildArtifacts, Arc<[u8]>), String>),
    /// Esito del dialogo "Apri PDF" (`None` = annullato).
    PdfScelto(Option<PathBuf>),
    /// Evento del worker pdfium.
    Worker(PdfEvent),
    /// Scorrimento del viewer continuo.
    Scrolled(scrollable::Viewport),
    /// Posizione del mouse nel contenuto dello scrollable (origine = angolo della pila di pagine).
    Moved(Point),
    /// Posizione del mouse relativa al pannello del viewer (origine del menu contestuale).
    MovedPannello(Point),
    /// Tasto destro sul contenuto del viewer.
    RightClicked,
    /// Voce "Vai al sorgente" del menu contestuale.
    VaiAlSorgente,
    /// Chiude il menu contestuale del viewer.
    ChiudiMenu,
    ForwardResult(Result<Vec<PdfLocation>, SyncTexError>),
    InverseResult(Result<SourceLocation, SyncTexError>),
    /// Scadenza dell'overlay con il token con cui e' stato creato.
    OverlayScaduto(u64),
}

use super::ServerId;
use crate::command::Command;
use crate::fs_logic::FsEvent;
use crate::io::IoError;
use crate::ui::finestra::FinestraMessage;
use iced::widget::{scrollable, text_editor};
use iced::{Point, Size};
use std::path::PathBuf;
use std::sync::Arc;
use telchar_build::{BuildEvent, BuildId};
use telchar_core::{
    BuildArtifacts, KeyStrokeSpec, KeybindingCategory, PdfLocation, SourceLocation,
};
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
    Terminale(TerminaleMessage),
    Keybindings(KeybindingsMessage),
    Layout(crate::ui::layout::LayoutMessage),
    Finestra(FinestraMessage),
    FinestraRidimensionata(Size),
    /// Apre/chiude il pannello laterale "Temi" al passaggio del mouse nel menu "Opzioni".
    HoverMenuTemi(bool),
}

#[derive(Debug, Clone)]
pub enum KeybindingsMessage {
    TastoPremuto(iced::keyboard::Key, iced::keyboard::Modifiers),
    Chiudi,
    RicercaCambiata(String),
    CategoriaSelezionata(Option<KeybindingCategory>),
    IniziaCattura(&'static str),
    AnnullaCattura,
    TastoCatturato(KeyStrokeSpec),
    RimuoviBinding(&'static str),
    RipristinaSingolo(&'static str),
    RipristinaTutti,
    Applica,
    SalvaEChiudi,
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
    /// Testo digitato nel campo "Cerca" della barra Find & Replace.
    FindQuery(String),
    /// Testo digitato nel campo "Sostituisci con".
    ReplaceText(String),
    /// Esegue un'azione classica di editing testo con supporto UndoHistory.
    KeyAction(crate::editor::history::EditorKeyAction),
}

/// Esito del salvataggio di tutti i buffer modificati del progetto prima di una build.
#[derive(Debug, Clone)]
pub struct SalvatiProgetto {
    /// Percorso del buffer attivo (scelto dal dialogo se era senza nome).
    pub attivo: PathBuf,
    /// Altri buffer del progetto salvati insieme a quello attivo.
    pub altri: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub enum IoMessage {
    FileAperto(Result<(PathBuf, String), IoError>),
    FileSalvato(Result<PathBuf, IoError>),
    SalvatoPerCompilare(BuildId, Result<SalvatiProgetto, IoError>),
    NuovoTcwlScelto(Option<PathBuf>),
    CartellaImportScelta(Option<PathBuf>),
    CartellaExportScelta {
        cartella: Option<PathBuf>,
        come_cwl: bool,
    },
    /// File tema selezionato dal dialogo "Importa tema...".
    TemaScelto(Option<PathBuf>),
    /// Percorso scelto per esportare un tema in formato `.toml`.
    FileExportTemaScelto {
        path: Option<PathBuf>,
        toml: String,
    },
    /// Esito della scrittura su disco del tema esportato.
    TemaEsportato(Result<PathBuf, String>),
    /// Evento del file system (`notify`).
    Fs(FsEvent),
    /// Scadenza del debounce degli eventi per percorso, con il token con cui e' stata programmata.
    FsDebounce(PathBuf, u64),
    /// Contenuto su disco di un `.tex`/`.bib` aperto, letto dopo un evento.
    FsSorgenteLetto(PathBuf, Result<String, IoError>),
    /// Hash del PDF su disco dopo un evento (`None` = non leggibile).
    FsPdfLetto(PathBuf, Option<u64>),
    /// Elenco `.tex`/`.bib` della cartella di progetto (pannello File).
    ElencoProgetto(Vec<PathBuf>),
    /// Contenuto di `telchar.toml` del progetto (`None` = assente).
    ConfigProgetto(Option<String>),
}

#[derive(Debug, Clone)]
pub enum BuildEventMsg {
    Evento(BuildEvent),
    /// Testo digitato nella barra di input `stdin` durante una build interattiva.
    StdinInput(String),
    /// Invio della riga corrente allo `stdin` del processo di compilazione.
    InviaStdin,
}

#[derive(Debug, Clone)]
pub enum LspEventMsg {
    /// Evento di uno dei client LSP (texlab, ltex-ls).
    Evento(ServerId, LspEvent),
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

#[derive(Debug, Clone)]
pub enum TerminaleEvent {
    /// Frammento di output ricevuto da stdout/stderr della shell.
    Output(String),
    /// Il processo della shell e' terminato con eventuale codice di uscita.
    Terminato(Option<i32>),
    /// Errore nell'avvio o nell'esecuzione della shell.
    Errore(String),
}

#[derive(Debug, Clone)]
pub enum TerminaleMessage {
    /// Azione sull'area testuale read-only del terminale (selezione, copia, scorrimento).
    Action(text_editor::Action),
    /// Testo digitato nella riga di input comandi del terminale.
    InputChanged(String),
    /// Invio del comando corrente allo `stdin` della shell persistente.
    InviaComando,
    /// Evento asincrono dal processo shell con generazione per scartare stream superati.
    Evento(u64, TerminaleEvent),
}
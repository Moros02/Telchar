mod message;
mod scheduler;
mod update;

pub use message::{BuildEventMsg, EditorMessage, IoMessage, Message, PdfEventMsg};

use crate::command::{self, Command};
use iced::keyboard;
use iced::widget::{image, scrollable, text_editor};
use iced::{Subscription, Task};
use scheduler::BuildScheduler;
use std::path::PathBuf;
use std::sync::Arc;
use telchar_build::{AuxFingerprint, BuildCanceller, CompileOutput};
use telchar_core::{Diagnostic, Engine, Preset};

const TEMPLATE: &str = include_str!("../template.tex");

/// Identificatore dello `scrollable` che contiene numeri di riga + editor.
pub fn id_scroll_editor() -> scrollable::Id {
    scrollable::Id::new("editor")
}

pub struct Telchar {
    // --- documento ---
    pub file_corrente: Option<PathBuf>,
    pub contenuto: text_editor::Content,
    pub log_content: text_editor::Content,
    #[allow(dead_code)] // sara' letto da SyncTeX
    pub ultimo_output: Option<CompileOutput>,
    pub diagnostics: Vec<Diagnostic>,
    pub stato: String,
    pub modificato: bool,
    /// Ultima area visibile dell'editor (serve a seguire il cursore).
    pub editor_viewport: Option<scrollable::Viewport>,

    // --- build ---
    pub scheduler: BuildScheduler,
    pub canceller: Option<BuildCanceller>,
    pub profilo: Preset,
    pub motore: Engine,
    /// Radice dell'ultima build (puo' differire dal file aperto: `% !TeX root`).
    pub radice_build: Option<PathBuf>,
    /// Impronta bibliografica dell'ultima build riuscita, con la sua radice.
    pub impronta_bib: Option<(PathBuf, AuxFingerprint)>,

    // --- visualizzatore PDF ---
    pub pdf_bytes: Option<Arc<Vec<u8>>>,
    pub pagina_handle: Option<image::Handle>,
    pub pagina_corrente: usize, // 0-based
    pub total_pages: usize,
    pub zoom: f32,
    pub errore_pdf: Option<String>,
}

impl Telchar {
    pub fn new() -> (Self, Task<Message>) {
        (
            Self {
                file_corrente: None,
                contenuto: text_editor::Content::with_text(TEMPLATE),
                log_content: text_editor::Content::with_text(
                    "Pronto. Premi F5 per salvare e compilare.",
                ),
                ultimo_output: None,
                diagnostics: Vec::new(),
                stato: "Nuovo file".into(),
                modificato: true,
                editor_viewport: None,

                scheduler: BuildScheduler::default(),
                canceller: None,
                profilo: Preset::Final,
                motore: Engine::PdfLatex,
                radice_build: None,
                impronta_bib: None,

                pdf_bytes: None,
                pagina_handle: None,
                pagina_corrente: 0,
                total_pages: 0,
                zoom: 1.0,
                errore_pdf: None,
            },
            Task::none(),
        )
    }

    pub fn title(&self) -> String {
        let nome = self
            .file_corrente
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("senza titolo");
        let asterisco = if self.modificato { " *" } else { "" };
        format!("{nome}{asterisco} - Telchar")
    }

    pub fn subscription(&self) -> Subscription<Message> {
        keyboard::on_key_press(|key, modifiers| {
            command::da_tasto(&key, modifiers).map(Message::Command)
        })
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Command(comando) => self.update_command(comando),
            Message::Editor(m) => self.update_editor(m),
            Message::Io(m) => self.update_io(m),
            Message::Build(m) => self.update_build(m),
            Message::Pdf(m) => self.update_pdf(m),
        }
    }

    fn update_command(&mut self, comando: Command) -> Task<Message> {
        match comando {
            Command::Open => self.apri_file(),
            Command::Save => self.salva_file(),
            Command::Build => self.avvia_build(),
            Command::BuildWith(nome) => {
                if let Some(preset) = Preset::from_name(&nome) {
                    self.profilo = preset;
                }
                self.avvia_build()
            }
            Command::CancelBuild => self.annulla_build(),
            Command::SelectProfile(nome) => {
                if let Some(preset) = Preset::from_name(&nome) {
                    self.profilo = preset;
                }
                Task::none()
            }
            Command::SelectEngine(motore) => {
                self.motore = motore;
                Task::none()
            }
            Command::GoToLine(riga) => self.vai_a_riga(riga),
            Command::PdfPrevPage => self.pagina_precedente(),
            Command::PdfNextPage => self.pagina_successiva(),
            Command::PdfZoomIn => self.zoom_in(),
            Command::PdfZoomOut => self.zoom_out(),
            Command::SaveAs | Command::ForwardSearch => Task::none(),
        }
    }
}

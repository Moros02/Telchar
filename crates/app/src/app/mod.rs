mod message;
mod scheduler;
mod update;

pub use message::{BuildEventMsg, EditorMessage, IoMessage, Message, PdfEventMsg};

use crate::command::{self, Command};
use iced::keyboard;
use iced::widget::{image, scrollable, text_editor};
use iced::{Point, Subscription, Task};
use scheduler::BuildScheduler;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;
use telchar_build::{AuxFingerprint, BuildCanceller, CompileOutput};
use telchar_core::{BuildArtifacts, Diagnostic, Engine, Preset};
use telchar_pdf::units::{PageLayout, ZOOM_MILLI_100};
use telchar_pdf::{PageSize, PdfOverlay, PdfWorker};

const TEMPLATE: &str = include_str!("../template.tex");

/// Altezza assunta per il viewer PDF finche' non arriva il primo evento di scorrimento.
const ALTEZZA_VISTA_INIZIALE: f32 = 1600.0;

/// Identificatore dello `scrollable` che contiene numeri di riga + editor.
pub fn id_scroll_editor() -> scrollable::Id {
    scrollable::Id::new("editor")
}

/// Identificatore dello `scrollable` del viewer PDF a scorrimento continuo.
pub fn id_scroll_pdf() -> scrollable::Id {
    scrollable::Id::new("pdf")
}

/// Ultimo stato di scorrimento noto del viewer PDF (aggiornato anche dagli scroll programmatici).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfScroll {
    pub x: f32,
    pub y: f32,
    pub altezza: f32,
}

impl Default for PdfScroll {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            altezza: ALTEZZA_VISTA_INIZIALE,
        }
    }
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

    // --- visualizzatore PDF (scorrimento continuo virtualizzato) ---
    pub pdf_worker: Option<PdfWorker>,
    /// Incrementata a ogni nuovo PDF: i risultati con generation diversa si scartano (I5).
    pub pdf_generation: u64,
    /// Artefatti della build che ha prodotto il PDF mostrato (per SyncTeX).
    pub pdf_artifacts: Option<BuildArtifacts>,
    pub pdf_pagine: Vec<PageSize>,
    pub pdf_layout: Option<PageLayout>,
    /// Pagine rasterizzate allo zoom corrente: pagina -> (generation, handle).
    pub pagine_pdf: HashMap<usize, (u64, image::Handle)>,
    pub pagine_richieste: HashSet<usize>,
    pub zoom_milli: u32,
    pub pdf_scroll: PdfScroll,
    /// Ultima posizione del mouse nel contenuto del viewer (per la ricerca inversa).
    pub pdf_cursor: Option<Point>,
    /// Timestamp e posizione dell'ultimo clic nel viewer (per riconoscere il doppio clic).
    pub ultimo_click_pdf: Option<(Instant, Point)>,
    pub overlay: Option<PdfOverlay>,
    pub overlay_token: u64,
    pub pagina_corrente: usize, // 0-based
    pub total_pages: usize,
    pub errore_pdf: Option<String>,
}

impl Telchar {
    pub fn new() -> (Self, Task<Message>) {
        let (pdf_worker, task_pdf, errore_pdf) = Self::avvia_worker_pdf();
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

                pdf_worker,
                pdf_generation: 0,
                pdf_artifacts: None,
                pdf_pagine: Vec::new(),
                pdf_layout: None,
                pagine_pdf: HashMap::new(),
                pagine_richieste: HashSet::new(),
                zoom_milli: ZOOM_MILLI_100,
                pdf_scroll: PdfScroll::default(),
                pdf_cursor: None,
                ultimo_click_pdf: None,
                overlay: None,
                overlay_token: 0,
                pagina_corrente: 0,
                total_pages: 0,
                errore_pdf,
            },
            task_pdf,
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
            Command::ForwardSearch => self.forward_search(),
            Command::PdfPrevPage => self.pagina_precedente(),
            Command::PdfNextPage => self.pagina_successiva(),
            Command::PdfZoomIn => self.zoom_in(),
            Command::PdfZoomOut => self.zoom_out(),
            Command::SaveAs => Task::none(),
        }
    }
}

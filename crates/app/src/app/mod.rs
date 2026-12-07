mod message;
mod scheduler;
mod update;

pub use message::{BuildEventMsg, EditorMessage, IoMessage, LspEventMsg, Message, PdfEventMsg};

use crate::command::{self, Command};
use crate::ui::layout::LayoutMessage;
use crate::editor::cwl::CwlState;
use iced::keyboard;
use iced::widget::{image, scrollable, text_editor};
use iced::{mouse, window, Point, Subscription, Task};
use scheduler::BuildScheduler;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use telchar_build::{AuxFingerprint, BuildCanceller, CompileOutput};
use telchar_core::cwl::RankedCandidate;
use telchar_core::{BuildArtifacts, Diagnostic, Engine, OutlineSymbol, Preset};
use telchar_lsp::LspClient;
use telchar_pdf::units::{PageLayout, ZOOM_MILLI_100};
use telchar_pdf::{PageSize, PdfOverlay, PdfWorker};
use telchar_syntax::SyntaxTree;
use iced::event::{self, Event};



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

/// Menu contestuale aperto sul viewer PDF.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuPdf {
    /// Dove disegnare il menu (coordinate relative al pannello del viewer).
    pub pannello: Point,
    /// Dove si e' cliccato (coordinate nel contenuto dello scrollable), per la ricerca inversa.
    pub contenuto: Point,
}

/// Popup di completamento aperto sull'editor.
#[derive(Debug, Clone)]
pub struct CompletionState {
    /// Tutti i candidati ricevuti dal server.
    pub candidati: Vec<RankedCandidate>,
    /// Indici in `candidati` che combaciano con quanto digitato, nell'ordine da mostrare.
    pub visibili: Vec<usize>,
    /// Posizione selezionata dentro `visibili`.
    pub selezione: usize,
    /// Riga (0-based) in cui e' stato aperto: cambiando riga il popup si chiude.
    pub riga: usize,
    /// Colonna (byte) da cui parte il testo da sostituire; la fine e' il cursore.
    pub da_colonna: usize,
    /// Angolo in basso a sinistra del cursore, in coordinate del contenuto dello scrollable
    /// (stima: vedi `editor::metriche`).
    pub ancora: Point,
}

pub struct Telchar {
    // --- documento ---
    pub file_corrente: Option<PathBuf>,
    pub contenuto: text_editor::Content,
    pub syntax: SyntaxTree,
    pub cwl: CwlState,
    pub log_content: text_editor::Content,
    #[allow(dead_code)] // sara' letto da SyncTeX
    pub ultimo_output: Option<CompileOutput>,
    /// Vista unificata mostrata nel pannello: prima la build, poi le diagnostiche live.
    pub diagnostics: Vec<Diagnostic>,
    /// Diagnostiche dell'ultima build (autorevoli).
    pub build_diagnostics: Vec<Diagnostic>,
    pub stato: String,
    pub modificato: bool,
    /// Ultima area visibile dell'editor (serve a seguire il cursore).
    pub editor_viewport: Option<scrollable::Viewport>,
    /// Riga (1-based) a cui saltare appena il file richiesto e' stato caricato nell'editor.
    pub riga_pendente: Option<usize>,
    /// Ultima posizione del mouse sul pannello dell'editor (origine del menu contestuale).
    pub editor_cursor: Option<Point>,
    /// Menu contestuale dell'editor aperto in questa posizione.
    pub menu_editor: Option<Point>,
    pub menu_opzioni: bool,

    // --- LSP ---
    pub lsp: Option<LspClient>,
    /// Testo di stato mostrato nella toolbar.
    pub lsp_stato: String,
    /// Documento aperto presso il server.
    pub lsp_doc: Option<PathBuf>,
    pub lsp_version: i32,
    /// Modifiche all'editor non ancora inviate con `didChange`.
    pub lsp_sporco: bool,
    /// Token del debounce: solo la scadenza con il token corrente invia `didChange`.
    pub lsp_edit_token: u64,
    pub lsp_next_req: u64,
    pub lsp_req_simboli: u64,
    pub lsp_req_completamento: u64,
    pub lsp_req_definizione: u64,
    pub lsp_riavvii: u8,
    /// Diagnostiche live per file (percorso assoluto).
    pub lsp_diagnostics: BTreeMap<PathBuf, Vec<Diagnostic>>,
    pub outline: Vec<OutlineSymbol>,
    pub mostra_outline: bool,
    pub completamento: Option<CompletionState>,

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
    /// Ultima posizione del mouse relativa al pannello del viewer (per il menu contestuale).
    pub pdf_cursor_pannello: Option<Point>,
    /// Menu contestuale del viewer aperto.
    pub menu_pdf: Option<MenuPdf>,
    pub overlay: Option<PdfOverlay>,
    pub overlay_token: u64,
    pub pagina_corrente: usize, // 0-based
    pub total_pages: usize,
    pub errore_pdf: Option<String>,
    pub layout: crate::ui::layout::LayoutState,
}

impl Telchar {
    pub fn new() -> (Self, Task<Message>) {
        let (pdf_worker, task_pdf, errore_pdf) = Self::avvia_worker_pdf();
        let mut syntax = SyntaxTree::new().expect("inizializzazione parser tree-sitter-latex fallita");
        let _ = syntax.parse_str(TEMPLATE);
        let cwl = CwlState::load();
        let (lsp, task_lsp) = Self::avvia_lsp();
        (
            Self {
                file_corrente: None,
                contenuto: text_editor::Content::with_text(TEMPLATE),
                syntax,
                cwl,
                log_content: text_editor::Content::with_text(
                    "Pronto. Premi F5 per salvare e compilare.",
                ),
                ultimo_output: None,
                diagnostics: Vec::new(),
                build_diagnostics: Vec::new(),
                stato: "Nuovo file".into(),
                modificato: true,
                editor_viewport: None,
                riga_pendente: None,
                editor_cursor: None,
                menu_editor: None,
                menu_opzioni: false,

                lsp,
                lsp_stato: "LSP: avvio...".into(),
                lsp_doc: None,
                lsp_version: 0,
                lsp_sporco: false,
                lsp_edit_token: 0,
                lsp_next_req: 0,
                lsp_req_simboli: 0,
                lsp_req_completamento: 0,
                lsp_req_definizione: 0,
                lsp_riavvii: 0,
                lsp_diagnostics: BTreeMap::new(),
                outline: Vec::new(),
                mostra_outline: true,
                completamento: None,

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
                pdf_cursor_pannello: None,
                menu_pdf: None,
                overlay: None,
                overlay_token: 0,
                pagina_corrente: 0,
                total_pages: 0,
                errore_pdf,
                layout: crate::ui::layout::LayoutState::default(),
            },
            Task::batch([task_pdf, task_lsp]),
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
        let sub_tastiera = keyboard::on_key_press(|key, modifiers| {
            command::da_tasto(&key, modifiers).map(Message::Command)
        });

        let sub_layout = if self.layout.trascinamento.is_some() {
            event::listen_with(|evento, _stato, _id| match evento {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::Layout(LayoutMessage::Muovi(position)))
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Window(window::Event::Unfocused) => {
                    Some(Message::Layout(LayoutMessage::TerminaTrascinamento))
                }
                _ => None,
            })
        } else {
            Subscription::none()
        };

        Subscription::batch([sub_tastiera, sub_layout])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Command(comando) => self.update_command(comando),
            Message::Editor(m) => self.update_editor(m),
            Message::Io(m) => self.update_io(m),
            Message::Build(m) => self.update_build(m),
            Message::Pdf(m) => self.update_pdf(m),
            Message::Lsp(m) => self.update_lsp(m),
            Message::Layout(msg) => {
            self.layout.update(msg, self.mostra_outline);
            Task::none()
            }
        }
    }

    /// Chiude i menu contestuali di editor e viewer PDF e il popup di completamento.
    pub(crate) fn chiudi_menu(&mut self) {
        self.menu_editor = None;
        self.menu_pdf = None;
        self.menu_opzioni = false;
        self.completamento = None;
    }

    fn apri_file_config_cwl(&mut self, path: PathBuf) -> Task<Message> {
        self.chiudi_menu();
        if let Some(cartella) = path.parent() {
            let _ = std::fs::create_dir_all(cartella);
        }
        let testo = std::fs::read_to_string(&path).unwrap_or_default();
        self.contenuto = text_editor::Content::with_text(&testo);
        crate::editor::sintassi::aggiorna_albero_intero(&mut self.syntax, &self.contenuto);
        self.file_corrente = Some(path.clone());
        self.modificato = false;
        self.stato = format!("Modifica configurazione CWL: {}", path.display());
        self.lsp_apri_documento(path, testo);
        Task::none()
    }

    fn update_command(&mut self, comando: Command) -> Task<Message> {
        match comando {
            Command::Open => self.apri_file(),
            Command::OpenPdf => self.apri_pdf(),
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
            Command::ForwardSearch => {
                // Vale anche per la voce "Vai al PDF" del menu contestuale: la chiude.
                self.chiudi_menu();
                self.forward_search()
            }
            Command::PdfPrevPage => self.pagina_precedente(),
            Command::PdfNextPage => self.pagina_successiva(),
            Command::PdfZoomIn => self.zoom_in(),
            Command::PdfZoomOut => self.zoom_out(),
            Command::CloseContextMenu => {
                self.chiudi_menu();
                Task::none()
            }
            Command::SaveAs => Task::none(),
            Command::ToggleOutline => {
                self.mostra_outline = !self.mostra_outline;
                Task::none()
            }
            Command::ToggleLockScores => {
                let bloccato = !self.cwl.lock_scores;
                self.cwl.imposta_blocco_pesi(bloccato);
                self.chiudi_menu();
                self.stato = if bloccato {
                    "Aggiornamento pesi bloccato".into()
                } else {
                    "Aggiornamento pesi sbloccato".into()
                };
                Task::none()
            }
            Command::NewUserTcwl => {
                self.chiudi_menu();
                let dir_utente = self.cwl.user_cwl_dir.clone();
                Task::perform(crate::dialogs::scegli_nuovo_tcwl(dir_utente), |p| {
                    Message::Io(IoMessage::NuovoTcwlScelto(p))
                })
            }
            Command::ImportUserCwl => {
                self.chiudi_menu();
                let dir_iniziale = Some(self.cwl.user_cwl_dir.clone());
                Task::perform(crate::dialogs::scegli_cartella(dir_iniziale), |p| {
                    Message::Io(IoMessage::CartellaImportScelta(p))
                })
            }
            Command::ExportUserCwl => {
                self.chiudi_menu();
                let dir_iniziale = Some(self.cwl.user_cwl_dir.clone());
                Task::perform(crate::dialogs::scegli_cartella(dir_iniziale), |cartella| {
                    Message::Io(IoMessage::CartellaExportScelta {
                        cartella,
                        come_cwl: false,
                    })
                })
            }
            Command::ExportUserCwlAsCwl => {
                self.chiudi_menu();
                let dir_iniziale = Some(self.cwl.user_cwl_dir.clone());
                Task::perform(crate::dialogs::scegli_cartella(dir_iniziale), |cartella| {
                    Message::Io(IoMessage::CartellaExportScelta {
                        cartella,
                        come_cwl: true,
                    })
                })
            }


            Command::GoToDefinition => self.vai_a_definizione(),
            Command::TriggerCompletion => {
                self.richiedi_completamento(true);
                Task::none()
            }
            Command::CompletionNext => {
                self.completamento_sposta(1);
                Task::none()
            }
            Command::CompletionPrev => {
                self.completamento_sposta(-1);
                Task::none()
            }
            Command::CompletionAccept => self.completamento_accetta(),
            Command::CompletionSelect(posizione) => self.completamento_seleziona(posizione),
            Command::EditSupersede => self.apri_file_config_cwl(self.cwl.supersede_path.clone()),
            Command::EditScores => self.apri_file_config_cwl(self.cwl.scores_path.clone()),
            Command::ToggleOptionsMenu => {
                let aperto = self.menu_opzioni;
                self.chiudi_menu();
                self.menu_opzioni = !aperto;
                Task::none()
            }
        }
    }
}

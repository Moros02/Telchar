mod message;
mod scheduler;
mod update;

pub use message::{
    BuildEventMsg, EditorMessage, IoMessage, LspEventMsg, Message, PdfEventMsg, SalvatiProgetto,
};

use crate::command::{self, Command};
use crate::editor::cwl::CwlState;
use crate::editor::ricerca::RicercaState;
use crate::fs_logic::RegistroFs;
use crate::settings_io;
use crate::ui::layout::LayoutMessage;
use crate::watcher;
use iced::event::{self, Event};
use iced::keyboard;
use iced::widget::{image, scrollable, text_editor};
use iced::{mouse, window, Point, Subscription, Task};
use scheduler::BuildScheduler;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use telchar_build::{AuxFingerprint, BuildCanceller, CompileOutput};
use telchar_core::cwl::RankedCandidate;
use telchar_core::{BuildArtifacts, Diagnostic, Engine, OutlineSymbol, Project, Settings};
use telchar_lsp::LspClient;
use telchar_pdf::units::{PageLayout, ZOOM_MILLI_100};
use telchar_pdf::{PageSize, PdfOverlay, PdfWorker};
use telchar_syntax::SyntaxTree;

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

/// Server LSP gestiti dall'app (uno per `LspClient`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ServerId {
    Texlab,
    Ltex,
}

impl ServerId {
    pub fn nome(self) -> &'static str {
        match self {
            ServerId::Texlab => "texlab",
            ServerId::Ltex => "ltex-ls",
        }
    }
}

/// Un server avviato e il suo client.
pub struct LspSlot {
    pub id: ServerId,
    pub client: LspClient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PannelloLaterale {
    Outline,
    File,
}

/// Un buffer aperto. Il buffer **attivo** vive nei campi di `Telchar` (`contenuto`, `syntax`,
/// `modificato`, `file_corrente`): la sua `Scheda` e' un segnaposto finche' non si cambia scheda
/// (vedi `update::schede`). Cosi' tutto il codice esistente continua a lavorare sul buffer attivo.
pub struct Scheda {
    pub path: Option<PathBuf>,
    pub contenuto: text_editor::Content,
    pub syntax: SyntaxTree,
    pub modificato: bool,
    /// Scorrimento verticale al momento in cui la scheda e' stata lasciata.
    pub scroll_y: f32,
}

impl Scheda {
    /// Scheda con il testo dato (parsato).
    pub fn nuova(path: Option<PathBuf>, testo: &str) -> Self {
        let mut syntax =
            SyntaxTree::new().expect("inizializzazione parser tree-sitter-latex fallita");
        let _ = syntax.parse_str(testo);
        Self {
            path,
            contenuto: text_editor::Content::with_text(testo),
            syntax,
            modificato: false,
            scroll_y: 0.0,
        }
    }

    /// Segnaposto vuoto per la scheda attiva.
    pub fn segnaposto() -> Self {
        Self::nuova(None, "")
    }
}

/// File modificato su disco mentre il buffer ha modifiche non salvate.
#[derive(Debug, Clone)]
pub struct Conflitto {
    pub path: PathBuf,
    /// Contenuto attuale su disco.
    pub testo_disco: String,
}

pub struct Telchar {
    // --- documento attivo ---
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

    // --- schede e progetto (multi-file) ---
    pub schede: Vec<Scheda>,
    pub scheda_attiva: usize,
    /// Chiusura di una scheda modificata gia' richiesta una volta (la seconda scarta le modifiche).
    pub chiusura_pendente: Option<usize>,
    pub progetto: Option<Project>,
    /// `.tex`/`.bib` della cartella di progetto (pannello File).
    pub elenco_progetto: Vec<PathBuf>,
    pub pannello: PannelloLaterale,
    /// Testo di un nuovo documento (`Settings.template` o ripiego).
    pub template: String,

    // --- impostazioni ---
    pub impostazioni: Settings,
    /// Testo grezzo della configurazione globale (per rifare i livelli quando cambia `telchar.toml`).
    pub config_globale: Option<String>,

    // --- ricerca e sostituzione ---
    pub ricerca: RicercaState,

    // --- file system esterno ---
    pub registro_fs: RegistroFs,
    pub fs_debounce: HashMap<PathBuf, u64>,
    pub fs_token: u64,
    pub conflitti: Vec<Conflitto>,

    // --- LSP (texlab + ltex-ls) ---
    pub lsp: Vec<LspSlot>,
    /// Testo di stato mostrato nella toolbar.
    pub lsp_stato: String,
    pub lsp_stati: BTreeMap<ServerId, String>,
    /// Documenti aperti presso i server (percorsi come inviati).
    pub lsp_aperti: HashSet<PathBuf>,
    /// Documento attivo presso i server.
    pub lsp_doc: Option<PathBuf>,
    /// Contatore globale e monotono: ogni `didOpen`/`didChange` ne usa uno nuovo.
    pub lsp_version: i32,
    /// Modifiche all'editor non ancora inviate con `didChange`.
    pub lsp_sporco: bool,
    /// Token del debounce: solo la scadenza con il token corrente invia `didChange`.
    pub lsp_edit_token: u64,
    pub lsp_next_req: u64,
    pub lsp_req_simboli: u64,
    pub lsp_req_completamento: u64,
    pub lsp_req_definizione: u64,
    pub lsp_riavvii: BTreeMap<ServerId, u8>,
    /// Diagnostiche live per (server, file).
    pub lsp_diagnostics: BTreeMap<(ServerId, PathBuf), Vec<Diagnostic>>,
    pub outline: Vec<OutlineSymbol>,
    pub mostra_outline: bool,
    pub completamento: Option<CompletionState>,

    // --- build ---
    pub scheduler: BuildScheduler,
    pub canceller: Option<BuildCanceller>,
    /// Nome del profilo attivo (`Settings.build.profiles`).
    pub profilo: String,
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
    /// Hash dei byte del PDF caricato (per ignorare gli eventi del file system sui nostri file).
    pub pdf_hash: Option<u64>,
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
        // Livelli 4 -> 3 della precedenza; il livello 2 (`telchar.toml`) arriva con il progetto.
        let config_globale = settings_io::leggi_config_globale();
        let (impostazioni, avvisi) = settings_io::costruisci(config_globale.as_deref(), None, None);
        let template = settings_io::carica_template(&impostazioni);
        let profilo = impostazioni.default_profile();
        let motore = profilo.engine;
        let profilo = profilo.name;

        let (pdf_worker, task_pdf, errore_pdf) = Self::avvia_worker_pdf();
        let mut syntax = SyntaxTree::new().expect("inizializzazione parser tree-sitter-latex fallita");
        let _ = syntax.parse_str(&template);
        let cwl = CwlState::load();
        let (lsp, task_lsp) = Self::avvia_lsp(&impostazioni.paths);
        let lsp_stati: BTreeMap<ServerId, String> = lsp
            .iter()
            .map(|s| (s.id, format!("{} (avvio)", s.id.nome())))
            .collect();
        let stato = match avvisi.first() {
            Some(a) => format!("Configurazione: {a}"),
            None => "Nuovo file".into(),
        };
        let contenuto = text_editor::Content::with_text(&template);

        let mut app = Self {
            file_corrente: None,
            contenuto,
            syntax,
            cwl,
            log_content: text_editor::Content::with_text(
                "Pronto. Premi F5 per salvare e compilare.",
            ),
            ultimo_output: None,
            diagnostics: Vec::new(),
            build_diagnostics: Vec::new(),
            stato,
            modificato: true,
            editor_viewport: None,
            riga_pendente: None,
            editor_cursor: None,
            menu_editor: None,

            schede: vec![Scheda::segnaposto()],
            scheda_attiva: 0,
            chiusura_pendente: None,
            progetto: None,
            elenco_progetto: Vec::new(),
            pannello: PannelloLaterale::Outline,
            template,

            impostazioni,
            config_globale,

            ricerca: RicercaState::default(),

            registro_fs: RegistroFs::default(),
            fs_debounce: HashMap::new(),
            fs_token: 0,
            conflitti: Vec::new(),

            lsp,
            lsp_stato: String::new(),
            lsp_stati,
            lsp_aperti: HashSet::new(),
            lsp_doc: None,
            lsp_version: 0,
            lsp_sporco: false,
            lsp_edit_token: 0,
            lsp_next_req: 0,
            lsp_req_simboli: 0,
            lsp_req_completamento: 0,
            lsp_req_definizione: 0,
            lsp_riavvii: BTreeMap::new(),
            lsp_diagnostics: BTreeMap::new(),
            outline: Vec::new(),
            mostra_outline: true,
            completamento: None,

            scheduler: BuildScheduler::default(),
            canceller: None,
            profilo,
            motore,
            radice_build: None,
            impronta_bib: None,

            pdf_worker,
            pdf_generation: 0,
            pdf_artifacts: None,
            pdf_hash: None,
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
        };
        app.aggiorna_stato_lsp();
        (app, Task::batch([task_pdf, task_lsp]))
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

        // Il campo di testo della barra di ricerca cattura `Esc`: qui lo si intercetta comunque
        // (qualunque sia lo stato dell'evento) finche' la barra e' aperta.
        let sub_esc_ricerca = if self.ricerca.visibile {
            event::listen_with(|evento, _stato, _id| match evento {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::Command(Command::CloseFind)),
                _ => None,
            })
        } else {
            Subscription::none()
        };

        // Osservatore del file system sulla cartella del progetto.
        let sub_fs = match &self.progetto {
            Some(p) => watcher::subscription(p.dir().to_path_buf())
                .map(|e| Message::Io(IoMessage::Fs(e))),
            None => Subscription::none(),
        };

        Subscription::batch([sub_tastiera, sub_layout, sub_esc_ricerca, sub_fs])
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
        self.completamento = None;
    }

    /// Cambia profilo (per nome) e riporta il motore a quello del profilo.
    fn seleziona_profilo(&mut self, nome: &str) {
        if let Some(p) = self.impostazioni.profile(nome) {
            self.profilo = p.name.clone();
            self.motore = p.engine;
        }
    }

    fn update_command(&mut self, comando: Command) -> Task<Message> {
        match comando {
            Command::Open => self.apri_file(),
            Command::OpenPdf => self.apri_pdf(),
            Command::Save => self.salva_file(),
            Command::Build => self.avvia_build(),
            Command::BuildWith(nome) => {
                self.seleziona_profilo(&nome);
                self.avvia_build()
            }
            Command::CancelBuild => self.annulla_build(),
            Command::SelectProfile(nome) => {
                self.seleziona_profilo(&nome);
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

            // --- schede e progetto ---
            Command::SwitchTab(i) => self.attiva_scheda(i),
            Command::CloseTab(i) => self.chiudi_scheda(i),
            Command::CloseActiveTab => self.chiudi_scheda(self.scheda_attiva),
            Command::NextTab => {
                let n = self.schede.len().max(1);
                self.attiva_scheda((self.scheda_attiva + 1) % n)
            }
            Command::PrevTab => {
                let n = self.schede.len().max(1);
                self.attiva_scheda((self.scheda_attiva + n - 1) % n)
            }
            Command::OpenProjectFile(path) => self.apri_file_progetto(path),
            Command::GoToSource(posizione) => self.vai_a_sorgente(posizione),
            Command::ShowOutlinePanel => {
                self.pannello = PannelloLaterale::Outline;
                Task::none()
            }
            Command::ShowFilesPanel => {
                self.pannello = PannelloLaterale::File;
                Task::none()
            }

            // --- ricerca e sostituzione ---
            Command::OpenFind => self.apri_ricerca(false),
            Command::OpenReplace => self.apri_ricerca(true),
            Command::CloseFind => self.chiudi_ricerca(),
            Command::FindNext => self.cerca(true),
            Command::FindPrev => self.cerca(false),
            Command::ReplaceOne => self.sostituisci_corrente(),
            Command::ReplaceAll => self.sostituisci_tutto(),

            // --- modifica esterna ---
            Command::ReloadExternal => self.conflitto_ricarica(),
            Command::IgnoreExternal => self.conflitto_ignora(),
        }
    }
}

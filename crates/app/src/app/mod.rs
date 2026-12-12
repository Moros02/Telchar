mod message;
mod scheduler;
mod update;

pub use message::{
    BuildEventMsg, EditorMessage, IoMessage, LspEventMsg, Message, PdfEventMsg, SalvatiProgetto,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerId {
    Texlab,
    #[allow(dead_code)]
    Ltex,
}

use crate::command::{self, Command};
use crate::editor::cwl::CwlState;
use crate::fs_logic::RegistroFs;
use crate::settings_io;
use crate::ui::layout::LayoutMessage;
use iced::event::{self, Event};
use iced::keyboard;
use iced::widget::{image, scrollable, text_editor};
use iced::{mouse, window, Point, Subscription, Task};
use scheduler::BuildScheduler;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use telchar_build::{AuxFingerprint, BuildCanceller, CompileOutput};
use telchar_core::cwl::RankedCandidate;
use telchar_core::{
    BuildArtifacts, CompletionCandidate, Diagnostic, EditorTheme, Engine, OutlineSymbol, Project,
    Settings,
    SourceLocation,
};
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

/// Scheda parcheggiata in background (`schede[scheda_attiva]` e' sempre un segnaposto).
pub struct Scheda {
    pub path: Option<PathBuf>,
    pub contenuto: text_editor::Content,
    pub syntax: SyntaxTree,
    pub modificato: bool,
    pub scroll_y: f32,
}

impl Scheda {
    pub fn segnaposto() -> Self {
        Self {
            path: None,
            contenuto: text_editor::Content::new(),
            syntax: SyntaxTree::new().expect("inizializzazione parser tree-sitter-latex fallita"),
            modificato: false,
            scroll_y: 0.0,
        }
    }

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
}

/// Conflitto tra buffer in memoria e file modificato esternamente su disco.
#[derive(Debug, Clone)]
pub struct Conflitto {
    pub path: PathBuf,
    pub testo_disco: String,
}

/// Pannello mostrato nella barra laterale sinistra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PannelloLaterale {
    #[default]
    Outline,
    File,
}

/// Stato della barra Find & Replace dell'editor.
#[derive(Debug, Clone, Default)]
pub struct RicercaState {
    pub visibile: bool,
    pub sostituisci: bool,
    pub query: String,
    pub rimpiazzo: String,
    pub totale: usize,
    pub messaggio: Option<String>,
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
    /// Ultimi candidati ricevuti dall'LSP: a ogni tasto si rifa' il ranking con questi, cosi'
    /// Backspace e nuovi caratteri non perdono voci ne' fondono dati superati.
    pub lsp_candidati: Vec<CompletionCandidate>,
    /// Il token digitato e' un comando (inizia con `\`): se il `\` viene cancellato il popup si chiude.
    pub e_comando: bool,
    /// Lunghezza (in caratteri) del prefisso con cui sono stati richiesti `lsp_candidati`.
    pub prefisso_lsp_len: usize,
}

/// Richiesta di completamento inviata all'LSP e non ancora risposta. La risposta si applica
/// solo se e' l'ultima richiesta e il cursore e' ancora nello stesso token: altrimenti una
/// risposta tardiva riaprirebbe il popup dopo Esc o in un altro punto del testo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RichiestaCompletamento {
    pub req_id: u64,
    /// Riga (0-based) del cursore alla richiesta.
    pub riga: usize,
    /// Colonna (byte) dell'inizio del token alla richiesta.
    pub da_colonna: usize,
    /// Richiesta con Ctrl+Spazio (vale anche nei commenti).
    pub esplicito: bool,
}

pub struct Telchar {
    // --- documento e schede ---
    pub schede: Vec<Scheda>,
    pub scheda_attiva: usize,
    pub chiusura_pendente: Option<usize>,
    pub template: String,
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
    pub menu_temi_aperto: bool,
    pub ricerca: RicercaState,

    // --- progetto e file system ---
    pub progetto: Option<Project>,
    pub elenco_progetto: Vec<PathBuf>,
    pub registro_fs: RegistroFs,
    pub fs_token: u64,
    pub fs_debounce: HashMap<PathBuf, u64>,
    pub conflitti: Vec<Conflitto>,
    pub config_globale: Option<String>,
    pub impostazioni: Settings,

    // --- LSP ---
    pub lsp: Option<LspClient>,
    /// Testo di stato mostrato nella toolbar.
    pub lsp_stato: String,
    /// Documento aperto presso il server.
    pub lsp_doc: Option<PathBuf>,
    /// Insieme dei percorsi attualmente aperti presso il server LSP.
    pub lsp_aperti: HashSet<PathBuf>,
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
    pub pannello: PannelloLaterale,
    pub completamento: Option<CompletionState>,
    /// Risposta di completamento attesa dall'LSP (vedi `RichiestaCompletamento`).
    pub completamento_richiesta: Option<RichiestaCompletamento>,

    // --- build ---
    pub scheduler: BuildScheduler,
    pub canceller: Option<BuildCanceller>,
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
    pub pdf_pagine: Vec<PageSize>,
    pub pdf_layout: Option<PageLayout>,
    pub pdf_hash: Option<u64>,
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
        let config_globale = settings_io::leggi_config_globale();
        let (impostazioni, _) = settings_io::costruisci(config_globale.as_deref(), None, None);
        let template = settings_io::carica_template(&impostazioni);
        let mut syntax =
            SyntaxTree::new().expect("inizializzazione parser tree-sitter-latex fallita");
        let _ = syntax.parse_str(&template);
        let cwl = CwlState::load();
        let profilo_def = impostazioni.default_profile();
        let profilo = profilo_def.name;
        let motore = profilo_def.engine;
        let (lsp, task_lsp) = Self::avvia_lsp();
        (
            Self {
                schede: vec![Scheda::segnaposto()],
                scheda_attiva: 0,
                chiusura_pendente: None,
                contenuto: text_editor::Content::with_text(&template),
                template,
                file_corrente: None,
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
                menu_temi_aperto: false,
                ricerca: RicercaState::default(),

                progetto: None,
                elenco_progetto: Vec::new(),
                registro_fs: RegistroFs::default(),
                fs_token: 0,
                fs_debounce: HashMap::new(),
                conflitti: Vec::new(),
                config_globale,
                impostazioni,

                lsp,
                lsp_stato: "LSP: avvio...".into(),
                lsp_doc: None,
                lsp_aperti: HashSet::new(),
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
                pannello: PannelloLaterale::Outline,
                completamento: None,
                completamento_richiesta: None,

                scheduler: BuildScheduler::default(),
                canceller: None,
                profilo,
                motore,
                radice_build: None,
                impronta_bib: None,

                pdf_worker,
                pdf_generation: 0,
                pdf_artifacts: None,
                pdf_pagine: Vec::new(),
                pdf_layout: None,
                pdf_hash: None,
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
        let sub_watcher = match &self.progetto {
            Some(progetto) => crate::watcher::subscription(progetto.dir().to_path_buf())
                .map(|e| Message::Io(IoMessage::Fs(e))),
            None => Subscription::none(),
        };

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

        Subscription::batch([sub_tastiera, sub_layout, sub_watcher])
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
            Message::HoverMenuTemi(aperto) => {
                self.menu_temi_aperto = aperto;
                Task::none()
            }
        }
    }

    /// Chiude i menu contestuali di editor e viewer PDF e il popup di completamento.
    pub(crate) fn chiudi_menu(&mut self) {
        self.menu_editor = None;
        self.menu_pdf = None;
        self.menu_opzioni = false;
        self.menu_temi_aperto = false;
        self.chiudi_completamento();
    }

    pub(crate) fn tema_editor(&self) -> EditorTheme {
        self.impostazioni.active_theme()
    }

    /// Percorso da mostrare nel pannello log relativo alla radice di progetto (se possibile).
    pub(crate) fn percorso_relativo(&self, file: impl AsRef<Path>) -> String {
        let p = file.as_ref();
        if let Some(base) = self.cartella_base() {
            if let Ok(rel) = p.strip_prefix(&base) {
                return rel.display().to_string();
            }
        }
        p.display().to_string()
    }

    /// Comando da eseguire cliccando su una diagnostica nel pannello log.
    pub(crate) fn comando_per_diagnostica(&self, d: &Diagnostic) -> Command {
        if let Some(file) = &d.file {
            let p = Path::new(file);
            let risolto = if p.is_absolute() {
                Some(p.to_path_buf())
            } else {
                self.cartella_base().map(|base| base.join(p))
            };
            if let Some(path) = risolto {
                return Command::GoToSource(SourceLocation {
                    file: path,
                    line: d.line,
                    column: d.column,
                });
            }
        }
        Command::GoToLine(d.line)
    }

    fn apri_file_config_cwl(&mut self, path: PathBuf) -> Task<Message> {
        self.chiudi_menu();
        if let Some(cartella) = path.parent() {
            let _ = std::fs::create_dir_all(cartella);
        }
        let testo = std::fs::read_to_string(&path).unwrap_or_default();
        self.apri_in_scheda(path, testo)
    }

    fn update_command(&mut self, comando: Command) -> Task<Message> {
        match comando {
            Command::Open => self.apri_file(),
            Command::OpenPdf => self.apri_pdf(),
            Command::Save => self.salva_file(),
            Command::Build => self.avvia_build(),
            Command::BuildWith(nome) => {
                self.profilo = nome;
                self.avvia_build()
            }
            Command::CancelBuild => self.annulla_build(),
            Command::SelectProfile(nome) => {
                self.profilo = nome;
                Task::none()
            }
            Command::SelectEngine(motore) => {
                self.motore = motore;
                Task::none()
            }
            Command::GoToLine(riga) => self.vai_a_riga(riga),
            Command::ForwardSearch => {
                self.chiudi_menu();
                self.forward_search()
            }
            Command::PdfPrevPage => self.pagina_precedente(),
            Command::PdfNextPage => self.pagina_successiva(),
            Command::PdfZoomIn => self.zoom_in(),
            Command::PdfZoomOut => self.zoom_out(),
            Command::CloseContextMenu => {
                let aveva_menu = self.menu_editor.is_some()
                    || self.menu_pdf.is_some()
                    || self.menu_opzioni
                    || self.completamento.is_some();
                self.chiudi_menu();
                if !aveva_menu && self.ricerca.visibile {
                    return self.chiudi_ricerca();
                }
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
            Command::ToggleMenuOpzioni => {
                let aperto = self.menu_opzioni;
                self.chiudi_menu();
                self.menu_opzioni = !aperto;
                Task::none()
            }
            Command::SelectTheme(id) => {
                self.impostazioni.editor_theme = id.clone();
                self.chiudi_menu();
                let nome_tema = self.tema_editor().name;
                match settings_io::salva_tema_globale(self.config_globale.as_deref(), &id) {
                    Ok(nuovo_toml) => {
                        self.config_globale = Some(nuovo_toml);
                        self.stato = format!("Tema editor: {nome_tema}");
                    }
                    Err(err) => {
                        self.stato =
                            format!("Tema editor: {nome_tema} (salvataggio fallito: {err})");
                    }
                }
                Task::none()
            }
            Command::SwitchTab(i) => self.attiva_scheda(i),
            Command::CloseTab(i) => self.chiudi_scheda(i),
            Command::CloseActiveTab => self.chiudi_scheda(self.scheda_attiva),
            Command::NextTab => {
                let n = self.schede.len();
                if n > 1 {
                    self.attiva_scheda((self.scheda_attiva + 1) % n)
                } else {
                    Task::none()
                }
            }
            Command::PrevTab => {
                let n = self.schede.len();
                if n > 1 {
                    self.attiva_scheda((self.scheda_attiva + n - 1) % n)
                } else {
                    Task::none()
                }
            }
            Command::OpenProjectFile(path) => self.apri_file_progetto(path),
            Command::GoToSource(loc) => self.vai_a_sorgente(loc),
            Command::ShowOutlinePanel => {
                self.pannello = PannelloLaterale::Outline;
                self.mostra_outline = true;
                Task::none()
            }
            Command::ShowFilesPanel => {
                self.pannello = PannelloLaterale::File;
                self.mostra_outline = true;
                Task::none()
            }
            Command::OpenFind => self.apri_ricerca(false),
            Command::OpenReplace => self.apri_ricerca(true),
            Command::CloseFind => self.chiudi_ricerca(),
            Command::FindNext => self.cerca(true),
            Command::FindPrev => self.cerca(false),
            Command::ReplaceOne => self.sostituisci_corrente(),
            Command::ReplaceAll => self.sostituisci_tutto(),
            Command::ReloadExternal => self.conflitto_ricarica(),
            Command::IgnoreExternal => self.conflitto_ignora(),
        }
    }
}

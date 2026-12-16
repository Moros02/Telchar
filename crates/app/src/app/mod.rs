mod message;
mod scheduler;
mod update;

pub use message::{
    BuildEventMsg, EditorMessage, IoMessage, KeybindingsMessage, LspEventMsg, Message,
    PdfEventMsg, SalvatiProgetto, TerminaleEvent, TerminaleMessage,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerId {
    Texlab,
    #[allow(dead_code)]
    Ltex,
}

use crate::command::{
    self, AdditionalPathField, BuildFlagField, Command, MetaCommandField, ThemeElement,
};
use crate::editor::cwl::CwlState;
use crate::fs_logic::RegistroFs;
use crate::settings_io;
use crate::ui::finestra::{FinestraId, FinestraMessage, StatoFinestra};
use crate::ui::layout::LayoutMessage;
use iced::event::{self, Event};
use iced::keyboard::{self, key::Named, Key};
use iced::widget::{image, scrollable, text_editor};
use iced::{mouse, window, Point, Size, Subscription, Task};
use scheduler::BuildScheduler;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use telchar_build::{AuxFingerprint, BuildCanceller, CompileOutput};
use telchar_core::cwl::RankedCandidate;
use telchar_core::theme_import::{import_all_and_normalize, slugify_theme_id, ThemeImportKind};
use telchar_core::{
    risolvi_catena, risolvi_comando_utente, BuildArtifacts, BuildOptions, CommandContext,
    CompletionCandidate, Diagnostic, EditorTheme, Engine, KeyStrokeSpec, KeybindingCategory,
    KeybindingMap, OutlineSymbol, Project, ResolvedStep, RgbColor, RgbaColor, Settings,
    SourceLocation, TokenStyleFlags, UserCommand,
};
use telchar_lsp::LspClient;
use telchar_pdf::units::{PageLayout, ZOOM_MILLI_100};
use telchar_pdf::{PageSize, PdfOverlay, PdfWorker};
use telchar_syntax::SyntaxTree;

/// Altezza assunta per il viewer PDF finche' non arriva il primo evento di scorrimento.
const ALTEZZA_VISTA_INIZIALE: f32 = 1600.0;

/// Limite massimo di caratteri mantenuti nel buffer live dell'output di build.
pub(crate) const MAX_CARATTERI_LOG_BUILD: usize = 300_000;

/// Rimuove sequenze di escape ANSI (CSI, OSC, escape brevi) e normalizza i ritorni a capo
/// affinche' l'output di processi e shell sia leggibile e sicuro dentro `text_editor::Content`.
pub(crate) fn pulisci_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    while let Some(&next) = chars.peek() {
                        chars.next();
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\x07' {
                            break;
                        }
                        if next == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some('(') | Some(')') | Some('*') | Some('+') => {
                    chars.next();
                    chars.next();
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            },
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                    out.push('\n');
                }
            }
            '\n' | '\t' => out.push(c),
            c if (c as u32) < 0x20 || c == '\x7f' => {}
            _ => out.push(c),
        }
    }

    out
}

pub(crate) fn tronca_log_se_necessario(buffer: &mut String) {
    if buffer.len() <= MAX_CARATTERI_LOG_BUILD {
        return;
    }
    let eccesso = buffer.len() - MAX_CARATTERI_LOG_BUILD;
    let mut inizio = eccesso;
    while inizio < buffer.len() && !buffer.is_char_boundary(inizio) {
        inizio += 1;
    }
    if let Some(pos_newline) = buffer[inizio..].find('\n') {
        inizio += pos_newline + 1;
    }
    buffer.drain(..inizio);
}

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

/// Stato della modale di conferma quando si importa un tema con `id` gia' presente nella
/// cartella permanente `themes/`.
#[derive(Debug, Clone)]
pub struct AvvisoSovrascritturaTema {
    pub tema: EditorTheme,
    pub toml_normalizzato: String,
    pub convertito: bool,
    pub non_mostrare_piu: bool,
    pub finestra: StatoFinestra,
}

/// Stato della schermata modale "Opzioni -> Compilazione" (stile TeXstudio).
#[derive(Debug, Clone)]
pub struct FinestraCompilazioneState {
    pub bozza: BuildOptions,
    pub modificata: bool,
    pub finestra: StatoFinestra,
}

/// Stato della schermata modale "Opzioni -> Scorciatoie da tastiera...".
#[derive(Debug, Clone)]
pub struct FinestraKeybindingsState {
    pub bozza: BTreeMap<String, Option<KeyStrokeSpec>>,
    pub mappa_anteprima: KeybindingMap,
    pub query_ricerca: String,
    pub categoria_filtro: Option<KeybindingCategory>,
    pub azione_in_cattura: Option<&'static str>,
    pub conflitto_avviso: Option<String>,
    pub modificata: bool,
}

impl FinestraKeybindingsState {
    pub fn nuova(overrides: BTreeMap<String, Option<KeyStrokeSpec>>) -> Self {
        let mappa_anteprima = KeybindingMap::from_overrides(&overrides);
        Self {
            bozza: overrides,
            mappa_anteprima,
            query_ricerca: String::new(),
            categoria_filtro: None,
            azione_in_cattura: None,
            conflitto_avviso: None,
            modificata: false,
        }
    }
}

/// Stato della schermata modale "Opzioni -> Personalizza temi".
#[derive(Debug, Clone)]
pub struct FinestraTemiState {
    /// Bozza modificata in tempo reale (applicata all'editor come anteprima live).
    pub bozza: EditorTheme,
    /// Tema originale da cui e' partita la modifica (usato per il ripristino).
    pub base: EditorTheme,
    /// Riga attualmente selezionata nella tabella elementi/sintassi.
    pub selezionato: ThemeElement,
    /// Testo corrente nel campo esadecimale `#RRGGBB` / `#RRGGBBAA`.
    pub hex_input: String,
    /// `true` se `hex_input` rappresenta un colore valido.
    pub hex_valido: bool,
    /// `true` se ci sono modifiche non ancora salvate su disco.
    pub modificata: bool,
    /// Stato geometrico di posizione, dimensione e interazione della finestra.
    pub finestra: StatoFinestra,
}

impl FinestraTemiState {
    pub fn da_tema(tema: EditorTheme, temi_esistenti: &[EditorTheme]) -> Self {
        let base = tema.clone();
        let mut bozza = tema;

        // Se si parte da un tema predefinito compilato, prepara subito un ID e nome
        // personalizzati affinche' i temi builtin restino sempre intatti.
        if EditorTheme::is_builtin_id(&bozza.id) {
            let nome_base = format!("{} (Personalizzato)", bozza.name);
            let (id_unico, nome_unico) = genera_identita_univoca(&nome_base, temi_esistenti);
            bozza.id = id_unico;
            bozza.name = nome_unico;
        }

        let selezionato = ThemeElement::Comment;
        let hex_input = colore_rgba_elemento(&bozza, selezionato).to_hex_string();
        let hex_input = if selezionato.ha_alpha() {
            hex_input
        } else {
            colore_rgb_elemento(&bozza, selezionato).to_hex_string()
        };

        Self {
            bozza,
            base,
            selezionato,
            hex_input,
            hex_valido: true,
            modificata: false,
            finestra: StatoFinestra::nuova(980.0, 680.0, 680.0, 480.0),
        }
    }

    pub fn sincronizza_hex_da_bozza(&mut self) {
        self.hex_input = if self.selezionato.ha_alpha() {
            colore_rgba_elemento(&self.bozza, self.selezionato).to_hex_string()
        } else {
            colore_rgb_elemento(&self.bozza, self.selezionato).to_hex_string()
        };
        self.hex_valido = true;
    }
}

fn genera_identita_univoca(nome_desiderato: &str, esistenti: &[EditorTheme]) -> (String, String) {
    let mut slug_base = slugify_theme_id(nome_desiderato);
    if EditorTheme::is_builtin_id(&slug_base) {
        slug_base.push_str("-custom");
    }
    if !esistenti.iter().any(|t| t.id == slug_base) {
        return (slug_base, nome_desiderato.to_string());
    }
    let mut n = 2usize;
    loop {
        let candidato_id = format!("{slug_base}-{n}");
        if !esistenti.iter().any(|t| t.id == candidato_id) && !EditorTheme::is_builtin_id(&candidato_id) {
            return (candidato_id, format!("{nome_desiderato} {n}"));
        }
        n += 1;
    }
}

pub(crate) fn colore_rgb_elemento(tema: &EditorTheme, el: ThemeElement) -> RgbColor {
    match el {
        ThemeElement::SurfaceBackground => tema.surface.background,
        ThemeElement::SurfaceForeground => tema.surface.foreground,
        ThemeElement::SurfaceSelection => RgbColor::new(
            tema.surface.selection.r,
            tema.surface.selection.g,
            tema.surface.selection.b,
        ),
        ThemeElement::SurfaceGutterForeground => tema.surface.gutter_foreground,
        ThemeElement::SurfaceBorder => tema.surface.border,
        ThemeElement::Comment => tema.syntax.comment,
        ThemeElement::MathDelimiter => tema.syntax.math_delimiter,
        ThemeElement::MathText => tema.syntax.math_text,
        ThemeElement::MathCommand => tema.syntax.math_command,
        ThemeElement::EnvCommand => tema.syntax.env_command,
        ThemeElement::EnvName => tema.syntax.env_name,
        ThemeElement::StructureCommand => tema.syntax.structure_command,
        ThemeElement::Command => tema.syntax.command,
        ThemeElement::LineBreak => tema.syntax.line_break,
        ThemeElement::SpecialChar => tema.syntax.special_char,
        ThemeElement::Braces => tema.syntax.braces,
    }
}

pub(crate) fn colore_rgba_elemento(tema: &EditorTheme, el: ThemeElement) -> RgbaColor {
    if el == ThemeElement::SurfaceSelection {
        tema.surface.selection
    } else {
        let rgb = colore_rgb_elemento(tema, el);
        RgbaColor::new(rgb.r, rgb.g, rgb.b, 0xFF)
    }
}

pub(crate) fn imposta_colore_elemento(tema: &mut EditorTheme, el: ThemeElement, rgba: RgbaColor) {
    let rgb = RgbColor::new(rgba.r, rgba.g, rgba.b);
    match el {
        ThemeElement::SurfaceBackground => tema.surface.background = rgb,
        ThemeElement::SurfaceForeground => tema.surface.foreground = rgb,
        ThemeElement::SurfaceSelection => tema.surface.selection = rgba,
        ThemeElement::SurfaceGutterForeground => tema.surface.gutter_foreground = rgb,
        ThemeElement::SurfaceBorder => tema.surface.border = rgb,
        ThemeElement::Comment => tema.syntax.comment = rgb,
        ThemeElement::MathDelimiter => tema.syntax.math_delimiter = rgb,
        ThemeElement::MathText => tema.syntax.math_text = rgb,
        ThemeElement::MathCommand => tema.syntax.math_command = rgb,
        ThemeElement::EnvCommand => tema.syntax.env_command = rgb,
        ThemeElement::EnvName => tema.syntax.env_name = rgb,
        ThemeElement::StructureCommand => tema.syntax.structure_command = rgb,
        ThemeElement::Command => tema.syntax.command = rgb,
        ThemeElement::LineBreak => tema.syntax.line_break = rgb,
        ThemeElement::SpecialChar => tema.syntax.special_char = rgb,
        ThemeElement::Braces => tema.syntax.braces = rgb,
    }
}

pub(crate) fn stile_elemento(tema: &EditorTheme, el: ThemeElement) -> TokenStyleFlags {
    match el {
        ThemeElement::SurfaceForeground => tema.syntax_styles.text,
        ThemeElement::Comment => tema.syntax_styles.comment,
        ThemeElement::MathDelimiter => tema.syntax_styles.math_delimiter,
        ThemeElement::MathText => tema.syntax_styles.math_text,
        ThemeElement::MathCommand => tema.syntax_styles.math_command,
        ThemeElement::EnvCommand => tema.syntax_styles.env_command,
        ThemeElement::EnvName => tema.syntax_styles.env_name,
        ThemeElement::StructureCommand => tema.syntax_styles.structure_command,
        ThemeElement::Command => tema.syntax_styles.command,
        ThemeElement::LineBreak => tema.syntax_styles.line_break,
        ThemeElement::SpecialChar => tema.syntax_styles.special_char,
        ThemeElement::Braces => tema.syntax_styles.braces,
        _ => TokenStyleFlags::default(),
    }
}

pub(crate) fn imposta_stile_elemento(
    tema: &mut EditorTheme,
    el: ThemeElement,
    flags: TokenStyleFlags,
) {
    match el {
        ThemeElement::SurfaceForeground => tema.syntax_styles.text = flags,
        ThemeElement::Comment => tema.syntax_styles.comment = flags,
        ThemeElement::MathDelimiter => tema.syntax_styles.math_delimiter = flags,
        ThemeElement::MathText => tema.syntax_styles.math_text = flags,
        ThemeElement::MathCommand => tema.syntax_styles.math_command = flags,
        ThemeElement::EnvCommand => tema.syntax_styles.env_command = flags,
        ThemeElement::EnvName => tema.syntax_styles.env_name = flags,
        ThemeElement::StructureCommand => tema.syntax_styles.structure_command = flags,
        ThemeElement::Command => tema.syntax_styles.command = flags,
        ThemeElement::LineBreak => tema.syntax_styles.line_break = flags,
        ThemeElement::SpecialChar => tema.syntax_styles.special_char = flags,
        ThemeElement::Braces => tema.syntax_styles.braces = flags,
        _ => {}
    }
}

/// Scheda parcheggiata in background (`schede[scheda_attiva]` e' sempre un segnaposto).
pub struct Scheda {
    pub path: Option<PathBuf>,
    pub contenuto: text_editor::Content,
    pub syntax: SyntaxTree,
    pub undo_history: crate::editor::history::UndoHistory,
    pub modificato: bool,
    pub scroll_y: f32,
}

impl Scheda {
    pub fn segnaposto() -> Self {
        Self {
            path: None,
            contenuto: text_editor::Content::new(),
            syntax: SyntaxTree::new().expect("inizializzazione parser tree-sitter-latex fallita"),
            undo_history: crate::editor::history::UndoHistory::new(),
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
            undo_history: crate::editor::history::UndoHistory::new(),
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

/// Scheda attiva nel pannello inferiore richiudibile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SchedaInferiore {
    #[default]
    Output,
    Problemi,
    Terminale,
}

/// Stato della shell persistente integrata nella scheda Terminale.
pub struct TerminaleState {
    pub attivo: bool,
    pub contenuto: text_editor::Content,
    pub buffer: String,
    pub input: String,
    pub stdin_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    pub kill_tx: Option<tokio::sync::oneshot::Sender<()>>,
    pub generazione: u64,
}

impl Default for TerminaleState {
    fn default() -> Self {
        Self {
            attivo: false,
            contenuto: text_editor::Content::with_text(
                "Terminale non avviato. Premi \"Avvia\" o scrivi un comando.",
            ),
            buffer: String::new(),
            input: String::new(),
            stdin_tx: None,
            kill_tx: None,
            generazione: 0,
        }
    }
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
    pub undo_history: crate::editor::history::UndoHistory,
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
    pub menu_visualizza: bool,
    pub avviso_sovrascrittura_tema: Option<AvvisoSovrascritturaTema>,
    pub finestra_compilazione: Option<FinestraCompilazioneState>,
    pub finestra_temi: Option<FinestraTemiState>,
    pub finestra_keybindings: Option<FinestraKeybindingsState>,
    pub keybinding_map: KeybindingMap,
    pub viewport_finestra: Size,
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

    // --- build e pannello inferiore ---
    pub scheduler: BuildScheduler,
    pub canceller: Option<BuildCanceller>,
    pub profilo: String,
    pub motore: Engine,
    /// Radice dell'ultima build (puo' differire dal file aperto: `% !TeX root`).
    pub radice_build: Option<PathBuf>,
    /// Impronta bibliografica dell'ultima build riuscita, con la sua radice.
    pub impronta_bib: Option<(PathBuf, AuxFingerprint)>,
    pub pannello_inferiore_aperto: bool,
    pub scheda_inferiore: SchedaInferiore,
    pub build_log_buffer: String,
    pub build_streaming_attivo: Arc<AtomicBool>,
    pub build_log_condiviso: Option<Arc<Mutex<String>>>,
    pub build_stdin_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    pub build_stdin_input: String,
    pub terminale: TerminaleState,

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
        let keybinding_map = KeybindingMap::from_overrides(&impostazioni.keybindings);
        let template = settings_io::carica_template(&impostazioni);
        let mut syntax =
            SyntaxTree::new().expect("inizializzazione parser tree-sitter-latex fallita");
        let _ = syntax.parse_str(&template);
        let cwl = CwlState::load();
        let profilo_def = impostazioni.default_profile();
        let profilo = profilo_def.name;
        let motore = impostazioni
            .build_options
            .motore_dedotto()
            .unwrap_or(profilo_def.engine);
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
                undo_history: crate::editor::history::UndoHistory::new(),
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
                menu_visualizza: false,
                avviso_sovrascrittura_tema: None,
                finestra_compilazione: None,
                finestra_temi: None,
                finestra_keybindings: None,
                keybinding_map,
                viewport_finestra: Size::new(1280.0, 800.0),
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
                pannello_inferiore_aperto: true,
                scheda_inferiore: SchedaInferiore::Output,
                build_log_buffer: String::new(),
                build_streaming_attivo: Arc::new(AtomicBool::new(true)),
                build_log_condiviso: None,
                build_stdin_tx: None,
                build_stdin_input: String::new(),
                terminale: TerminaleState::default(),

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


    fn finestra_in_interazione(&self) -> bool {
        self.finestra_compilazione
            .as_ref()
            .is_some_and(|s| s.finestra.in_interazione())
            || self
                .finestra_temi
                .as_ref()
                .is_some_and(|s| s.finestra.in_interazione())
            || self
                .avviso_sovrascrittura_tema
                .as_ref()
                .is_some_and(|s| s.finestra.in_interazione())
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let sub_tastiera = if let Some(kb_state) = &self.finestra_keybindings {
            if kb_state.azione_in_cattura.is_some() {
                keyboard::on_key_press(|key, modifiers| {
                    let spec = command::da_evento_tastiera(&key, modifiers)?;
                    if spec.key == "Escape"
                        && !spec.modifiers.ctrl
                        && !spec.modifiers.shift
                        && !spec.modifiers.alt
                    {
                        Some(Message::Keybindings(KeybindingsMessage::AnnullaCattura))
                    } else {
                        Some(Message::Keybindings(KeybindingsMessage::TastoCatturato(
                            spec,
                        )))
                    }
                })
            } else {
                keyboard::on_key_press(|key, _modifiers| match key {
                    Key::Named(Named::Escape) => {
                        Some(Message::Keybindings(KeybindingsMessage::Chiudi))
                    }
                    _ => None,
                })
            }
        } else {
            keyboard::on_key_press(|key, modifiers| {
                Some(Message::Keybindings(KeybindingsMessage::TastoPremuto(
                    key, modifiers,
                )))
            })
        };

        let sub_watcher = match &self.progetto {
            Some(progetto) => crate::watcher::subscription(progetto.dir().to_path_buf())
                .map(|e| Message::Io(IoMessage::Fs(e))),
            None => Subscription::none(),
        };

        let sub_eventi = if self.layout.trascinamento.is_some() {
            event::listen_with(|evento, _stato, _id| match evento {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::Layout(LayoutMessage::Muovi(position)))
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Window(window::Event::Unfocused) => {
                    Some(Message::Layout(LayoutMessage::TerminaTrascinamento))
                }
                Event::Window(window::Event::Resized(size)) => {
                    Some(Message::FinestraRidimensionata(size))
                }
                _ => None,
            })
        } else if self.finestra_in_interazione() {
            event::listen_with(|evento, _stato, _id| match evento {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::Finestra(FinestraMessage::MuoviCursore(position)))
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Window(window::Event::Unfocused) => {
                    Some(Message::Finestra(FinestraMessage::TerminaInterazione))
                }
                Event::Window(window::Event::Resized(size)) => {
                    Some(Message::FinestraRidimensionata(size))
                }
                _ => None,
            })
        } else {
            event::listen_with(|evento, _stato, _id| match evento {
                Event::Window(window::Event::Resized(size)) => {
                    Some(Message::FinestraRidimensionata(size))
                }
                _ => None,
            })
        };

        Subscription::batch([sub_tastiera, sub_eventi, sub_watcher])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Command(comando) => self.update_command(comando),
            Message::Editor(m) => self.update_editor(m),
            Message::Io(m) => self.update_io(m),
            Message::Build(m) => self.update_build(m),
            Message::Pdf(m) => self.update_pdf(m),
            Message::Lsp(m) => self.update_lsp(m),
            Message::Terminale(m) => self.update_terminale(m),
            Message::Keybindings(m) => self.update_keybindings(m),
            Message::Layout(msg) => {
                self.layout.update(msg, self.mostra_outline);
                Task::none()
            }
            Message::Finestra(msg) => {
                self.update_finestra(msg);
                Task::none()
            }
            Message::FinestraRidimensionata(size) => {
                if size.width.is_finite()
                    && size.height.is_finite()
                    && size.width > 0.0
                    && size.height > 0.0
                {
                    self.viewport_finestra = size;
                }
                Task::none()
            }
            Message::HoverMenuTemi(aperto) => {
                self.menu_temi_aperto = aperto;
                Task::none()
            }
        }
    }

    fn update_finestra(&mut self, msg: FinestraMessage) {
        match msg {
            FinestraMessage::AssorbiClick => {}
            FinestraMessage::IniziaSpostamento { id, viewport }
            | FinestraMessage::IniziaRidimensionamento { id, viewport, .. } => {
                if viewport.width.is_finite()
                    && viewport.height.is_finite()
                    && viewport.width > 0.0
                    && viewport.height > 0.0
                {
                    self.viewport_finestra = viewport;
                }
                match id {
                    FinestraId::Compilazione => {
                        if let Some(state) = &mut self.finestra_compilazione {
                            state.finestra.update(msg, self.viewport_finestra);
                        }
                    }
                    FinestraId::Temi => {
                        if let Some(state) = &mut self.finestra_temi {
                            state.finestra.update(msg, self.viewport_finestra);
                        }
                    }
                    FinestraId::AvvisoTema => {
                        if let Some(avviso) = &mut self.avviso_sovrascrittura_tema {
                            avviso.finestra.update(msg, self.viewport_finestra);
                        }
                    }
                }
            }
            FinestraMessage::MuoviCursore(_) | FinestraMessage::TerminaInterazione => {
                let viewport = self.viewport_finestra;
                if let Some(state) = &mut self.finestra_compilazione {
                    state.finestra.update(msg, viewport);
                }
                if let Some(state) = &mut self.finestra_temi {
                    state.finestra.update(msg, viewport);
                }
                if let Some(avviso) = &mut self.avviso_sovrascrittura_tema {
                    avviso.finestra.update(msg, viewport);
                }
            }
        }
    }
    /// Chiude i menu contestuali di editor e viewer PDF e il popup di completamento.
    pub(crate) fn chiudi_menu(&mut self) {
        self.menu_editor = None;
        self.menu_pdf = None;
        self.menu_opzioni = false;
        self.menu_temi_aperto = false;
        self.menu_visualizza = false;
        self.chiudi_completamento();
    }

    /// Aggiorna il flag atomico di visibilita' della scheda Output e, se l'utente
    /// apre il pannello o seleziona Output durante una build attiva, allinea subito
    /// il buffer a schermo dallo snapshot condiviso in background.
    pub(crate) fn aggiorna_stato_streaming_build(&mut self) {
        let visibile =
            self.pannello_inferiore_aperto && self.scheda_inferiore == SchedaInferiore::Output;
        let era_visibile = self
            .build_streaming_attivo
            .swap(visibile, Ordering::AcqRel);

        if visibile && !era_visibile && self.in_compilazione() {
            let snapshot = self
                .build_log_condiviso
                .as_ref()
                .and_then(|log| log.lock().ok().map(|g| g.clone()));
            if let Some(grezzo) = snapshot {
                let mut pulito = pulisci_ansi(&grezzo);
                if !pulito.is_empty() {
                    tronca_log_se_necessario(&mut pulito);
                    self.build_log_buffer = pulito;
                    self.log_content = text_editor::Content::with_text(&self.build_log_buffer);
                    self.log_content.perform(text_editor::Action::Move(
                        text_editor::Motion::DocumentEnd,
                    ));
                }
            }
        }
    }

    pub(crate) fn tema_editor(&self) -> EditorTheme {
        if let Some(state) = &self.finestra_temi {
            return state.bozza.clone();
        }
        self.impostazioni.active_theme()
    }

    /// Gestisce il file scelto dal dialogo "Importa tema..." (Layer 1 -> Layer 2 -> Layer 3).
    pub(crate) fn gestisci_tema_scelto(&mut self, path: Option<PathBuf>) -> Task<Message> {
        let Some(sorgente) = path else {
            return Task::none();
        };

        let contenuto = match std::fs::read_to_string(&sorgente) {
            Ok(testo) => testo,
            Err(err) => {
                self.stato = format!("Impossibile leggere il file tema: {err}");
                return Task::none();
            }
        };

        let fallback_stem = sorgente
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("tema-importato");

        let importati = match import_all_and_normalize(&contenuto, fallback_stem) {
            Ok(res) => res,
            Err(err) => {
                self.stato = format!("{err}");
                return Task::none();
            }
        };

        if importati.len() == 1 {
            let importato = importati.into_iter().next().unwrap();
            let convertito = importato.kind == ThemeImportKind::Converted;
            let destinazione = settings_io::percorso_tema_permanente(&importato.theme.id);

            if destinazione.exists() && self.impostazioni.warn_theme_overwrite {
                self.avviso_sovrascrittura_tema = Some(AvvisoSovrascritturaTema {
                    tema: importato.theme,
                    toml_normalizzato: importato.canonical_toml,
                    convertito,
                    non_mostrare_piu: false,
                    finestra: StatoFinestra::nuova(460.0, 230.0, 380.0, 200.0),
                });
                return Task::none();
            }

            self.completa_importazione_tema(importato.theme, &importato.canonical_toml, convertito);
            return Task::none();
        }

        let mut importati_ok = 0usize;
        for importato in importati {
            let convertito = importato.kind == ThemeImportKind::Converted;
            let destinazione = settings_io::percorso_tema_permanente(&importato.theme.id);
            if destinazione.exists()
                && self.impostazioni.warn_theme_overwrite
                && self.avviso_sovrascrittura_tema.is_none()
            {
                self.avviso_sovrascrittura_tema = Some(AvvisoSovrascritturaTema {
                    tema: importato.theme,
                    toml_normalizzato: importato.canonical_toml,
                    convertito,
                    non_mostrare_piu: false,
                    finestra: StatoFinestra::nuova(460.0, 230.0, 380.0, 200.0),
                });
                continue;
            }
            self.completa_importazione_tema(importato.theme, &importato.canonical_toml, convertito);
            importati_ok += 1;
        }
        if importati_ok > 0 {
            self.stato = format!("Importati {importati_ok} temi");
        }
        Task::none()
    }

    /// Salva il tema gia' normalizzato nella cartella permanente `themes/` e lo registra
    /// nell'elenco dei temi disponibili senza modificare il tema attualmente attivo.
    fn completa_importazione_tema(
        &mut self,
        tema: EditorTheme,
        canonical_toml: &str,
        convertito: bool,
    ) {
        match settings_io::salva_tema_permanente(&tema.id, canonical_toml) {
            Ok(_) => {
                let nome = tema.name.clone();
                self.impostazioni.register_custom_themes(vec![tema]);
                self.stato = if convertito {
                    format!("Tema «{nome}» convertito e importato")
                } else {
                    format!("Tema «{nome}» importato")
                };
            }
            Err(err) => {
                self.stato = format!("Salvataggio tema fallito: {err}");
            }
        }
    }

    fn salva_tema_personalizzato(&mut self, mut bozza: EditorTheme, chiudi: bool) {
        let nome_pulito = bozza.name.trim();
        if nome_pulito.is_empty() {
            bozza.name = "Tema Personalizzato".to_string();
        } else {
            bozza.name = nome_pulito.to_string();
        }

        let mut id_finale = slugify_theme_id(&bozza.id);
        if EditorTheme::is_builtin_id(&id_finale) {
            id_finale.push_str("-custom");
        }
        bozza.id = id_finale.clone();

        let toml_canonico = match bozza.to_native_toml() {
            Ok(t) => t,
            Err(err) => {
                self.stato = format!("Serializzazione tema fallita: {err}");
                return;
            }
        };

        if let Err(err) = settings_io::salva_tema_permanente(&id_finale, &toml_canonico) {
            self.stato = format!("Salvataggio tema fallito: {err}");
            return;
        }

        let nome_tema = bozza.name.clone();
        self.impostazioni.register_custom_themes(vec![bozza.clone()]);
        self.impostazioni.editor_theme = id_finale.clone();

        match settings_io::salva_tema_globale(self.config_globale.as_deref(), &id_finale) {
            Ok(nuovo_toml) => {
                self.config_globale = Some(nuovo_toml);
                self.stato = format!("Tema «{nome_tema}» salvato e attivato");
            }
            Err(err) => {
                self.stato = format!("Tema «{nome_tema}» salvato (config globale: {err})");
            }
        }

        if chiudi {
            self.finestra_temi = None;
        } else if let Some(state) = &mut self.finestra_temi {
            state.bozza = bozza.clone();
            state.base = bozza;
            state.modificata = false;
            state.sincronizza_hex_da_bozza();
        }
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

    fn applica_opzioni_compilazione(&mut self, bozza: BuildOptions, chiudi: bool) {
        self.impostazioni.build_options = bozza;
        if let Some(eng) = self.impostazioni.build_options.motore_dedotto() {
            self.motore = eng;
        }
        match settings_io::salva_build_options_globale(
            self.config_globale.as_deref(),
            &self.impostazioni.build_options,
        ) {
            Ok(nuovo_toml) => {
                self.config_globale = Some(nuovo_toml);
                self.stato = "Opzioni di compilazione salvate".into();
            }
            Err(err) => {
                self.stato = format!("Salvataggio opzioni compilazione fallito: {err}");
            }
        }
        if chiudi {
            self.finestra_compilazione = None;
        } else if let Some(state) = &mut self.finestra_compilazione {
            state.modificata = false;
        }
    }

    fn esegui_passi_risolti(
        &mut self,
        passi: Vec<ResolvedStep>,
        opzioni_attive: BuildOptions,
    ) -> Task<Message> {
        self.impostazioni.build_options = opzioni_attive;
        if let Some(eng) = self.impostazioni.build_options.motore_dedotto() {
            self.motore = eng;
        }
        let mut righe_log = vec!["=== Esecuzione comando di compilazione ===".to_string()];
        let mut primo_comando = None;
        for passo in passi {
            match passo {
                ResolvedStep::External {
                    program,
                    args,
                    raw_expanded,
                    ..
                } => {
                    if primo_comando.is_none() {
                        primo_comando = Some(raw_expanded.clone());
                    }
                    righe_log.push(format!("$ {program} {}", args.join(" ")));
                }
                ResolvedStep::InternalPdfView { embedded } => {
                    righe_log.push(if embedded {
                        "-> Visualizzatore PDF interno (embedded)".to_string()
                    } else {
                        "-> Visualizzatore PDF interno".to_string()
                    });
                }
            }
        }
        self.log_content = text_editor::Content::with_text(&righe_log.join("\n"));
        if let Some(cmd_str) = primo_comando {
            self.stato = format!("Esecuzione: {cmd_str}");
        }
        self.finestra_compilazione = None;
        self.avvia_build()
    }

    fn update_command(&mut self, comando: Command) -> Task<Message> {
        match comando {
            Command::NewFile => self.nuovo_file(),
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
                if self.finestra_keybindings.take().is_some() {
                    self.stato = "Modifiche scorciatoie annullate".into();
                    return Task::none();
                }
                if self.finestra_temi.take().is_some() {
                    self.stato = "Personalizzazione tema annullata".into();
                    return Task::none();
                }
                if self.finestra_compilazione.take().is_some() {
                    self.stato = "Modifiche compilazione annullate".into();
                    return Task::none();
                }
                if self.avviso_sovrascrittura_tema.take().is_some() {
                    self.stato = "Importazione tema annullata".into();
                    return Task::none();
                }
                let aveva_menu = self.menu_editor.is_some()
                    || self.menu_pdf.is_some()
                    || self.menu_opzioni
                    || self.menu_visualizza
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
            Command::OpenKeybindings => {
                self.chiudi_menu();
                self.finestra_keybindings = Some(FinestraKeybindingsState::nuova(
                    self.impostazioni.keybindings.clone(),
                ));
                Task::none()
            }
            Command::OpenBuildOptions => {
                self.chiudi_menu();
                self.finestra_compilazione = Some(FinestraCompilazioneState {
                    bozza: self.impostazioni.build_options.clone(),
                    modificata: false,
                    finestra: StatoFinestra::nuova(940.0, 680.0, 640.0, 460.0),
                });
                Task::none()
            }
            Command::CloseBuildOptions => {
                self.finestra_compilazione = None;
                Task::none()
            }
            Command::ApplyBuildOptions => {
                if let Some(bozza) = self.finestra_compilazione.as_ref().map(|s| s.bozza.clone()) {
                    self.applica_opzioni_compilazione(bozza, false);
                }
                Task::none()
            }
            Command::SaveAndCloseBuildOptions => {
                if let Some(bozza) = self.finestra_compilazione.as_ref().map(|s| s.bozza.clone()) {
                    self.applica_opzioni_compilazione(bozza, true);
                }
                Task::none()
            }
            Command::ResetBuildOptions => {
                if let Some(state) = &mut self.finestra_compilazione {
                    state.bozza = BuildOptions::default();
                    state.modificata = true;
                }
                Task::none()
            }
            Command::UpdateMetaCommand(campo, valore) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    match campo {
                        MetaCommandField::CompilaEVisualizza => {
                            state.bozza.meta.compila_e_visualizza = valore;
                        }
                        MetaCommandField::CompilatorePredefinito => {
                            state.bozza.meta.compilatore_predefinito = valore;
                        }
                        MetaCommandField::VisualizzatorePredefinito => {
                            state.bozza.meta.visualizzatore_predefinito = valore;
                        }
                        MetaCommandField::VisualizzatorePdf => {
                            state.bozza.meta.visualizzatore_pdf = valore;
                        }
                        MetaCommandField::Bibliografia => {
                            state.bozza.meta.bibliografia = valore;
                        }
                        MetaCommandField::Indice => {
                            state.bozza.meta.indice = valore;
                        }
                        MetaCommandField::Glossario => {
                            state.bozza.meta.glossario = valore;
                        }
                        MetaCommandField::CatenaPs => {
                            state.bozza.meta.catena_ps = valore;
                        }
                    }
                    state.modificata = true;
                }
                Task::none()
            }
            Command::RunMetaCommand(campo) => {
                let opzioni = self
                    .finestra_compilazione
                    .as_ref()
                    .map(|s| s.bozza.clone())
                    .unwrap_or_else(|| self.impostazioni.build_options.clone());
                let expr = match campo {
                    MetaCommandField::CompilaEVisualizza => &opzioni.meta.compila_e_visualizza,
                    MetaCommandField::CompilatorePredefinito => {
                        &opzioni.meta.compilatore_predefinito
                    }
                    MetaCommandField::VisualizzatorePredefinito => {
                        &opzioni.meta.visualizzatore_predefinito
                    }
                    MetaCommandField::VisualizzatorePdf => &opzioni.meta.visualizzatore_pdf,
                    MetaCommandField::Bibliografia => &opzioni.meta.bibliografia,
                    MetaCommandField::Indice => &opzioni.meta.indice,
                    MetaCommandField::Glossario => &opzioni.meta.glossario,
                    MetaCommandField::CatenaPs => &opzioni.meta.catena_ps,
                };
                let root = self
                    .file_corrente
                    .clone()
                    .unwrap_or_else(|| PathBuf::from("documento.tex"));
                let ctx = CommandContext::new(root);
                match risolvi_catena(expr, &opzioni, &ctx) {
                    Ok(passi) => self.esegui_passi_risolti(passi, opzioni),
                    Err(err) => {
                        self.stato = format!("Errore meta-comando: {err}");
                        Task::none()
                    }
                }
            }
            Command::AddUserCommand => {
                if let Some(state) = &mut self.finestra_compilazione {
                    let n = state.bozza.comandi_utente.len() + 1;
                    state.bozza.comandi_utente.push(UserCommand::new(
                        format!("ComandoUtente{n}"),
                        r#"pdflatex -synctex=1 -interaction=nonstopmode %.tex"#,
                    ));
                    state.modificata = true;
                }
                Task::none()
            }
            Command::AddFmtPresetCommand => {
                if let Some(state) = &mut self.finestra_compilazione {
                    let mut preset = UserCommand::preset_fmt_veloce();
                    if state
                        .bozza
                        .comandi_utente
                        .iter()
                        .any(|c| c.id == preset.id)
                    {
                        let n = state.bozza.comandi_utente.len() + 1;
                        preset.id = format!("CompilazioneCustom{n}");
                    }
                    state.bozza.comandi_utente.push(preset);
                    state.modificata = true;
                }
                Task::none()
            }
            Command::RemoveUserCommand(idx) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    if idx < state.bozza.comandi_utente.len() {
                        state.bozza.comandi_utente.remove(idx);
                        state.modificata = true;
                    }
                }
                Task::none()
            }
            Command::MoveUserCommandUp(idx) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    if idx > 0 && idx < state.bozza.comandi_utente.len() {
                        state.bozza.comandi_utente.swap(idx - 1, idx);
                        state.modificata = true;
                    }
                }
                Task::none()
            }
            Command::MoveUserCommandDown(idx) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    if idx + 1 < state.bozza.comandi_utente.len() {
                        state.bozza.comandi_utente.swap(idx, idx + 1);
                        state.modificata = true;
                    }
                }
                Task::none()
            }
            Command::UpdateUserCommandId(idx, nuovo_id) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    if let Some(cmd) = state.bozza.comandi_utente.get_mut(idx) {
                        cmd.id = nuovo_id;
                        state.modificata = true;
                    }
                }
                Task::none()
            }
            Command::UpdateUserCommandLine(idx, nuova_riga) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    if let Some(cmd) = state.bozza.comandi_utente.get_mut(idx) {
                        cmd.comando = nuova_riga;
                        state.modificata = true;
                    }
                }
                Task::none()
            }
            Command::SetUserCommandAsDefault(idx) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    if let Some(cmd) = state.bozza.comandi_utente.get(idx) {
                        let id = cmd.id.trim();
                        if !id.is_empty() {
                            state.bozza.meta.compilatore_predefinito = format!("txs:///{id}");
                            state.modificata = true;
                        }
                    }
                }
                Task::none()
            }
            Command::RunUserCommand(idx) => {
                let opzioni = self
                    .finestra_compilazione
                    .as_ref()
                    .map(|s| s.bozza.clone())
                    .unwrap_or_else(|| self.impostazioni.build_options.clone());
                let Some(cmd) = opzioni.comandi_utente.get(idx).cloned() else {
                    return Task::none();
                };
                let root = self
                    .file_corrente
                    .clone()
                    .unwrap_or_else(|| PathBuf::from("documento.tex"));
                let ctx = CommandContext::new(root);
                match risolvi_comando_utente(&cmd, &opzioni, &ctx) {
                    Ok(passi) => self.esegui_passi_risolti(passi, opzioni),
                    Err(err) => {
                        self.stato = format!("Errore comando utente «{}»: {err}", cmd.id);
                        Task::none()
                    }
                }
            }
            Command::ToggleBuildFlag(flag) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    let f = &mut state.bozza.opzioni;
                    match flag {
                        BuildFlagField::ControllaBibliografia => {
                            f.controlla_bibliografia = !f.controlla_bibliografia;
                        }
                        BuildFlagField::MostraMessaggiAvvio => {
                            f.mostra_messaggi_avvio = !f.mostra_messaggi_avvio;
                        }
                        BuildFlagField::RiusaIstanzaVisualizzatore => {
                            f.riusa_istanza_visualizzatore = !f.riusa_istanza_visualizzatore;
                        }
                        BuildFlagField::SostituisciVariabiliAmbiente => {
                            f.sostituisci_variabili_ambiente = !f.sostituisci_variabili_ambiente;
                        }
                        BuildFlagField::MostraLogSuErrore => {
                            f.mostra_log_su_errore = !f.mostra_log_su_errore;
                        }
                        BuildFlagField::InterpretaCommentiMagici => {
                            f.interpreta_commenti_magici = !f.interpreta_commenti_magici;
                        }
                        BuildFlagField::ModalitaInterattivaBuild => {
                            f.modalita_interattiva_build = !f.modalita_interattiva_build;
                        }
                    }
                    state.modificata = true;
                }
                Task::none()
            }
            Command::SelectStdoutPolicy(policy) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    state.bozza.opzioni.mostra_stdout = policy;
                    state.modificata = true;
                }
                Task::none()
            }
            Command::SetMaxCompilationCycles(cicli) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    state.bozza.opzioni.max_cicli_compilazione = cicli.clamp(1, 20);
                    state.modificata = true;
                }
                Task::none()
            }
            Command::UpdateAdditionalPath(campo, val) => {
                if let Some(state) = &mut self.finestra_compilazione {
                    match campo {
                        AdditionalPathField::FileRegistro => {
                            state.bozza.percorsi_aggiuntivi.file_registro = val;
                        }
                        AdditionalPathField::FilePdf => {
                            state.bozza.percorsi_aggiuntivi.file_pdf = val;
                        }
                        AdditionalPathField::ComandiPath => {
                            state.bozza.percorsi_aggiuntivi.comandi_path = val;
                        }
                    }
                    state.modificata = true;
                }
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
            Command::ImportTheme => {
                self.chiudi_menu();
                Task::perform(crate::dialogs::scegli_tema_da_importare(), |p| {
                    Message::Io(IoMessage::TemaScelto(p))
                })
            }
            Command::SetThemeOverwriteDontShowAgain(val) => {
                if let Some(avviso) = &mut self.avviso_sovrascrittura_tema {
                    avviso.non_mostrare_piu = val;
                }
                Task::none()
            }
            Command::ConfirmThemeOverwrite => {
                if let Some(avviso) = self.avviso_sovrascrittura_tema.take() {
                    if avviso.non_mostrare_piu {
                        self.impostazioni.warn_theme_overwrite = false;
                        if let Ok(nuovo_toml) = settings_io::salva_avviso_sovrascrittura_tema(
                            self.config_globale.as_deref(),
                            false,
                        ) {
                            self.config_globale = Some(nuovo_toml);
                        }
                    }
                    self.completa_importazione_tema(
                        avviso.tema,
                        &avviso.toml_normalizzato,
                        avviso.convertito,
                    );
                }
                Task::none()
            }
            Command::CancelThemeOverwrite => {
                self.avviso_sovrascrittura_tema = None;
                self.stato = "Importazione tema annullata".into();
                Task::none()
            }
            Command::OpenThemeEditor => {
                self.chiudi_menu();
                let attivo = self.impostazioni.active_theme();
                let tutti = self.impostazioni.available_themes();
                self.finestra_temi = Some(FinestraTemiState::da_tema(attivo, &tutti));
                Task::none()
            }
            Command::CloseThemeEditor => {
                self.finestra_temi = None;
                self.stato = "Modifiche tema annullate".into();
                Task::none()
            }
            Command::ApplyThemeEditor => {
                if let Some(bozza) = self.finestra_temi.as_ref().map(|s| s.bozza.clone()) {
                    self.salva_tema_personalizzato(bozza, false);
                }
                Task::none()
            }
            Command::SaveAndCloseThemeEditor => {
                if let Some(bozza) = self.finestra_temi.as_ref().map(|s| s.bozza.clone()) {
                    self.salva_tema_personalizzato(bozza, true);
                }
                Task::none()
            }
            Command::ResetThemeDraft => {
                if let Some(state) = &mut self.finestra_temi {
                    let id_corrente = state.bozza.id.clone();
                    let nome_corrente = state.bozza.name.clone();
                    state.bozza = state.base.clone();
                    if EditorTheme::is_builtin_id(&state.bozza.id) {
                        state.bozza.id = id_corrente;
                        state.bozza.name = nome_corrente;
                    }
                    state.modificata = true;
                    state.sincronizza_hex_da_bozza();
                }
                Task::none()
            }
            Command::ResetSelectedThemeElement => {
                if let Some(state) = &mut self.finestra_temi {
                    let el = state.selezionato;
                    let col_base = colore_rgba_elemento(&state.base, el);
                    let stile_base = stile_elemento(&state.base, el);
                    imposta_colore_elemento(&mut state.bozza, el, col_base);
                    imposta_stile_elemento(&mut state.bozza, el, stile_base);
                    state.modificata = true;
                    state.sincronizza_hex_da_bozza();
                }
                Task::none()
            }
            Command::SelectThemeBase(id) => {
                let tutti = self.impostazioni.available_themes();
                if let Some(trovato) = self.impostazioni.find_theme(&id) {
                    let (sel_prec, geom_prec) = self
                        .finestra_temi
                        .as_ref()
                        .map(|s| (s.selezionato, Some(s.finestra.clone())))
                        .unwrap_or((ThemeElement::Comment, None));
                    let mut nuovo = FinestraTemiState::da_tema(trovato, &tutti);
                    nuovo.selezionato = sel_prec;
                    if let Some(geom) = geom_prec {
                        nuovo.finestra = geom;
                    }
                    nuovo.sincronizza_hex_da_bozza();
                    self.finestra_temi = Some(nuovo);
                }
                Task::none()
            }
            Command::DuplicateThemeDraft => {
                let tutti = self.impostazioni.available_themes();
                if let Some(state) = &mut self.finestra_temi {
                    let nome_copia = format!("{} (Copia)", state.bozza.name.trim());
                    let (id_unico, nome_unico) = genera_identita_univoca(&nome_copia, &tutti);
                    state.bozza.id = id_unico;
                    state.bozza.name = nome_unico;
                    state.modificata = true;
                }
                Task::none()
            }
            Command::DeleteCustomTheme(id) => {
                if EditorTheme::is_builtin_id(&id) {
                    return Task::none();
                }
                match settings_io::elimina_tema_permanente(&id) {
                    Ok(()) => {
                        self.impostazioni.custom_themes.retain(|t| t.id != id);
                        if self.impostazioni.editor_theme == id {
                            self.impostazioni.editor_theme = EditorTheme::DEFAULT_ID.to_string();
                            if let Ok(nuovo_toml) = settings_io::salva_tema_globale(
                                self.config_globale.as_deref(),
                                EditorTheme::DEFAULT_ID,
                            ) {
                                self.config_globale = Some(nuovo_toml);
                            }
                        }
                        let geom_prec = self.finestra_temi.as_ref().map(|s| s.finestra.clone());
                        let tutti = self.impostazioni.available_themes();
                        let mut nuovo = FinestraTemiState::da_tema(
                            self.impostazioni.active_theme(),
                            &tutti,
                        );
                        if let Some(geom) = geom_prec {
                            nuovo.finestra = geom;
                        }
                        self.finestra_temi = Some(nuovo);
                        self.stato = format!("Tema «{id}» eliminato");
                    }
                    Err(err) => {
                        self.stato = format!("Impossibile eliminare il tema: {err}");
                    }
                }
                Task::none()
            }
            Command::UpdateThemeDraftName(nuovo_nome) => {
                let tutti = self.impostazioni.available_themes();
                if let Some(state) = &mut self.finestra_temi {
                    let era_nuovo_da_builtin = EditorTheme::is_builtin_id(&state.base.id);
                    state.bozza.name = nuovo_nome.clone();
                    if era_nuovo_da_builtin && !nuovo_nome.trim().is_empty() {
                        let (id_unico, _) = genera_identita_univoca(nuovo_nome.trim(), &tutti);
                        state.bozza.id = id_unico;
                    }
                    state.modificata = true;
                }
                Task::none()
            }
            Command::SelectThemeElement(el) => {
                if let Some(state) = &mut self.finestra_temi {
                    state.selezionato = el;
                    state.sincronizza_hex_da_bozza();
                }
                Task::none()
            }
            Command::UpdateThemeElementHex(raw_hex) => {
                if let Some(state) = &mut self.finestra_temi {
                    state.hex_input = raw_hex.clone();
                    let el = state.selezionato;
                    let parsed = if el.ha_alpha() {
                        RgbaColor::from_hex_str(&raw_hex)
                    } else {
                        RgbColor::from_hex_str(&raw_hex)
                            .map(|rgb| RgbaColor::new(rgb.r, rgb.g, rgb.b, 0xFF))
                    };
                    match parsed {
                        Ok(rgba) => {
                            imposta_colore_elemento(&mut state.bozza, el, rgba);
                            state.hex_valido = true;
                            state.modificata = true;
                        }
                        Err(_) => {
                            state.hex_valido = false;
                        }
                    }
                }
                Task::none()
            }
            Command::UpdateThemeElementChannel { r, g, b, a } => {
                if let Some(state) = &mut self.finestra_temi {
                    let el = state.selezionato;
                    let rgba = RgbaColor::new(r, g, b, if el.ha_alpha() { a } else { 0xFF });
                    imposta_colore_elemento(&mut state.bozza, el, rgba);
                    state.modificata = true;
                    state.sincronizza_hex_da_bozza();
                }
                Task::none()
            }
            Command::ToggleThemeElementBold(el) => {
                if let Some(state) = &mut self.finestra_temi {
                    if el.supporta_stile_testo() {
                        let mut flags = stile_elemento(&state.bozza, el);
                        flags.bold = !flags.bold;
                        imposta_stile_elemento(&mut state.bozza, el, flags);
                        state.modificata = true;
                    }
                }
                Task::none()
            }
            Command::ToggleThemeElementItalic(el) => {
                if let Some(state) = &mut self.finestra_temi {
                    if el.supporta_stile_testo() {
                        let mut flags = stile_elemento(&state.bozza, el);
                        flags.italic = !flags.italic;
                        imposta_stile_elemento(&mut state.bozza, el, flags);
                        state.modificata = true;
                    }
                }
                Task::none()
            }
            Command::ExportThemeDraft => {
                if let Some(state) = &self.finestra_temi {
                    let slug = slugify_theme_id(&state.bozza.id);
                    let nome_file = format!("{slug}.toml");
                    if let Ok(toml) = state.bozza.to_native_toml() {
                        return Task::perform(
                            crate::dialogs::scegli_file_esporta_tema(nome_file),
                            move |path| {
                                Message::Io(IoMessage::FileExportTemaScelto {
                                    path,
                                    toml: toml.clone(),
                                })
                            },
                        );
                    }
                }
                Task::none()
            }
            Command::ExportActiveTheme => {
                self.chiudi_menu();
                let attivo = self.tema_editor();
                let slug = slugify_theme_id(&attivo.id);
                let nome_file = format!("{slug}.toml");
                if let Ok(toml) = attivo.to_native_toml() {
                    return Task::perform(
                        crate::dialogs::scegli_file_esporta_tema(nome_file),
                        move |path| {
                            Message::Io(IoMessage::FileExportTemaScelto {
                                path,
                                toml: toml.clone(),
                            })
                        },
                    );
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
            Command::ToggleMenuVisualizza => {
                let aperto = self.menu_visualizza;
                self.chiudi_menu();
                self.menu_visualizza = !aperto;
                Task::none()
            }
            Command::ToggleSyntaxWarnings => {
                let nuovo_valore = !self.impostazioni.mostra_warning_sintassi;
                self.impostazioni.mostra_warning_sintassi = nuovo_valore;
                self.ricalcola_diagnostiche();
                match settings_io::salva_mostra_warning_sintassi(
                    self.config_globale.as_deref(),
                    nuovo_valore,
                ) {
                    Ok(nuovo_toml) => {
                        self.config_globale = Some(nuovo_toml);
                        self.stato = if nuovo_valore {
                            "Warning di sintassi attivati".into()
                        } else {
                            "Warning di sintassi nascosti".into()
                        };
                    }
                    Err(err) => {
                        self.stato = format!("Salvataggio preferenza warning fallito: {err}");
                    }
                }
                Task::none()
            }
            Command::ToggleBottomPanel => {
                self.pannello_inferiore_aperto = !self.pannello_inferiore_aperto;
                self.aggiorna_stato_streaming_build();
                Task::none()
            }
            Command::SelectBottomTab(scheda) => {
                self.pannello_inferiore_aperto = true;
                self.scheda_inferiore = scheda;
                self.aggiorna_stato_streaming_build();
                if scheda == SchedaInferiore::Terminale
                    && !self.terminale.attivo
                    && self.terminale.generazione == 0
                {
                    return self.avvia_terminale();
                }
                Task::none()
            }
            Command::ToggleTerminal => {
                if !self.terminale.attivo {
                    self.pannello_inferiore_aperto = true;
                    self.scheda_inferiore = SchedaInferiore::Terminale;
                    self.aggiorna_stato_streaming_build();
                    return self.avvia_terminale();
                }
                if !self.pannello_inferiore_aperto
                    || self.scheda_inferiore != SchedaInferiore::Terminale
                {
                    self.pannello_inferiore_aperto = true;
                    self.scheda_inferiore = SchedaInferiore::Terminale;
                } else {
                    self.pannello_inferiore_aperto = false;
                }
                self.aggiorna_stato_streaming_build();
                Task::none()
            }
            Command::RestartTerminal => {
                self.pannello_inferiore_aperto = true;
                self.scheda_inferiore = SchedaInferiore::Terminale;
                self.aggiorna_stato_streaming_build();
                self.riavvia_terminale()
            }
            Command::StopTerminal => {
                self.termina_terminale();
                Task::none()
            }
            Command::ClearTerminal => {
                self.pulisci_terminale();
                Task::none()
            }
            Command::EditorAction(azione) => self.esegui_azione_editor(azione),
        }
    }
}

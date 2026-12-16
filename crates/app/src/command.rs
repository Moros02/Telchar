use crate::app::SchedaInferiore;
use crate::editor::history::EditorKeyAction;
use iced::keyboard::{key::Named, Key, Modifiers};
use std::path::PathBuf;
use telchar_core::{
    ActionDomain, Engine, KeyModifiersSpec, KeyStrokeSpec, KeybindingMap, SourceLocation,
    StdoutPolicy,
};

/// Campo della sezione "Meta-comandi" nella schermata Opzioni -> Compilazione.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetaCommandField {
    CompilaEVisualizza,
    CompilatorePredefinito,
    VisualizzatorePredefinito,
    VisualizzatorePdf,
    Bibliografia,
    Indice,
    Glossario,
    CatenaPs,
}

/// Spunta booleana della sezione "Opzioni di compilazione".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildFlagField {
    ControllaBibliografia,
    MostraMessaggiAvvio,
    RiusaIstanzaVisualizzatore,
    SostituisciVariabiliAmbiente,
    MostraLogSuErrore,
    InterpretaCommentiMagici,
    ModalitaInterattivaBuild,
}

/// Campo nella sottosezione "Percorsi di ricerca aggiuntivi".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdditionalPathField {
    FileRegistro,
    FilePdf,
    ComandiPath,
}

/// Singolo elemento personalizzabile nell'editor dei temi (superfici e token sintattici).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeElement {
    // Superfici editor
    SurfaceBackground,
    SurfaceForeground,
    SurfaceSelection,
    SurfaceGutterForeground,
    SurfaceBorder,
    // Token sintattici LaTeX
    Comment,
    MathDelimiter,
    MathText,
    MathCommand,
    EnvCommand,
    EnvName,
    StructureCommand,
    Command,
    LineBreak,
    SpecialChar,
    Braces,
}

impl ThemeElement {
    /// Tutte le superfici dell'editor in ordine tabellare.
    pub const SUPERFICI: [ThemeElement; 5] = [
        Self::SurfaceBackground,
        Self::SurfaceForeground,
        Self::SurfaceSelection,
        Self::SurfaceGutterForeground,
        Self::SurfaceBorder,
    ];

    /// Tutti i token sintattici LaTeX in ordine tabellare.
    pub const SINTASSI: [ThemeElement; 11] = [
        Self::Comment,
        Self::MathDelimiter,
        Self::MathText,
        Self::MathCommand,
        Self::EnvCommand,
        Self::EnvName,
        Self::StructureCommand,
        Self::Command,
        Self::LineBreak,
        Self::SpecialChar,
        Self::Braces,
    ];

    /// Identificativo tecnico stile TeXstudio mostrato nella prima colonna.
    pub const fn identificatore(self) -> &'static str {
        match self {
            Self::SurfaceBackground => "sfondo",
            Self::SurfaceForeground => "testoNormale",
            Self::SurfaceSelection => "selezione",
            Self::SurfaceGutterForeground => "numeriRiga",
            Self::SurfaceBorder => "bordoEditor",
            Self::Comment => "commento",
            Self::MathDelimiter => "delimitatore-matematica",
            Self::MathText => "testo-matematico",
            Self::MathCommand => "comando-matematica",
            Self::EnvCommand => "comando-ambiente",
            Self::EnvName => "ambiente",
            Self::StructureCommand => "struttura",
            Self::Command => "parolaChiave",
            Self::LineBreak => "interruzioneRiga",
            Self::SpecialChar => "carattereSpeciale",
            Self::Braces => "parentesi",
        }
    }

    /// Indica se l'elemento supporta gli attributi tipografici Grassetto (B) e Corsivo (I).
    pub const fn supporta_stile_testo(self) -> bool {
        !matches!(
            self,
            Self::SurfaceBackground
                | Self::SurfaceSelection
                | Self::SurfaceGutterForeground
                | Self::SurfaceBorder
        )
    }

    /// Indica se l'elemento utilizza un canale Alpha (RGBA).
    pub const fn ha_alpha(self) -> bool {
        matches!(self, Self::SurfaceSelection)
    }
}

/// Unica porta per le azioni dell'utente: scorciatoie, toolbar e UI puntano agli stessi comandi.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
#[allow(dead_code)]
pub enum Command {
    NewFile,
    Open,
    /// Apre un PDF già compilato (dialogo di selezione).
    OpenPdf,
    Save,
    SaveAs,
    Build,
    BuildWith(String),
    CancelBuild,
    SelectProfile(String),
    SelectEngine(Engine),
    GoToLine(usize), // 1-based
    ForwardSearch,
    PdfPrevPage,
    PdfNextPage,
    PdfZoomIn,
    PdfZoomOut,
    /// Chiude i menu contestuali aperti (editor e viewer PDF) e il popup di completamento.
    CloseContextMenu,
    /// Mostra/nasconde il pannello Outline.
    ToggleOutline,
    /// `textDocument/definition` dal cursore.
    GoToDefinition,
    /// Apre il completamento al cursore (Ctrl+Spazio).
    TriggerCompletion,
    CompletionNext,
    CompletionPrev,
    /// Inserisce il candidato selezionato.
    CompletionAccept,
    /// Crea un nuovo file `.tcwl` vuoto (senza pesi) nella cartella utente `user_cwl`.
    NewUserTcwl,
    /// Importa manualmente un preset di dizionari nella cartella utente (sovrascrivendo).
    ImportUserCwl,
    /// Esporta i dizionari utente in una cartella (formato `.tcwl` originale).
    ExportUserCwl,
    /// Esporta i dizionari utente in una cartella convertiti in `.cwl` (TeXstudio).
    ExportUserCwlAsCwl,
    /// Attiva/disattiva il blocco dell'aggiornamento automatico dei pesi (`scores.tcwl`).
    ToggleLockScores,
    /// Apre/chiude il menu a discesa "Opzioni".
    ToggleMenuOpzioni,
    /// Seleziona e applica un tema dell'editor tramite il suo `id`.
    SelectTheme(String),
    /// Apre il dialogo di selezione per importare un tema (nativo o da convertire).
    ImportTheme,
    /// Conferma la sovrascrittura del tema omonimo nella cartella permanente dei temi.
    ConfirmThemeOverwrite,
    /// Annulla la sovrascrittura del tema esistente.
    CancelThemeOverwrite,
    /// Aggiorna la spunta "Non mostrare più questo avviso" nella modale di sovrascrittura tema.
    SetThemeOverwriteDontShowAgain(bool),

    // --- personalizzazione temi (.toml) ---
    /// Apre la finestra modale di personalizzazione dei temi.
    OpenThemeEditor,
    /// Chiude la finestra di personalizzazione temi scartando le modifiche non salvate.
    CloseThemeEditor,
    /// Salva il tema in `<config>/themes/<id>.toml`, lo attiva e mantiene aperta la modale.
    ApplyThemeEditor,
    /// Salva il tema in `<config>/themes/<id>.toml`, lo attiva e chiude la modale.
    SaveAndCloseThemeEditor,
    /// Ripristina l'intera bozza ai valori del tema base selezionato.
    ResetThemeDraft,
    /// Ripristina solo l'elemento selezionato ai valori del tema base.
    ResetSelectedThemeElement,
    /// Carica un altro tema esistente come base di modifica nella bozza.
    SelectThemeBase(String),
    /// Duplica la bozza corrente come nuovo tema personalizzato con nome e ID distinti.
    DuplicateThemeDraft,
    /// Elimina un tema personalizzato salvato su disco.
    DeleteCustomTheme(String),
    /// Aggiorna il nome visualizzato (e l'ID slug se non fisso) nella bozza.
    UpdateThemeDraftName(String),
    /// Seleziona una riga nella tabella dell'editor temi.
    SelectThemeElement(ThemeElement),
    /// Aggiorna il campo esadecimale `#RRGGBB` / `#RRGGBBAA` dell'elemento selezionato.
    UpdateThemeElementHex(String),
    /// Aggiorna i canali R, G, B, A dell'elemento selezionato dagli slider.
    UpdateThemeElementChannel { r: u8, g: u8, b: u8, a: u8 },
    /// Attiva/disattiva il grassetto (B) per un elemento testuale/sintattico.
    ToggleThemeElementBold(ThemeElement),
    /// Attiva/disattiva il corsivo (I) per un elemento testuale/sintattico.
    ToggleThemeElementItalic(ThemeElement),
    /// Esporta la bozza corrente in un file `.toml` tramite dialogo nativo.
    ExportThemeDraft,
    /// Esporta direttamente il tema attualmente attivo in un file `.toml`.
    ExportActiveTheme,

    /// Apre `supersede.tcwl` nell'editor.
    EditSupersede,
    /// Apre `scores.tcwl` nell'editor.
    EditScores,
    /// Seleziona e inserisce il candidato all'indice dato (tra quelli visibili).
    CompletionSelect(usize),

    // --- schermata Opzioni -> Scorciatoie da tastiera ---
    /// Apre la finestra modale di configurazione delle scorciatoie da tastiera.
    OpenKeybindings,

    // --- schermata Opzioni -> Compilazione (stile TeXstudio) ---
    /// Apre la schermata delle opzioni di compilazione.
    OpenBuildOptions,
    /// Chiude la schermata delle opzioni di compilazione scartando le modifiche non applicate.
    CloseBuildOptions,
    /// Applica e salva su disco le opzioni di compilazione lasciando aperta la schermata.
    ApplyBuildOptions,
    /// Applica, salva su disco le opzioni di compilazione e chiude la schermata.
    SaveAndCloseBuildOptions,
    /// Ripristina i valori predefiniti stile TeXstudio nella bozza corrente.
    ResetBuildOptions,
    /// Modifica uno dei meta-comandi (`txs:///...`).
    UpdateMetaCommand(MetaCommandField, String),
    /// Esegue subito un meta-comando dalla schermata Compilazione (pulsante Play).
    RunMetaCommand(MetaCommandField),
    /// Aggiunge una nuova riga vuota in "Comandi definiti dall'utente".
    AddUserCommand,
    /// Aggiunge in un clic il preset `CompilazioneCustom`: `pdflatex -synctex=1 "&%" %.tex`.
    AddFmtPresetCommand,
    /// Rimuove il comando utente all'indice dato.
    RemoveUserCommand(usize),
    /// Sposta in alto il comando utente all'indice dato.
    MoveUserCommandUp(usize),
    /// Sposta in basso il comando utente all'indice dato.
    MoveUserCommandDown(usize),
    /// Aggiorna l'identificativo (`id`) del comando utente all'indice dato.
    UpdateUserCommandId(usize, String),
    /// Aggiorna la riga di comando (`pdflatex -synctex=1 "&%" %.tex`) all'indice dato.
    UpdateUserCommandLine(usize, String),
    /// Imposta `txs:///<id>` come compilatore predefinito.
    SetUserCommandAsDefault(usize),
    /// Esegue immediatamente il comando utente all'indice dato (pulsante Play).
    RunUserCommand(usize),
    /// Attiva/disattiva una delle spunte di "Opzioni di compilazione".
    ToggleBuildFlag(BuildFlagField),
    /// Seleziona la politica di visualizzazione dello standard output (stdout).
    SelectStdoutPolicy(StdoutPolicy),
    /// Imposta il numero massimo di cicli di compilazione (1..=20).
    SetMaxCompilationCycles(u32),
    /// Aggiorna uno dei percorsi di ricerca aggiuntivi.
    UpdateAdditionalPath(AdditionalPathField, String),

    // --- schede (multi-file) ---
    SwitchTab(usize),
    CloseTab(usize),
    CloseActiveTab,
    NextTab,
    PrevTab,
    /// Apre (o porta in primo piano) un file dal pannello progetto.
    OpenProjectFile(PathBuf),
    /// Apre il file nella scheda giusta e salta alla riga (diagnostiche, SyncTeX, definizione).
    GoToSource(SourceLocation),
    ShowOutlinePanel,
    ShowFilesPanel,
    // --- ricerca e sostituzione (case-sensitive) ---
    OpenFind,
    OpenReplace,
    CloseFind,
    FindNext,
    FindPrev,
    ReplaceOne,
    ReplaceAll,
    // --- modifica esterna ---
    /// Banner "Ricarica": scarta il buffer e rilegge il file dal disco.
    ReloadExternal,
    /// Banner "Ignora": tiene il buffer.
    IgnoreExternal,

    // --- menu Visualizza, pannello inferiore e terminale ---
    /// Apre/chiude il menu a discesa "Visualizza".
    ToggleMenuVisualizza,
    /// Mostra/nasconde i warning di sintassi provenienti dall'LSP nel pannello Problemi.
    ToggleSyntaxWarnings,
    /// Mostra/chiude il pannello inferiore (Output / Problemi / Terminale).
    ToggleBottomPanel,
    /// Seleziona una scheda specifica del pannello inferiore (e lo apre se chiuso).
    SelectBottomTab(SchedaInferiore),
    /// Mostra/attiva la scheda Terminale e avvia la shell se non e' in esecuzione.
    ToggleTerminal,
    /// Riavvia il processo della shell persistente nel terminale integrato.
    RestartTerminal,
    /// Termina il processo della shell persistente nel terminale integrato.
    StopTerminal,
    /// Pulisce il contenuto testuale del terminale integrato.
    ClearTerminal,
    /// Azione di editing testo eseguita sull'editor attivo (Undo/Redo, parole, commenti, riga).
    EditorAction(EditorKeyAction),
}

/// Azione risolta da un ID del catalogo keybindings.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedAction {
    Command(Command),
    Editor(EditorKeyAction),
}

/// Esito della risoluzione di una combinazione tasti all'interno del widget `text_editor`.
#[derive(Debug, Clone, PartialEq)]
pub enum EditorKeyOutcome {
    /// Esegue l'azione di editing testo classica associata.
    ExecuteEditor(EditorKeyAction),
    ExecuteGlobal(Command),
    Passthrough,
}

/// Converte un evento tastiera `iced` in una [`KeyStrokeSpec`] canonica.
///
/// Restituisce `None` se viene premuto solo un tasto modificatore puro (`Control`, `Shift`, `Alt`, `Super`).
pub fn da_evento_tastiera(key: &Key, modifiers: Modifiers) -> Option<KeyStrokeSpec> {
    let key_name = match key {
        Key::Named(named) => match named {
            Named::Control | Named::Shift | Named::Alt | Named::Super | Named::Meta | Named::Hyper => {
                return None;
            }
            Named::Backspace => "Backspace".to_string(),
            Named::Delete => "Delete".to_string(),
            Named::Enter => "Enter".to_string(),
            Named::Tab => "Tab".to_string(),
            Named::Escape => "Escape".to_string(),
            Named::Space => "Space".to_string(),
            Named::ArrowUp => "Up".to_string(),
            Named::ArrowDown => "Down".to_string(),
            Named::ArrowLeft => "Left".to_string(),
            Named::ArrowRight => "Right".to_string(),
            Named::Home => "Home".to_string(),
            Named::End => "End".to_string(),
            Named::PageUp => "PageUp".to_string(),
            Named::PageDown => "PageDown".to_string(),
            Named::Insert => "Insert".to_string(),
            Named::F1 => "F1".to_string(),
            Named::F2 => "F2".to_string(),
            Named::F3 => "F3".to_string(),
            Named::F4 => "F4".to_string(),
            Named::F5 => "F5".to_string(),
            Named::F6 => "F6".to_string(),
            Named::F7 => "F7".to_string(),
            Named::F8 => "F8".to_string(),
            Named::F9 => "F9".to_string(),
            Named::F10 => "F10".to_string(),
            Named::F11 => "F11".to_string(),
            Named::F12 => "F12".to_string(),
            Named::F13 => "F13".to_string(),
            Named::F14 => "F14".to_string(),
            Named::F15 => "F15".to_string(),
            Named::F16 => "F16".to_string(),
            Named::F17 => "F17".to_string(),
            Named::F18 => "F18".to_string(),
            Named::F19 => "F19".to_string(),
            Named::F20 => "F20".to_string(),
            Named::F21 => "F21".to_string(),
            Named::F22 => "F22".to_string(),
            Named::F23 => "F23".to_string(),
            Named::F24 => "F24".to_string(),
            altro => format!("{altro:?}"),
        },
        Key::Character(s) => {
            let raw = s.as_str();
            if raw.is_empty() {
                return None;
            }
            if raw == " " {
                "Space".to_string()
            } else {
                raw.to_string()
            }
        }
        Key::Unidentified => return None,
    };

    let spec = KeyStrokeSpec {
        modifiers: KeyModifiersSpec {
            ctrl: modifiers.command(),
            shift: modifiers.shift(),
            alt: modifiers.alt(),
        },
        key: key_name,
    }
    .normalized();

    Some(spec)
}

/// Risolve un identificativo del catalogo `telchar_core::keybindings` nell'azione concreta dell'app.
pub fn azione_per_id(id: &str) -> Option<ResolvedAction> {
    match id {
        // File
        "file.new" => Some(ResolvedAction::Command(Command::NewFile)),
        "file.open" => Some(ResolvedAction::Command(Command::Open)),
        "file.save" => Some(ResolvedAction::Command(Command::Save)),
        "file.save_as" => Some(ResolvedAction::Command(Command::SaveAs)),
        "file.close_tab" => Some(ResolvedAction::Command(Command::CloseActiveTab)),
        "file.next_tab" => Some(ResolvedAction::Command(Command::NextTab)),
        "file.prev_tab" => Some(ResolvedAction::Command(Command::PrevTab)),
        "file.reload_external" => Some(ResolvedAction::Command(Command::ReloadExternal)),

        // Modifica (Editor)
        "edit.undo" => Some(ResolvedAction::Editor(EditorKeyAction::Undo)),
        "edit.redo" => Some(ResolvedAction::Editor(EditorKeyAction::Redo)),
        "edit.delete_word_backward" => {
            Some(ResolvedAction::Editor(EditorKeyAction::DeleteWordBackward))
        }
        "edit.delete_word_forward" => {
            Some(ResolvedAction::Editor(EditorKeyAction::DeleteWordForward))
        }
        "edit.duplicate_line" => Some(ResolvedAction::Editor(EditorKeyAction::DuplicateLine)),
        "edit.toggle_comment" => Some(ResolvedAction::Editor(EditorKeyAction::ToggleComment)),
        "edit.select_all" => Some(ResolvedAction::Editor(EditorKeyAction::SelectAll)),

        // Ricerca
        "search.find" => Some(ResolvedAction::Command(Command::OpenFind)),
        "search.replace" => Some(ResolvedAction::Command(Command::OpenReplace)),
        "search.find_next" => Some(ResolvedAction::Command(Command::FindNext)),
        "search.find_prev" => Some(ResolvedAction::Command(Command::FindPrev)),
        "search.close" => Some(ResolvedAction::Command(Command::CloseFind)),

        // Compilazione
        "build.compile" => Some(ResolvedAction::Command(Command::Build)),
        "build.cancel" => Some(ResolvedAction::Command(Command::CancelBuild)),
        "build.options" => Some(ResolvedAction::Command(Command::OpenBuildOptions)),

        // Visualizzazione
        "view.toggle_sidebar" => Some(ResolvedAction::Command(Command::ToggleOutline)),
        "view.show_outline" => Some(ResolvedAction::Command(Command::ShowOutlinePanel)),
        "view.show_files" => Some(ResolvedAction::Command(Command::ShowFilesPanel)),
        "view.toggle_bottom_panel" => Some(ResolvedAction::Command(Command::ToggleBottomPanel)),
        "view.show_output" => Some(ResolvedAction::Command(Command::SelectBottomTab(
            SchedaInferiore::Output,
        ))),
        "view.show_problems" => Some(ResolvedAction::Command(Command::SelectBottomTab(
            SchedaInferiore::Problemi,
        ))),
        "view.show_terminal" => Some(ResolvedAction::Command(Command::SelectBottomTab(
            SchedaInferiore::Terminale,
        ))),

        // PDF e SyncTeX
        "pdf.open" => Some(ResolvedAction::Command(Command::OpenPdf)),
        "pdf.prev_page" => Some(ResolvedAction::Command(Command::PdfPrevPage)),
        "pdf.next_page" => Some(ResolvedAction::Command(Command::PdfNextPage)),
        "pdf.zoom_in" => Some(ResolvedAction::Command(Command::PdfZoomIn)),
        "pdf.zoom_out" => Some(ResolvedAction::Command(Command::PdfZoomOut)),
        "pdf.forward_search" => Some(ResolvedAction::Command(Command::ForwardSearch)),

        // LSP e Completamento
        "lsp.trigger_completion" => Some(ResolvedAction::Command(Command::TriggerCompletion)),
        "lsp.goto_definition" => Some(ResolvedAction::Command(Command::GoToDefinition)),
        "lsp.toggle_syntax_warnings" => {
            Some(ResolvedAction::Command(Command::ToggleSyntaxWarnings))
        }

        // Dizionari e Impostazioni
        "options.keybindings" => Some(ResolvedAction::Command(Command::OpenKeybindings)),
        "cwl.new_tcwl" => Some(ResolvedAction::Command(Command::NewUserTcwl)),
        "cwl.import_preset" => Some(ResolvedAction::Command(Command::ImportUserCwl)),
        "cwl.export_tcwl" => Some(ResolvedAction::Command(Command::ExportUserCwl)),
        "cwl.export_cwl" => Some(ResolvedAction::Command(Command::ExportUserCwlAsCwl)),
        "cwl.toggle_lock_scores" => Some(ResolvedAction::Command(Command::ToggleLockScores)),
        "settings.import_theme" => Some(ResolvedAction::Command(Command::ImportTheme)),
        "settings.open_theme_editor" => Some(ResolvedAction::Command(Command::OpenThemeEditor)),

        // Terminale
        "terminal.toggle" => Some(ResolvedAction::Command(Command::ToggleTerminal)),
        "terminal.restart" => Some(ResolvedAction::Command(Command::RestartTerminal)),
        "terminal.clear" => Some(ResolvedAction::Command(Command::ClearTerminal)),

        _ => None,
    }
}

/// Restituisce l'ID del catalogo keybindings corrispondente a un `Command` applicativo (se presente).
pub fn id_per_comando(cmd: &Command) -> Option<&'static str> {
    match cmd {
        Command::NewFile => Some("file.new"),
        Command::Open => Some("file.open"),
        Command::Save => Some("file.save"),
        Command::SaveAs => Some("file.save_as"),
        Command::CloseActiveTab => Some("file.close_tab"),
        Command::NextTab => Some("file.next_tab"),
        Command::PrevTab => Some("file.prev_tab"),
        Command::ReloadExternal => Some("file.reload_external"),
        Command::OpenFind => Some("search.find"),
        Command::OpenReplace => Some("search.replace"),
        Command::FindNext => Some("search.find_next"),
        Command::FindPrev => Some("search.find_prev"),
        Command::CloseFind => Some("search.close"),
        Command::Build => Some("build.compile"),
        Command::CancelBuild => Some("build.cancel"),
        Command::OpenBuildOptions => Some("build.options"),
        Command::ToggleOutline => Some("view.toggle_sidebar"),
        Command::ShowOutlinePanel => Some("view.show_outline"),
        Command::ShowFilesPanel => Some("view.show_files"),
        Command::ToggleBottomPanel => Some("view.toggle_bottom_panel"),
        Command::SelectBottomTab(SchedaInferiore::Output) => Some("view.show_output"),
        Command::SelectBottomTab(SchedaInferiore::Problemi) => Some("view.show_problems"),
        Command::SelectBottomTab(SchedaInferiore::Terminale) => Some("view.show_terminal"),
        Command::OpenPdf => Some("pdf.open"),
        Command::PdfPrevPage => Some("pdf.prev_page"),
        Command::PdfNextPage => Some("pdf.next_page"),
        Command::PdfZoomIn => Some("pdf.zoom_in"),
        Command::PdfZoomOut => Some("pdf.zoom_out"),
        Command::ForwardSearch => Some("pdf.forward_search"),
        Command::TriggerCompletion => Some("lsp.trigger_completion"),
        Command::GoToDefinition => Some("lsp.goto_definition"),
        Command::ToggleSyntaxWarnings => Some("lsp.toggle_syntax_warnings"),
        Command::OpenKeybindings => Some("options.keybindings"),
        Command::NewUserTcwl => Some("cwl.new_tcwl"),
        Command::ImportUserCwl => Some("cwl.import_preset"),
        Command::ExportUserCwl => Some("cwl.export_tcwl"),
        Command::ExportUserCwlAsCwl => Some("cwl.export_cwl"),
        Command::ToggleLockScores => Some("cwl.toggle_lock_scores"),
        Command::ImportTheme => Some("settings.import_theme"),
        Command::OpenThemeEditor => Some("settings.open_theme_editor"),
        Command::ToggleTerminal => Some("terminal.toggle"),
        Command::RestartTerminal => Some("terminal.restart"),
        Command::ClearTerminal => Some("terminal.clear"),
        Command::EditorAction(act) => match act {
            EditorKeyAction::Undo => Some("edit.undo"),
            EditorKeyAction::Redo => Some("edit.redo"),
            EditorKeyAction::DeleteWordBackward => Some("edit.delete_word_backward"),
            EditorKeyAction::DeleteWordForward => Some("edit.delete_word_forward"),
            EditorKeyAction::DuplicateLine => Some("edit.duplicate_line"),
            EditorKeyAction::ToggleComment => Some("edit.toggle_comment"),
            EditorKeyAction::SelectAll => Some("edit.select_all"),
        },
        _ => None,
    }
}

/// Restituisce la rappresentazione testuale della scorciatoia attiva associata a `cmd`
/// nella mappa `map` (es. `Some("Ctrl+O")`), oppure `None` se l'azione non ha scorciatoia.
pub fn scorciatoia_per_comando(cmd: &Command, map: &KeybindingMap) -> Option<String> {
    let id = id_per_comando(cmd)?;
    map.shortcut_for(id).map(|spec| spec.to_string())
}

/// Formatta un'etichetta aggiungendo tra parentesi la scorciatoia attiva se presente
/// (es. `"Salva"` + `Command::Save` -> `"Salva (Ctrl+S)"`, oppure `"Salva"` se assente).
pub fn etichetta_con_scorciatoia(etichetta: &str, cmd: &Command, map: &KeybindingMap) -> String {
    match scorciatoia_per_comando(cmd, map) {
        Some(sc) => format!("{etichetta} ({sc})"),
        None => etichetta.to_string(),
    }
}

/// Risolve una pressione tasto nel listener globale dell'applicazione (`Telchar::subscription`).
///
/// Restituisce solo `Command` applicativi (ignorando `ActionDomain::EditorEdit`, che vengono
/// gestiti esclusivamente all'interno del `text_editor` attivo).
pub fn risolvi_globale(key: &Key, modifiers: Modifiers, map: &KeybindingMap) -> Option<Command> {
    if matches!(key, Key::Named(Named::Escape))
        && !modifiers.command()
        && !modifiers.shift()
        && !modifiers.alt()
    {
        return Some(Command::CloseContextMenu);
    }

    let spec = da_evento_tastiera(key, modifiers)?;
    let desc = map.lookup(&spec)?;
    if desc.domain != ActionDomain::AppCommand {
        return None;
    }
    match azione_per_id(desc.id)? {
        ResolvedAction::Command(cmd) => Some(cmd),
        ResolvedAction::Editor(_) => None,
    }
}

/// Risolve una pressione tasto all'interno del widget `text_editor`.
///
/// Distingue tra azioni di editing testo (`EditorKeyOutcome::ExecuteEditor`), comandi globali
/// da consumare per evitare inserimenti indesiderati (`EditorKeyOutcome::ConsumeForGlobalCommand`)
/// e tasti ordinari da delegare al `text_editor` (`EditorKeyOutcome::Passthrough`).
pub fn risolvi_per_editor(
    key: &Key,
    modifiers: Modifiers,
    map: &KeybindingMap,
) -> EditorKeyOutcome {
    let Some(spec) = da_evento_tastiera(key, modifiers) else {
        return EditorKeyOutcome::Passthrough;
    };

    // Supporto nativo standard per Ctrl+Shift+Z come alias di Ripeti se non riassegnato.
    let ctrl_shift_z = KeyStrokeSpec::new(true, true, false, "Z");
    if spec == ctrl_shift_z && map.lookup(&spec).is_none() {
        return EditorKeyOutcome::ExecuteEditor(EditorKeyAction::Redo);
    }

    let Some(desc) = map.lookup(&spec) else {
        return EditorKeyOutcome::Passthrough;
    };

    match desc.domain {
        ActionDomain::EditorEdit => match azione_per_id(desc.id) {
            Some(ResolvedAction::Editor(act)) => EditorKeyOutcome::ExecuteEditor(act),
            _ => EditorKeyOutcome::Passthrough,
        },
        ActionDomain::AppCommand => match azione_per_id(desc.id) {
            Some(ResolvedAction::Command(cmd)) => EditorKeyOutcome::ExecuteGlobal(cmd),
            _ => EditorKeyOutcome::Passthrough,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn risolve_scorciatoia_dinamica_predefinita_personalizzata_e_rimossa() {
        let default_map = KeybindingMap::from_overrides(&BTreeMap::new());
        assert_eq!(
            scorciatoia_per_comando(&Command::Open, &default_map).as_deref(),
            Some("Ctrl+O")
        );
        assert_eq!(
            etichetta_con_scorciatoia("Apri", &Command::Open, &default_map),
            "Apri (Ctrl+O)"
        );

        let mut overrides = BTreeMap::new();
        overrides.insert(
            "file.open".to_string(),
            Some(KeyStrokeSpec::new(true, false, true, "O")),
        );
        overrides.insert("build.compile".to_string(), None);
        let custom_map = KeybindingMap::from_overrides(&overrides);

        assert_eq!(
            etichetta_con_scorciatoia("Apri", &Command::Open, &custom_map),
            "Apri (Ctrl+Alt+O)"
        );
        assert_eq!(scorciatoia_per_comando(&Command::Build, &custom_map), None);
        assert_eq!(
            etichetta_con_scorciatoia("Compila", &Command::Build, &custom_map),
            "Compila"
        );
    }
}

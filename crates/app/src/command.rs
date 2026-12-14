use crate::app::SchedaInferiore;
use iced::keyboard::{key::Named, Key, Modifiers};
use std::path::PathBuf;
use telchar_core::{Engine, SourceLocation, StdoutPolicy};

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

    /// Descrizione estesa mostrata nell'ispettore laterale.
    pub const fn descrizione(self) -> &'static str {
        match self {
            Self::SurfaceBackground => "Sfondo principale dell'area di scrittura",
            Self::SurfaceForeground => "Testo normale e stile predefinito del documento",
            Self::SurfaceSelection => "Evidenziazione della selezione (supporta trasparenza Alpha)",
            Self::SurfaceGutterForeground => "Numeri di riga nel margine sinistro (gutter)",
            Self::SurfaceBorder => "Bordo del pannello editor",
            Self::Comment => "Commenti LaTeX (% ...)",
            Self::MathDelimiter => "Delimitatori matematici ($, $$, \\(, \\), \\[, \\])",
            Self::MathText => "Testo, variabili e simboli in modalità matematica",
            Self::MathCommand => "Comandi e macro all'interno dell'ambiente matematico",
            Self::EnvCommand => "Comandi di apertura e chiusura ambiente (\\begin, \\end)",
            Self::EnvName => "Nome dell'ambiente tra graffe ({equation}, {itemize}...)",
            Self::StructureCommand => "Comandi strutturali e riferimenti (\\section, \\label, \\cite...)",
            Self::Command => "Comandi LaTeX generici (\\textbf, \\emph, \\item...)",
            Self::LineBreak => "Interruzione di riga esplicita (\\\\ e \\\\*)",
            Self::SpecialChar => "Caratteri speciali e di allineamento (&, ~, #, ^, _, \\$, \\%)",
            Self::Braces => "Parentesi graffe e quadre ({, }, [, ])",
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
}

/// `command == true` richiede Ctrl (Windows/Linux) o Cmd (macOS) e fa combaciare esattamente
/// anche Maiuscole (`shift`); `false` ignora tutti i modificatori.
#[derive(Debug, Clone, PartialEq)]
pub struct Shortcut {
    pub key: Key,
    pub command: bool,
    pub shift: bool,
}

/// Unico posto dove vivono le scorciatoie.
pub fn default_keybindings() -> Vec<(Shortcut, Command)> {
    vec![
        (
            Shortcut {
                key: Key::Named(Named::F5),
                command: false,
                shift: false,
            },
            Command::Build,
        ),
        (
            Shortcut {
                key: Key::Named(Named::F12),
                command: false,
                shift: false,
            },
            Command::GoToDefinition,
        ),
        (
            Shortcut {
                key: Key::Named(Named::Space),
                command: true,
                shift: false,
            },
            Command::TriggerCompletion,
        ),
        (
            Shortcut {
                key: Key::Character("s".into()),
                command: true,
                shift: false,
            },
            Command::Save,
        ),
        (
            Shortcut {
                key: Key::Character("o".into()),
                command: true,
                shift: false,
            },
            Command::Open,
        ),
        (
            Shortcut {
                key: Key::Character("o".into()),
                command: true,
                shift: true,
            },
            Command::OpenPdf,
        ),
        (
            Shortcut {
                key: Key::Character("j".into()),
                command: true,
                shift: false,
            },
            Command::ForwardSearch,
        ),
        (
            Shortcut {
                key: Key::Character("f".into()),
                command: true,
                shift: false,
            },
            Command::OpenFind,
        ),
        (
            Shortcut {
                key: Key::Character("h".into()),
                command: true,
                shift: false,
            },
            Command::OpenReplace,
        ),
        (
            Shortcut {
                key: Key::Character("g".into()),
                command: true,
                shift: false,
            },
            Command::FindNext,
        ),
        (
            Shortcut {
                key: Key::Character("g".into()),
                command: true,
                shift: true,
            },
            Command::FindPrev,
        ),
        (
            Shortcut {
                key: Key::Named(Named::F3),
                command: false,
                shift: false,
            },
            Command::FindNext,
        ),
        (
            Shortcut {
                key: Key::Character("w".into()),
                command: true,
                shift: false,
            },
            Command::CloseActiveTab,
        ),
        (
            Shortcut {
                key: Key::Named(Named::Tab),
                command: true,
                shift: false,
            },
            Command::NextTab,
        ),
        (
            Shortcut {
                key: Key::Named(Named::Tab),
                command: true,
                shift: true,
            },
            Command::PrevTab,
        ),
        (
            Shortcut {
                key: Key::Character("`".into()),
                command: true,
                shift: false,
            },
            Command::ToggleTerminal,
        ),
        (
            Shortcut {
                key: Key::Character("t".into()),
                command: true,
                shift: true,
            },
            Command::ToggleBottomPanel,
        ),
        (
            Shortcut {
                key: Key::Named(Named::Escape),
                command: false,
                shift: false,
            },
            Command::CloseContextMenu,
        ),
    ]
}

fn e_spazio(k: &Key) -> bool {
    matches!(k, Key::Named(Named::Space)) || matches!(k, Key::Character(c) if c.as_str() == " ")
}

fn stessa_chiave(a: &Key, b: &Key) -> bool {
    if e_spazio(a) && e_spazio(b) {
        return true;
    }
    match (a, b) {
        (Key::Character(x), Key::Character(y)) => x.as_str().eq_ignore_ascii_case(y.as_str()),
        _ => a == b,
    }
}

fn corrisponde(s: &Shortcut, key: &Key, modifiers: Modifiers) -> bool {
    stessa_chiave(&s.key, key)
        && (!s.command || (modifiers.command() && modifiers.shift() == s.shift))
}

pub fn da_tasto(key: &Key, modifiers: Modifiers) -> Option<Command> {
    default_keybindings()
        .into_iter()
        .find(|(s, _)| corrisponde(s, key, modifiers))
        .map(|(_, c)| c)
}

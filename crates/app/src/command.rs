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

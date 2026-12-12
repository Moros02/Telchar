use iced::keyboard::{key::Named, Key, Modifiers};
use std::path::PathBuf;
use telchar_core::{Engine, SourceLocation};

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
    /// Apre `supersede.tcwl` nell'editor.
    EditSupersede,
    /// Apre `scores.tcwl` nell'editor.
    EditScores,
    /// Seleziona e inserisce il candidato all'indice dato (tra quelli visibili).
    CompletionSelect(usize),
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
                key: Key::Named(Named::Escape),
                command: false,
                shift: false,
            },
            Command::CloseContextMenu,
        ),
    ]
}

/// Con Maiuscole premuto il tasto logico e' `"O"` e non `"o"`: i caratteri si confrontano
/// senza distinguere maiuscole e minuscole.
/// La barra spaziatrice puo' arrivare come `Named::Space` o come carattere `" "`.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f5_compila_senza_modificatori() {
        assert_eq!(
            da_tasto(&Key::Named(Named::F5), Modifiers::default()),
            Some(Command::Build)
        );
    }

    #[test]
    fn f12_va_alla_definizione() {
        assert_eq!(
            da_tasto(&Key::Named(Named::F12), Modifiers::default()),
            Some(Command::GoToDefinition)
        );
    }

    #[test]
    fn ctrl_spazio_apre_il_completamento() {
        assert_eq!(
            da_tasto(&Key::Named(Named::Space), Modifiers::COMMAND),
            Some(Command::TriggerCompletion)
        );
        assert_eq!(da_tasto(&Key::Named(Named::Space), Modifiers::default()), None);
    }

    #[test]
    fn ctrl_spazio_come_carattere() {
        assert_eq!(
            da_tasto(&Key::Character(" ".into()), Modifiers::COMMAND),
            Some(Command::TriggerCompletion)
        );
        assert_eq!(da_tasto(&Key::Character(" ".into()), Modifiers::default()), None);
    }

    #[test]
    fn ctrl_j_e_forward_search() {
        assert_eq!(
            da_tasto(&Key::Character("j".into()), Modifiers::COMMAND),
            Some(Command::ForwardSearch)
        );
    }

    #[test]
    fn j_senza_ctrl_non_e_un_comando() {
        assert_eq!(da_tasto(&Key::Character("j".into()), Modifiers::default()), None);
    }

    #[test]
    fn ctrl_o_apre_il_tex() {
        assert_eq!(
            da_tasto(&Key::Character("o".into()), Modifiers::COMMAND),
            Some(Command::Open)
        );
    }

    #[test]
    fn ctrl_shift_o_apre_il_pdf() {
        let mods = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(
            da_tasto(&Key::Character("o".into()), mods),
            Some(Command::OpenPdf)
        );
        // Con Maiuscole il tasto logico e' maiuscolo.
        assert_eq!(
            da_tasto(&Key::Character("O".into()), mods),
            Some(Command::OpenPdf)
        );
    }

    #[test]
    fn ctrl_shift_o_non_apre_il_tex() {
        let mods = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_ne!(
            da_tasto(&Key::Character("O".into()), mods),
            Some(Command::Open)
        );
    }

    #[test]
    fn ctrl_s_con_shift_non_salva() {
        let mods = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(da_tasto(&Key::Character("s".into()), mods), None);
    }

    #[test]
    fn o_senza_ctrl_non_e_un_comando() {
        assert_eq!(da_tasto(&Key::Character("o".into()), Modifiers::default()), None);
    }

    #[test]
    fn esc_chiude_i_menu_contestuali() {
        assert_eq!(
            da_tasto(&Key::Named(Named::Escape), Modifiers::default()),
            Some(Command::CloseContextMenu)
        );
    }

    #[test]
    fn scorciatoie_di_ricerca() {
        let c = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(da_tasto(&Key::Character("f".into()), c), Some(Command::OpenFind));
        assert_eq!(da_tasto(&Key::Character("h".into()), c), Some(Command::OpenReplace));
        assert_eq!(da_tasto(&Key::Character("g".into()), c), Some(Command::FindNext));
        assert_eq!(da_tasto(&Key::Character("G".into()), cs), Some(Command::FindPrev));
        assert_eq!(
            da_tasto(&Key::Named(Named::F3), Modifiers::default()),
            Some(Command::FindNext)
        );
        assert_eq!(da_tasto(&Key::Character("f".into()), Modifiers::default()), None);
    }

    #[test]
    fn scorciatoie_delle_schede() {
        let c = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(da_tasto(&Key::Character("w".into()), c), Some(Command::CloseActiveTab));
        assert_eq!(da_tasto(&Key::Named(Named::Tab), c), Some(Command::NextTab));
        assert_eq!(da_tasto(&Key::Named(Named::Tab), cs), Some(Command::PrevTab));
        assert_eq!(da_tasto(&Key::Named(Named::Tab), Modifiers::default()), None);
    }

    #[test]
    fn nessuna_scorciatoia_duplicata() {
        let tutte = default_keybindings();
        for (i, (a, _)) in tutte.iter().enumerate() {
            for (b, _) in tutte.iter().skip(i + 1) {
                assert!(
                    !(stessa_chiave(&a.key, &b.key) && a.command == b.command && a.shift == b.shift),
                    "scorciatoia duplicata: {a:?}"
                );
            }
        }
    }
}

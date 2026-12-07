use iced::keyboard::{key::Named, Key, Modifiers};
use telchar_core::Engine;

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
    /// Apre/chiude il menu "Opzioni" nella barra superiore.
    ToggleOptionsMenu,
    /// per gli scores
    EditSupersede,
    EditScores,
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
    /// Seleziona e inserisce il candidato all'indice dato (tra quelli visibili).
    CompletionSelect(usize),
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

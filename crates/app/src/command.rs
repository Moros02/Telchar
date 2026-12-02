use iced::keyboard::{key::Named, Key, Modifiers};
use telchar_core::Engine;

/// Unica porta per le azioni dell'utente: scorciatoie, toolbar e UI puntano agli stessi comandi.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
#[allow(dead_code)]
pub enum Command {
    Open,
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
}

/// `command == true` richiede Ctrl (Windows/Linux) o Cmd (macOS); `false` ignora i modificatori.
#[derive(Debug, Clone, PartialEq)]
pub struct Shortcut {
    pub key: Key,
    pub command: bool,
}

/// Unico posto dove vivono le scorciatoie.
pub fn default_keybindings() -> Vec<(Shortcut, Command)> {
    vec![
        (
            Shortcut {
                key: Key::Named(Named::F5),
                command: false,
            },
            Command::Build,
        ),
        (
            Shortcut {
                key: Key::Character("s".into()),
                command: true,
            },
            Command::Save,
        ),
        (
            Shortcut {
                key: Key::Character("o".into()),
                command: true,
            },
            Command::Open,
        ),
        (
            Shortcut {
                key: Key::Character("j".into()),
                command: true,
            },
            Command::ForwardSearch,
        ),
    ]
}

pub fn da_tasto(key: &Key, modifiers: Modifiers) -> Option<Command> {
    default_keybindings()
        .into_iter()
        .find(|(s, _)| s.key == *key && (!s.command || modifiers.command()))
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
}

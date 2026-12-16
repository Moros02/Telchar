use super::completion;
use super::stile;
use super::toolbar::strato_menu_comandi;
use super::{ricerca, schede};
use crate::app::{id_scroll_editor, EditorMessage, Message, Telchar};
use crate::command::{self, Command, EditorKeyOutcome};
use crate::editor::metriche;
use crate::editor::sintassi::{self, LatexHighlighter};
use iced::keyboard::{key::Named, Key};
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::text::Wrapping;
use iced::widget::text_editor::{Binding, KeyPress, Status};
use iced::widget::{
    container, mouse_area, responsive, row, scrollable, text, text_editor, Column, Stack,
};
use iced::{Element, Fill, Font, Padding};
use telchar_core::KeybindingMap;

fn comando(c: Command) -> Option<Binding<Message>> {
    Some(Binding::Custom(Message::Command(c)))
}

/// La barra spaziatrice puo' arrivare come `Named::Space` o come carattere `" "`.
fn e_tasto_spazio(key: &Key) -> bool {
    matches!(key, Key::Named(Named::Space))
        || matches!(key, Key::Character(c) if c.as_str() == " ")
}

/// Scorciatoie dell'editor che hanno la precedenza sui binding di iced.
/// - `Ctrl+Spazio` apre il completamento (altrimenti inserirebbe uno spazio).
/// - Con il popup aperto: `Su`/`Giù` scorrono, `Invio`/`Tab` confermano, `Esc` chiude.
/// - Con l'editor a fuoco, `Esc` di iced si limita a toglierlo dal fuoco e l'evento non arriva
///   alla subscription globale: qui lo si accompagna con la chiusura dei menu contestuali.
/// - Quando la finestra modale delle scorciatoie (`modale_keybindings_aperta`) e' chiusa,
///   interroga `command::risolvi_per_editor` sul `KeybindingMap` attivo per instradare le azioni
///   classiche dell'editor (`EditorKeyAction`) o bloccare l'inserimento per i comandi globali.
fn tasto_editor(
    premuto: KeyPress,
    completamento_aperto: bool,
    modale_keybindings_aperta: bool,
    keybinding_map: &KeybindingMap,
) -> Option<Binding<Message>> {
    if premuto.status == Status::Focused {
        // Ctrl+Spazio (non AltGr, che su Windows e' Ctrl+Alt).
        if e_tasto_spazio(&premuto.key)
            && premuto.modifiers.command()
            && !premuto.modifiers.shift()
            && !premuto.modifiers.alt()
        {
            return comando(Command::TriggerCompletion);
        }
        match &premuto.key {
            Key::Named(Named::ArrowDown) if completamento_aperto => {
                return comando(Command::CompletionNext);
            }
            Key::Named(Named::ArrowUp) if completamento_aperto => {
                return comando(Command::CompletionPrev);
            }
            Key::Named(Named::Enter) | Key::Named(Named::Tab) if completamento_aperto => {
                return comando(Command::CompletionAccept);
            }
            Key::Named(Named::Escape) => {
                if completamento_aperto {
                    // Chiude solo il popup: l'editor resta a fuoco.
                    return comando(Command::CloseContextMenu);
                }
                return Some(Binding::Sequence(vec![
                    Binding::Unfocus,
                    Binding::Custom(Message::Command(Command::CloseContextMenu)),
                ]));
            }
            _ => {}
        }

        if !modale_keybindings_aperta {
            match command::risolvi_per_editor(&premuto.key, premuto.modifiers, keybinding_map) {
                EditorKeyOutcome::ExecuteEditor(act) => {
                    return Some(Binding::Custom(Message::Editor(
                        EditorMessage::KeyAction(act),
                    )));
                }
                EditorKeyOutcome::ExecuteGlobal(cmd) => {
                    return comando(cmd);
                }
                EditorKeyOutcome::Passthrough => {}
            }
        }
    }
    Binding::from_key_press(premuto)
}

/// Schede, banner e barra di ricerca stanno sopra l'editor (vedi fondo della funzione).
///
/// Editor con numeri di riga, a-capo automatico e una sola barra di scorrimento
/// sottile. L'editor ha altezza "Shrink" (cresce con il testo) ed e' dentro uno
/// `scrollable` insieme al gutter, cosi' i due scorrono insieme.
///
/// Tutto e' avvolto in un `mouse_area` che traccia il mouse e intercetta il tasto destro:
/// il menu contestuale ("Vai al PDF", "Vai alla definizione") e il popup di completamento sono
/// strati sopra l'editor.
pub fn view(app: &Telchar) -> Element<'_, Message> {
    let completamento_aperto = app.completamento.is_some();
    let modale_keybindings_aperta = app.finestra_keybindings.is_some();
    let tema_editor = app.tema_editor();
    let revisione_hl = sintassi::revisione_highlight();

    let editor_con_gutter = responsive(move |size| {
        let n_righe = app.contenuto.line_count().max(1);
        let colonne = metriche::colonne(size.width, n_righe);

        let testo = app.contenuto.text();
        let righe = metriche::righe_per_linea(&testo, n_righe, colonne);

        let gutter = container(
            text(metriche::testo_gutter(&righe))
                .font(Font::MONOSPACE)
                .color(stile::rgb_to_color(tema_editor.surface.gutter_foreground)),
        )
        .padding(Padding {
            top: metriche::PADDING_EDITOR,
            right: 8.0,
            bottom: metriche::PADDING_EDITOR,
            left: 8.0,
        })
        .width(metriche::larghezza_gutter(n_righe));

        let tema_stile = tema_editor.clone();
        let tema_highlight = tema_editor.clone();
        let kb_map = app.mappa_keybindings();
        let editor = text_editor(&app.contenuto)
            .on_action(|a| Message::Editor(EditorMessage::Action(a)))
            .key_binding(move |premuto| {
                tasto_editor(
                    premuto,
                    completamento_aperto,
                    modale_keybindings_aperta,
                    &kb_map,
                )
            })
            .font(Font::MONOSPACE)
            .padding(metriche::PADDING_EDITOR)
            .wrapping(Wrapping::WordOrGlyph)
            .style(move |t, s| stile::stile_text_editor(t, s, &tema_stile))
            .highlight_with::<LatexHighlighter>(
                (tema_highlight, revisione_hl),
                |span, _theme| span.to_format(),
            );

        let contenuto: Element<'_, Message> = scrollable(
            row![gutter, editor].spacing(metriche::SPAZIO_GUTTER),
        )
        .id(id_scroll_editor())
        .direction(Direction::Vertical(
            Scrollbar::new().width(4.0).scroller_width(4.0),
        ))
        .on_scroll(|v| Message::Editor(EditorMessage::Scrolled(v)))
        .width(Fill)
        .height(Fill)
        .into();

        contenuto
    });

    let base = mouse_area(editor_con_gutter)
        .on_move(|p| Message::Editor(EditorMessage::Moved(p)))
        .on_right_press(Message::Editor(EditorMessage::RightClicked));

    let mut pila = Stack::new().push(base).width(Fill).height(Fill);
    if let Some(stato) = &app.completamento {
        pila = pila.push(completion::strato(app, stato));
    }
    if let Some(posizione) = app.menu_editor {
        let kb_menu = app.mappa_keybindings();
        pila = pila.push(strato_menu_comandi(
            posizione,
            vec![
                ("Vai al PDF", Command::ForwardSearch),
                ("Vai alla definizione", Command::GoToDefinition),
            ],
            &kb_menu,
            Message::Editor(EditorMessage::ChiudiMenu),
        ));
    }

    // Sopra l'area di editing (e quindi senza spostare le coordinate di popup e menu, che sono
    // relative allo `Stack`): schede, banner di modifica esterna, barra di ricerca.
    let mut colonna: Column<'_, Message> = Column::new().width(Fill).height(Fill);
    colonna = colonna.push(schede::barra(app));
    if let Some(conflitto) = app.conflitto_attivo() {
        colonna = colonna.push(schede::banner(conflitto, &app.mappa_keybindings()));
    }
    if app.ricerca.visibile {
        colonna = colonna.push(ricerca::barra(app));
    }
    colonna.push(pila).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::history::EditorKeyAction;
    use iced::keyboard::Modifiers;
    use std::collections::BTreeMap;

    fn mappa_predefinita() -> KeybindingMap {
        KeybindingMap::from_overrides(&BTreeMap::new())
    }

    fn tasto(key: Key, status: Status) -> KeyPress {
        KeyPress {
            key,
            modifiers: Modifiers::default(),
            text: None,
            status,
        }
    }

    fn e_comando(r: Option<Binding<Message>>, atteso: Command) -> bool {
        matches!(r, Some(Binding::Custom(Message::Command(c))) if c == atteso)
    }

    #[test]
    fn esc_con_editor_a_fuoco_toglie_il_fuoco_e_chiude_i_menu() {
        let map = mappa_predefinita();
        let r = tasto_editor(
            tasto(Key::Named(Named::Escape), Status::Focused),
            false,
            false,
            &map,
        );
        match r {
            Some(Binding::Sequence(v)) => {
                assert_eq!(v.len(), 2);
                assert!(matches!(v[0], Binding::Unfocus));
                assert!(matches!(
                    v[1],
                    Binding::Custom(Message::Command(Command::CloseContextMenu))
                ));
            }
            _ => panic!("atteso Binding::Sequence"),
        }
    }

    #[test]
    fn esc_con_popup_aperto_chiude_solo_il_popup() {
        let map = mappa_predefinita();
        let r = tasto_editor(
            tasto(Key::Named(Named::Escape), Status::Focused),
            true,
            false,
            &map,
        );
        assert!(e_comando(r, Command::CloseContextMenu));
    }

    #[test]
    fn esc_senza_fuoco_non_e_gestito_dall_editor() {
        let map = mappa_predefinita();
        assert!(tasto_editor(
            tasto(Key::Named(Named::Escape), Status::Active),
            false,
            false,
            &map
        )
        .is_none());
    }

    #[test]
    fn un_carattere_si_inserisce_come_prima() {
        let map = mappa_predefinita();
        let premuto = KeyPress {
            key: Key::Character("a".into()),
            modifiers: Modifiers::default(),
            text: Some("a".into()),
            status: Status::Focused,
        };
        assert!(matches!(
            tasto_editor(premuto, false, false, &map),
            Some(Binding::Insert('a'))
        ));
    }

    #[test]
    fn frecce_e_invio_navigano_il_popup() {
        let map = mappa_predefinita();
        let f = |k: Named| {
            tasto_editor(
                tasto(Key::Named(k), Status::Focused),
                true,
                false,
                &map,
            )
        };
        assert!(e_comando(f(Named::ArrowDown), Command::CompletionNext));
        assert!(e_comando(f(Named::ArrowUp), Command::CompletionPrev));
        assert!(e_comando(f(Named::Enter), Command::CompletionAccept));
        assert!(e_comando(f(Named::Tab), Command::CompletionAccept));
    }

    #[test]
    fn senza_popup_invio_e_frecce_restano_di_iced() {
        let map = mappa_predefinita();
        let invio = tasto_editor(
            tasto(Key::Named(Named::Enter), Status::Focused),
            false,
            false,
            &map,
        );
        assert!(matches!(invio, Some(Binding::Enter)));
        let giu = tasto_editor(
            tasto(Key::Named(Named::ArrowDown), Status::Focused),
            false,
            false,
            &map,
        );
        assert!(!e_comando(giu, Command::CompletionNext));
    }

    #[test]
    fn ctrl_spazio_come_carattere_e_ctrl_alt_spazio() {
        let map = mappa_predefinita();
        let carattere = KeyPress {
            key: Key::Character(" ".into()),
            modifiers: Modifiers::COMMAND,
            text: Some(" ".into()),
            status: Status::Focused,
        };
        assert!(e_comando(
            tasto_editor(carattere, false, false, &map),
            Command::TriggerCompletion
        ));
        let altgr = KeyPress {
            key: Key::Named(Named::Space),
            modifiers: Modifiers::COMMAND | Modifiers::ALT,
            text: Some(" ".into()),
            status: Status::Focused,
        };
        assert!(!e_comando(
            tasto_editor(altgr, false, false, &map),
            Command::TriggerCompletion
        ));
    }

    #[test]
    fn ctrl_spazio_apre_il_completamento() {
        let map = mappa_predefinita();
        let premuto = KeyPress {
            key: Key::Named(Named::Space),
            modifiers: Modifiers::COMMAND,
            text: Some(" ".into()),
            status: Status::Focused,
        };
        assert!(e_comando(
            tasto_editor(premuto, false, false, &map),
            Command::TriggerCompletion
        ));
    }

    #[test]
    fn scorciatoie_editor_e_comandi_globali_risolti_dinamicamente() {
        let map = mappa_predefinita();
        let ctrl_z = KeyPress {
            key: Key::Character("z".into()),
            modifiers: Modifiers::COMMAND,
            text: None,
            status: Status::Focused,
        };
        assert!(matches!(
            tasto_editor(ctrl_z.clone(), false, false, &map),
            Some(Binding::Custom(Message::Editor(
                EditorMessage::KeyAction(EditorKeyAction::Undo)
            )))
        ));

        // Con la modale keybindings aperta non intercetta nel text_editor
        assert!(!matches!(
            tasto_editor(ctrl_z, false, true, &map),
            Some(Binding::Custom(Message::Editor(
                EditorMessage::KeyAction(EditorKeyAction::Undo)
            )))
        ));

        // Comando globale (Ctrl+S): viene consumato con sequence vuota per evitare inserimenti
        let ctrl_s = KeyPress {
            key: Key::Character("s".into()),
            modifiers: Modifiers::COMMAND,
            text: None,
            status: Status::Focused,
        };
        assert!(e_comando(
            tasto_editor(ctrl_s, false, false, &map),
            Command::Save
        ));
    }
}

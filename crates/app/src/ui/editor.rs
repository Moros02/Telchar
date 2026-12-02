use super::toolbar::strato_menu;
use crate::app::{id_scroll_editor, EditorMessage, Message, Telchar};
use crate::command::Command;
use crate::editor::metriche;
use iced::keyboard::{key::Named, Key};
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::text::Wrapping;
use iced::widget::text_editor::{Binding, KeyPress, Status};
use iced::widget::{container, mouse_area, responsive, row, scrollable, text, text_editor, Stack};
use iced::{Color, Element, Fill, Font, Padding};

/// Con l'editor a fuoco, `Esc` di iced si limita a toglierlo dal fuoco e l'evento non arriva
/// alla subscription globale: qui lo si accompagna con la chiusura dei menu contestuali.
fn tasto_editor(premuto: KeyPress) -> Option<Binding<Message>> {
    if premuto.status == Status::Focused && premuto.key == Key::Named(Named::Escape) {
        return Some(Binding::Sequence(vec![
            Binding::Unfocus,
            Binding::Custom(Message::Command(Command::CloseContextMenu)),
        ]));
    }
    Binding::from_key_press(premuto)
}

/// Editor con numeri di riga, a-capo automatico e una sola barra di scorrimento
/// sottile. L'editor ha altezza "Shrink" (cresce con il testo) ed e' dentro uno
/// `scrollable` insieme al gutter, cosi' i due scorrono insieme.
///
/// Tutto e' avvolto in un `mouse_area` che traccia il mouse e intercetta il tasto destro:
/// il menu contestuale ("Vai al PDF") e' uno strato sopra l'editor, alle coordinate del clic.
pub fn view(app: &Telchar) -> Element<'_, Message> {
    let editor_con_gutter = responsive(move |size| {
        let n_righe = app.contenuto.line_count().max(1);
        let colonne = metriche::colonne(size.width, n_righe);

        let testo = app.contenuto.text();
        let righe = metriche::righe_per_linea(&testo, n_righe, colonne);

        let gutter = container(
            text(metriche::testo_gutter(&righe))
                .font(Font::MONOSPACE)
                .color(Color::from_rgb(0.45, 0.48, 0.52)),
        )
        .padding(Padding {
            top: metriche::PADDING_EDITOR,
            right: 8.0,
            bottom: metriche::PADDING_EDITOR,
            left: 8.0,
        })
        .width(metriche::larghezza_gutter(n_righe));

        let editor = text_editor(&app.contenuto)
            .on_action(|a| Message::Editor(EditorMessage::Action(a)))
            .key_binding(tasto_editor)
            .font(Font::MONOSPACE)
            .padding(metriche::PADDING_EDITOR)
            .wrapping(Wrapping::WordOrGlyph)
            .highlight("tex", iced::highlighter::Theme::SolarizedDark);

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
    if let Some(posizione) = app.menu_editor {
        pila = pila.push(strato_menu(
            posizione,
            "Vai al PDF",
            Message::Command(Command::ForwardSearch),
            Message::Editor(EditorMessage::ChiudiMenu),
        ));
    }
    pila.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::Modifiers;

    fn tasto(key: Key, status: Status) -> KeyPress {
        KeyPress {
            key,
            modifiers: Modifiers::default(),
            text: None,
            status,
        }
    }

    #[test]
    fn esc_con_editor_a_fuoco_toglie_il_fuoco_e_chiude_i_menu() {
        let r = tasto_editor(tasto(Key::Named(Named::Escape), Status::Focused));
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
    fn esc_senza_fuoco_non_e_gestito_dall_editor() {
        assert!(tasto_editor(tasto(Key::Named(Named::Escape), Status::Active)).is_none());
    }

    #[test]
    fn un_carattere_si_inserisce_come_prima() {
        let premuto = KeyPress {
            key: Key::Character("a".into()),
            modifiers: Modifiers::default(),
            text: Some("a".into()),
            status: Status::Focused,
        };
        assert!(matches!(tasto_editor(premuto), Some(Binding::Insert('a'))));
    }
}

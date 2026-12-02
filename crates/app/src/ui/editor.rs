use crate::app::{id_scroll_editor, EditorMessage, Message, Telchar};
use crate::editor::metriche;
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::text::Wrapping;
use iced::widget::{container, responsive, row, scrollable, text, text_editor};
use iced::{Color, Element, Fill, Font, Padding};

/// Editor con numeri di riga, a-capo automatico e una sola barra di scorrimento
/// sottile. L'editor ha altezza "Shrink" (cresce con il testo) ed e' dentro uno
/// `scrollable` insieme al gutter, cosi' i due scorrono insieme.
pub fn view(app: &Telchar) -> Element<'_, Message> {
    responsive(move |size| {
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
    })
    .into()
}

use super::stile;
use crate::app::{EditorMessage, Message, Telchar};
use iced::widget::{button, column, container, scrollable, text, text_editor, Column};
use iced::{Color, Element, Fill, Font};
use telchar_core::Severity;

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let mut pannello: Column<'_, Message> = Column::new().spacing(6).height(Fill);

    // Elenco errori/avvisi cliccabili (solo se ce ne sono). Un clic apre il file
    // (in una scheda) alla riga giusta, anche se non e' il file attivo.
    if !app.diagnostics.is_empty() {
        let voci: Vec<Element<'_, Message>> = app
            .diagnostics
            .iter()
            .map(|d| {
                let (tipo, colore) = match (d.severity, d.source.is_spelling()) {
                    (_, true) => ("Ortografia", Color::from_rgb(0.62, 0.82, 1.0)),
                    (Severity::Error, _) => ("Errore", Color::from_rgb(1.0, 0.52, 0.52)),
                    (Severity::Warning, _) => ("Avviso", Color::from_rgb(1.0, 0.84, 0.45)),
                };
                let posizione = match &d.file {
                    Some(f) => format!("{}:{}", app.percorso_relativo(f), d.line),
                    None => format!("riga {}", d.line),
                };
                button(
                    text(format!("{tipo} ({posizione}): {}", d.message))
                        .size(12)
                        .color(colore),
                )
                .style(button::text)
                .padding([2, 6])
                .on_press(Message::Command(app.comando_per_diagnostica(d)))
                .into()
            })
            .collect();

        pannello = pannello.push(scrollable(column(voci).width(Fill)).height(84).width(Fill));
    }

    // Log selezionabile e copiabile, ma non modificabile.
    pannello = pannello.push(
        text_editor(&app.log_content)
            .font(Font::MONOSPACE)
            .height(Fill)
            .style(stile::stile_terminale)
            .on_action(|a| Message::Editor(EditorMessage::LogAction(a))),
    );

    container(pannello)
        .width(Fill)
        .height(Fill)
        .padding(8)
        .style(stile::contenitore_slate)
        .into()
}

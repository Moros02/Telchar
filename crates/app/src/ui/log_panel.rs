use crate::app::{EditorMessage, Message, Telchar};
use crate::command::Command;
use iced::widget::{button, column, container, scrollable, text, text_editor, Column};
use iced::{Element, Fill};
use telchar_core::Severity;

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let mut pannello: Column<'_, Message> = Column::new().spacing(6);

    // Elenco errori/avvisi cliccabili (solo se ce ne sono).
    if !app.diagnostics.is_empty() {
        let voci: Vec<Element<'_, Message>> = app
            .diagnostics
            .iter()
            .map(|d| {
                let tipo = match d.severity {
                    Severity::Error => "Errore",
                    Severity::Warning => "Avviso",
                };
                let posizione = match &d.file {
                    Some(f) => format!("{f}:{}", d.line),
                    None => format!("riga {}", d.line),
                };
                let voce = button(text(format!("{tipo} ({posizione}): {}", d.message)).size(12))
                    .style(button::text)
                    .padding([2, 6]);

                // Gli errori in file inclusi (\input) non si possono raggiungere nell'editor.
                let voce = if app.riga_nel_file_corrente(d) {
                    voce.on_press(Message::Command(Command::GoToLine(d.line)))
                } else {
                    voce
                };
                voce.into()
            })
            .collect();

        pannello = pannello.push(scrollable(column(voci).width(Fill)).height(90).width(Fill));
    }

    // Log selezionabile e copiabile, ma non modificabile (vedi EditorMessage::LogAction).
    pannello = pannello.push(
        text_editor(&app.log_content)
            .height(140)
            .on_action(|a| Message::Editor(EditorMessage::LogAction(a))),
    );

    container(pannello)
        .width(Fill)
        .padding(4)
        .style(container::bordered_box)
        .into()
}

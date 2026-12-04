//! Pannello laterale con l'albero dei simboli del documento (Outline, da texlab).
//! Un clic su una voce emette `Command::GoToLine(riga)`.

use super::stile;
use crate::app::{Message, Telchar};
use crate::command::Command;
use iced::widget::{button, column, container, scrollable, text};
use iced::{Element, Fill, Padding};
use telchar_core::{flatten_outline, SymbolKind};

const RIENTRO_PX: f32 = 12.0;

/// Segno che precede il nome, per distinguere sezioni, label e ambienti.
fn marcatore(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Part
        | SymbolKind::Chapter
        | SymbolKind::Section
        | SymbolKind::SubSection
        | SymbolKind::SubSubSection
        | SymbolKind::Paragraph => "§ ",
        SymbolKind::Label => "# ",
        SymbolKind::Environment => "> ",
        SymbolKind::Other => "- ",
    }
}

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let righe = flatten_outline(&app.outline);

    let contenuto: Element<'_, Message> = if righe.is_empty() {
        text("Nessun simbolo")
            .size(12)
            .color(stile::TESTO_ATTENUATO)
            .into()
    } else {
        let voci: Vec<Element<'_, Message>> = righe
            .into_iter()
            .map(|(profondita, simbolo)| {
                button(
                    text(format!("{}{}", marcatore(simbolo.kind), simbolo.name))
                        .size(12)
                        .color(stile::TESTO_CHIARO),
                )
                .style(button::text)
                .padding(Padding {
                    top: 3.0,
                    right: 6.0,
                    bottom: 3.0,
                    left: 6.0 + profondita as f32 * RIENTRO_PX,
                })
                .width(Fill)
                .on_press(Message::Command(Command::GoToLine(simbolo.line)))
                .into()
            })
            .collect();
        scrollable(column(voci).width(Fill)).height(Fill).into()
    };

    container(
        column![
            text("Outline").size(13).color(stile::TESTO_CHIARO),
            contenuto
        ]
        .spacing(8),
    )
    .padding(10)
    .width(Fill)
    .height(Fill)
    .style(stile::contenitore_slate)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marcatori_per_tipo() {
        assert_eq!(marcatore(SymbolKind::Section), "§ ");
        assert_eq!(marcatore(SymbolKind::Chapter), "§ ");
        assert_eq!(marcatore(SymbolKind::Label), "# ");
        assert_eq!(marcatore(SymbolKind::Environment), "> ");
        assert_eq!(marcatore(SymbolKind::Other), "- ");
    }
}
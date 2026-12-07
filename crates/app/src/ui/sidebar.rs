//! Barra laterale: commuta tra Outline e File del progetto.

use super::{outline, progetto, stile};
use crate::app::{Message, PannelloLaterale, Telchar};
use crate::command::Command;
use iced::widget::{button, column, container, row, text};
use iced::{Element, Fill, Theme};

fn scheda(
    etichetta: &'static str,
    attiva: bool,
    comando: Command,
) -> Element<'static, Message> {
    let stile_bottone: fn(&Theme, button::Status) -> button::Style = if attiva {
        button::primary
    } else {
        button::secondary
    };
    button(text(etichetta).size(12))
        .padding([3, 10])
        .style(stile_bottone)
        .on_press(Message::Command(comando))
        .into()
}

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let intestazione = container(
        row![
            scheda(
                "Outline",
                app.pannello == PannelloLaterale::Outline,
                Command::ShowOutlinePanel
            ),
            scheda(
                "File",
                app.pannello == PannelloLaterale::File,
                Command::ShowFilesPanel
            ),
        ]
        .spacing(4),
    )
    .width(Fill)
    .padding([6, 10])
    .style(stile::contenitore_slate);

    let corpo = match app.pannello {
        PannelloLaterale::Outline => outline::view(app),
        PannelloLaterale::File => progetto::view(app),
    };
    column![intestazione, corpo].width(Fill).height(Fill).into()
}

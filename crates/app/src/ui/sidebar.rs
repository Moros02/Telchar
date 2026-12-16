//! Barra laterale: commuta tra Outline e File del progetto.

use super::toolbar::con_tooltip;
use super::{outline, progetto, stile};
use crate::app::{Message, PannelloLaterale, Telchar};
use crate::command::{self, Command};
use iced::widget::{button, column, container, row, text, tooltip};
use iced::{Element, Fill, Theme};
use telchar_core::KeybindingMap;

fn scheda(
    etichetta: &'static str,
    descrizione_tooltip: &'static str,
    attiva: bool,
    comando: Command,
    keybindings: &KeybindingMap,
) -> Element<'static, Message> {
    let stile_bottone: fn(&Theme, button::Status) -> button::Style = if attiva {
        button::primary
    } else {
        button::secondary
    };
    let testo_tip = command::etichetta_con_scorciatoia(descrizione_tooltip, &comando, keybindings);
    let btn = button(text(etichetta).size(12))
        .padding([3, 10])
        .style(stile_bottone)
        .on_press(Message::Command(comando));
    con_tooltip(btn, testo_tip, tooltip::Position::Bottom)
}

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let kb_map = app.mappa_keybindings();
    let intestazione = container(
        row![
            scheda(
                "Outline",
                "Mostra struttura documento (Outline)",
                app.pannello == PannelloLaterale::Outline,
                Command::ShowOutlinePanel,
                &kb_map,
            ),
            scheda(
                "File",
                "Mostra file del progetto",
                app.pannello == PannelloLaterale::File,
                Command::ShowFilesPanel,
                &kb_map,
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

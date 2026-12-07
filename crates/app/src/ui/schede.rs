//! Barra a schede sopra l'editor e banner "file modificato su disco".

use super::stile;
use crate::app::{Conflitto, Message, Telchar};
use crate::command::Command;
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::{button, container, horizontal_space, row, scrollable, text, Row};
use iced::{Alignment, Element, Fill};

/// Una scheda per buffer aperto: nome (con `*` se modificato) e pulsante di chiusura.
pub fn barra(app: &Telchar) -> Element<'_, Message> {
    let mut schede: Row<'_, Message> = Row::new().spacing(3).align_y(Alignment::Center);
    for i in 0..app.schede.len() {
        let (nome, modificata) = app.etichetta_scheda(i);
        let attiva = i == app.scheda_attiva;
        let etichetta = if modificata { format!("{nome} *") } else { nome };

        let titolo = button(text(etichetta).size(12))
            .padding([3, 8])
            .style(move |t, s| stile::bottone_scheda(t, s, attiva))
            .on_press(Message::Command(Command::SwitchTab(i)));
        let chiudi = button(text("x").size(11))
            .padding([3, 6])
            .style(move |t, s| stile::bottone_scheda(t, s, attiva))
            .on_press(Message::Command(Command::CloseTab(i)));

        schede = schede.push(
            container(row![titolo, chiudi].align_y(Alignment::Center))
                .style(move |t| stile::contenitore_scheda(t, attiva)),
        );
    }

    container(
        scrollable(schede).direction(Direction::Horizontal(
            Scrollbar::new().width(3.0).scroller_width(3.0),
        )),
    )
    .width(Fill)
    .padding([3, 6])
    .style(stile::contenitore_slate)
    .into()
}

/// Banner non bloccante: il file e' cambiato su disco ma il buffer ha modifiche non salvate.
pub fn banner(conflitto: &Conflitto) -> Element<'_, Message> {
    let nome = conflitto
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    container(
        row![
            text(format!(
                "«{nome}» e' stato modificato su disco, ma hai modifiche non salvate."
            ))
            .size(12),
            horizontal_space(),
            button(text("Ricarica").size(12))
                .padding([3, 10])
                .style(stile::bottone_barra)
                .on_press(Message::Command(Command::ReloadExternal)),
            button(text("Ignora").size(12))
                .padding([3, 10])
                .style(stile::bottone_barra)
                .on_press(Message::Command(Command::IgnoreExternal)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding([4, 10])
    .style(stile::banner)
    .into()
}

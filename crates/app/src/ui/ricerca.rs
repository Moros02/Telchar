//! Barra Find & Replace (case-sensitive) sopra l'editor.

use super::stile;
use super::toolbar::con_tooltip;
use crate::app::{EditorMessage, Message, Telchar};
use crate::command::{self, Command};
use iced::widget::{button, column, container, horizontal_space, row, text, text_input, tooltip};
use iced::{Alignment, Element, Fill};
use telchar_core::KeybindingMap;

pub fn id_cerca() -> text_input::Id {
    text_input::Id::new("cerca")
}

fn bottone(etichetta: &'static str, comando: Command) -> Element<'static, Message> {
    button(text(etichetta).size(12))
        .padding([3, 10])
        .style(stile::bottone_barra)
        .on_press(Message::Command(comando))
        .into()
}

fn bottone_con_tooltip(
    etichetta: &'static str,
    descrizione_tooltip: &'static str,
    comando: Command,
    keybindings: &KeybindingMap,
) -> Element<'static, Message> {
    let testo_tip = command::etichetta_con_scorciatoia(descrizione_tooltip, &comando, keybindings);
    con_tooltip(
        bottone(etichetta, comando),
        testo_tip,
        tooltip::Position::Bottom,
    )
}

pub fn barra(app: &Telchar) -> Element<'_, Message> {
    let r = &app.ricerca;
    let kb_map = app.mappa_keybindings();

    let conteggio = match (&r.messaggio, r.query.is_empty()) {
        (Some(m), _) => m.clone(),
        (None, true) => "maiuscole/minuscole distinte".to_string(),
        (None, false) => match r.totale {
            0 => "0 risultati".to_string(),
            1 => "1 risultato".to_string(),
            n => format!("{n} risultati"),
        },
    };

    let cerca = row![
        text_input("Cerca", &r.query)
            .id(id_cerca())
            .on_input(|s| Message::Editor(EditorMessage::FindQuery(s)))
            .on_submit(Message::Command(Command::FindNext))
            .size(13)
            .padding(4)
            .width(260),
        bottone_con_tooltip("Prec.", "Risultato precedente", Command::FindPrev, &kb_map),
        bottone_con_tooltip("Succ.", "Risultato successivo", Command::FindNext, &kb_map),
        text(conteggio)
            .size(12)
            .color(stile::TESTO_ATTENUATO),
        horizontal_space(),
        bottone_con_tooltip("Chiudi", "Chiudi barra di ricerca", Command::CloseFind, &kb_map),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut pannello = column![cerca].spacing(4);
    if r.sostituisci {
        pannello = pannello.push(
            row![
                text_input("Sostituisci con", &r.rimpiazzo)
                    .on_input(|s| Message::Editor(EditorMessage::ReplaceText(s)))
                    .on_submit(Message::Command(Command::ReplaceOne))
                    .size(13)
                    .padding(4)
                    .width(260),
                bottone("Sostituisci", Command::ReplaceOne),
                bottone("Sostituisci tutto", Command::ReplaceAll),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }

    container(pannello)
        .width(Fill)
        .padding([6, 10])
        .style(stile::barra_ricerca)
        .into()
}

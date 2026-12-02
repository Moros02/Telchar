use crate::app::{Message, Telchar};
use crate::command::Command;
use iced::widget::{button, horizontal_space, pick_list, row, text};
use iced::{Alignment, Element};
use telchar_core::{Engine, Preset};

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let in_corso = app.in_compilazione();

    let btn_compila = if in_corso {
        button("Compilazione...").padding([6, 12])
    } else {
        button("Compila (F5)")
            .padding([6, 12])
            .on_press(Message::Command(Command::Build))
    };

    let btn_annulla = button("Annulla")
        .padding([6, 12])
        .on_press_maybe(in_corso.then_some(Message::Command(Command::CancelBuild)));

    let selettore_profilo = pick_list(Preset::ALL, Some(app.profilo), |p: Preset| {
        Message::Command(Command::SelectProfile(p.name().to_string()))
    });

    let selettore_motore = pick_list(Engine::ALL, Some(app.motore), |e: Engine| {
        Message::Command(Command::SelectEngine(e))
    });

    let testo_stato = if app.modificato {
        format!("{} *", app.stato)
    } else {
        app.stato.clone()
    };

    row![
        button("Apri (Ctrl+O)")
            .padding([6, 12])
            .on_press(Message::Command(Command::Open)),
        button("Salva (Ctrl+S)")
            .padding([6, 12])
            .on_press(Message::Command(Command::Save)),
        btn_compila,
        btn_annulla,
        selettore_profilo,
        selettore_motore,
        horizontal_space(),
        text(testo_stato).size(13),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

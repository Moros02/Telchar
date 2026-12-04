use crate::app::{Message, Telchar};
use crate::command::Command;
use iced::widget::{
    button, column, container, horizontal_space, mouse_area, pick_list, row, text,
};
use iced::{Alignment, Element, Fill, Padding, Point};
use telchar_core::{Engine, Preset};

/// Padding che porta l'angolo in alto a sinistra di un elemento nel punto `p`
/// (coordinate relative al contenitore). Le coordinate negative si portano a zero.
pub(super) fn padding_menu(p: Point) -> Padding {
    Padding {
        top: p.y.max(0.0),
        right: 0.0,
        bottom: 0.0,
        left: p.x.max(0.0),
    }
}

/// Strato per `Stack` con un menu contestuale a piu' voci nel punto `posizione`.
/// Un clic sinistro fuori dalle voci emette `chiudi`; un clic su una voce emette la sua azione.
/// Condiviso dai menu dell'editor e del viewer PDF.
pub(super) fn strato_menu_voci<'a>(
    posizione: Point,
    voci: Vec<(&'a str, Message)>,
    chiudi: Message,
) -> Element<'a, Message> {
    let bottoni: Vec<Element<'a, Message>> = voci
        .into_iter()
        .map(|(etichetta, azione)| {
            button(text(etichetta).size(13))
                .padding([4, 12])
                .style(button::text)
                .on_press(azione)
                .into()
        })
        .collect();
    let menu = container(column(bottoni)).style(container::bordered_box);
    let strato = container(menu)
        .padding(padding_menu(posizione))
        .width(Fill)
        .height(Fill);
    mouse_area(strato).on_press(chiudi).into()
}

/// Menu contestuale a voce singola.
pub(super) fn strato_menu<'a>(
    posizione: Point,
    etichetta: &'a str,
    azione: Message,
    chiudi: Message,
) -> Element<'a, Message> {
    strato_menu_voci(posizione, vec![(etichetta, azione)], chiudi)
}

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

    let btn_vai_al_pdf = button("Vai al PDF (Ctrl+J)")
        .padding([6, 12])
        .on_press(Message::Command(Command::ForwardSearch));

    let btn_definizione = button("Definizione (F12)")
        .padding([6, 12])
        .on_press(Message::Command(Command::GoToDefinition));

    let btn_outline = button(if app.mostra_outline {
        "Outline: sì"
    } else {
        "Outline: no"
    })
    .padding([6, 12])
    .on_press(Message::Command(Command::ToggleOutline));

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
        btn_vai_al_pdf,
        btn_definizione,
        btn_outline,
        selettore_profilo,
        selettore_motore,
        horizontal_space(),
        text(app.lsp_stato.clone()).size(13),
        text(testo_stato).size(13),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padding_posiziona_l_angolo_nel_punto() {
        assert_eq!(
            padding_menu(Point::new(10.0, 20.0)),
            Padding {
                top: 20.0,
                right: 0.0,
                bottom: 0.0,
                left: 10.0
            }
        );
    }

    #[test]
    fn padding_porta_a_zero_le_coordinate_negative() {
        assert_eq!(
            padding_menu(Point::new(-5.0, -1.0)),
            Padding {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0
            }
        );
    }
}

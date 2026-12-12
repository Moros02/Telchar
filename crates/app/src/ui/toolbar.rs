use super::stile;
use crate::app::{Message, Telchar};
use crate::command::Command;
use iced::widget::{
    button, column, container, horizontal_space, mouse_area, pick_list, row, text,
};
use iced::{Alignment, Element, Fill, Length, Padding, Point};
use telchar_core::Engine;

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

/// Fascia superiore (`barra_navigazione_comandi`: 30 px, #34454C).
pub fn barra_navigazione(app: &Telchar) -> Element<'_, Message> {
    let testo_stato = if app.modificato {
        format!("{} *", app.stato)
    } else {
        app.stato.clone()
    };

    let contenuto = row![
        text("Telchar").size(13).color(stile::TESTO_CHIARO),
        button(text("Apri").size(12))
            .padding([2, 8])
            .style(button::text)
            .on_press(Message::Command(Command::Open)),
        button(text("Salva").size(12))
            .padding([2, 8])
            .style(button::text)
            .on_press(Message::Command(Command::Save)),
        button(text("Compila").size(12))
            .padding([2, 8])
            .style(button::text)
            .on_press(Message::Command(Command::Build)),
        button(text("Outline").size(12))
            .padding([2, 8])
            .style(button::text)
            .on_press(Message::Command(Command::ToggleOutline)),
        button(text("Opzioni").size(12))
            .padding([2, 8])
            .style(button::text)
            .on_press(Message::Command(Command::ToggleMenuOpzioni)),
        horizontal_space(),
        text(app.lsp_stato.clone())
            .size(12)
            .color(stile::TESTO_ATTENUATO),
        text(testo_stato).size(12).color(stile::TESTO_CHIARO),
    ]
    .spacing(10)
    .padding([0, 12])
    .align_y(Alignment::Center);

    container(contenuto)
        .width(Fill)
        .height(Length::Fixed(30.0))
        .align_y(Alignment::Center)
        .style(stile::contenitore_slate)
        .into()
}

/// Seconda fascia (`Pulsanti_rapidi`: 50 px, #34454C).
pub fn pulsanti_rapidi(app: &Telchar) -> Element<'_, Message> {
    let in_corso = app.in_compilazione();

    let btn_compila = if in_corso {
        button(text("Compilazione...").size(13))
            .padding([6, 12])
            .style(stile::bottone_barra)
    } else {
        button(text("Compila (F5)").size(13))
            .padding([6, 12])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::Build))
    };

    let btn_annulla = button(text("Annulla").size(13))
        .padding([6, 12])
        .style(stile::bottone_barra)
        .on_press_maybe(in_corso.then_some(Message::Command(Command::CancelBuild)));

    let btn_vai_al_pdf = button(text("Vai al PDF (Ctrl+J)").size(13))
        .padding([6, 12])
        .style(stile::bottone_barra)
        .on_press(Message::Command(Command::ForwardSearch));

    let btn_definizione = button(text("Definizione (F12)").size(13))
        .padding([6, 12])
        .style(stile::bottone_barra)
        .on_press(Message::Command(Command::GoToDefinition));

    let btn_cerca = button(text("Cerca (Ctrl+F)").size(13))
        .padding([6, 12])
        .style(stile::bottone_barra)
        .on_press(Message::Command(Command::OpenFind));

    let btn_outline = button(
        text(if app.mostra_outline {
            "Outline: sì"
        } else {
            "Outline: no"
        })
        .size(13),
    )
    .padding([6, 12])
    .style(stile::bottone_barra)
    .on_press(Message::Command(Command::ToggleOutline));

    let selettore_profilo = pick_list(
        app.impostazioni.profile_names(),
        Some(app.profilo.clone()),
        |nome: String| Message::Command(Command::SelectProfile(nome)),
    )
    .text_size(13);

    let selettore_motore = pick_list(Engine::ALL, Some(app.motore), |e: Engine| {
        Message::Command(Command::SelectEngine(e))
    })
    .text_size(13);

    let contenuto = row![
        button(text("Apri (Ctrl+O)").size(13))
            .padding([6, 12])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::Open)),
        button(text("Salva (Ctrl+S)").size(13))
            .padding([6, 12])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::Save)),
        btn_compila,
        btn_annulla,
        btn_vai_al_pdf,
        btn_definizione,
        btn_cerca,
        btn_outline,
        horizontal_space(),
        selettore_profilo,
        selettore_motore,
    ]
    .spacing(8)
    .padding([0, 12])
    .align_y(Alignment::Center);

    container(contenuto)
        .width(Fill)
        .height(Length::Fixed(50.0))
        .align_y(Alignment::Center)
        .style(stile::contenitore_slate)
        .into()
}
/// Menu classico a discesa sotto la voce "Opzioni" nella barra superiore.
pub fn menu_opzioni_classico(lock_scores: bool) -> Element<'static, Message> {
    let voce_supersede = button(text("Modifica comandi prioritari (supersede.tcwl)").size(12))
        .padding([6, 12])
        .width(Fill)
        .style(button::text)
        .on_press(Message::Command(Command::EditSupersede));

    let voce_scores = button(text("Modifica punteggi (scores.tcwl)").size(12))
        .padding([6, 12])
        .width(Fill)
        .style(button::text)
        .on_press(Message::Command(Command::EditScores));

    let etichetta_blocco = if lock_scores {
        "Sblocca aggiornamento pesi (bloccato)"
    } else {
        "Blocca aggiornamento pesi"
    };
    let voce_blocco_pesi = button(text(etichetta_blocco).size(12))
        .padding([6, 12])
        .width(Fill)
        .style(button::text)
        .on_press(Message::Command(Command::ToggleLockScores));

    let voce_nuovo_tcwl = button(text("Nuovo dizionario .tcwl (senza pesi)...").size(12))
        .padding([6, 12])
        .width(Fill)
        .style(button::text)
        .on_press(Message::Command(Command::NewUserTcwl));

    let voce_importa = button(text("Importa preset utente (sovrascrive)...").size(12))
        .padding([6, 12])
        .width(Fill)
        .style(button::text)
        .on_press(Message::Command(Command::ImportUserCwl));

    let voce_esporta_tcwl = button(text("Esporta preset utente (.tcwl)...").size(12))
        .padding([6, 12])
        .width(Fill)
        .style(button::text)
        .on_press(Message::Command(Command::ExportUserCwl));

    let voce_esporta_cwl = button(text("Esporta preset utente (.cwl TeXstudio)...").size(12))
        .padding([6, 12])
        .width(Fill)
        .style(button::text)
        .on_press(Message::Command(Command::ExportUserCwlAsCwl));

    let tendina = container(
        column![
            voce_supersede,
            voce_scores,
            voce_blocco_pesi,
            voce_nuovo_tcwl,
            voce_importa,
            voce_esporta_tcwl,
            voce_esporta_cwl,
        ]
        .spacing(2)
        .width(Length::Fixed(330.0)),
    )
    .padding(4)
    .style(container::bordered_box);

    container(tendina)
        .padding(padding_menu(Point::new(265.0, 30.0)))
        .width(Fill)
        .height(Fill)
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
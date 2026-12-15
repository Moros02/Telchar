use super::finestra::{finestra_flottante, FinestraId};
use super::stile;
use crate::app::{AvvisoSovrascritturaTema, Message, SchedaInferiore, Telchar};
use crate::command::Command;
use iced::widget::{
    button, checkbox, column, container, horizontal_space, mouse_area, pick_list, row, text,
    Column, Row, Space, Stack,
};
use iced::{Alignment, Background, Color, Element, Fill, Length, Padding, Point, Size};
use telchar_core::{EditorTheme, Engine};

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
        button(text("Visualizza").size(12))
            .padding([2, 8])
            .style(button::text)
            .on_press(Message::Command(Command::ToggleMenuVisualizza)),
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

fn voce_menu_standard<'a>(etichetta: &'a str, comando: Command) -> Element<'a, Message> {
    let btn = button(text(etichetta).size(12))
        .padding([6, 12])
        .width(Fill)
        .style(|t, s| stile::bottone_voce_menu(t, s, false))
        .on_press(Message::Command(comando));

    mouse_area(btn)
        .on_enter(Message::HoverMenuTemi(false))
        .into()
}

fn separatore_menu() -> Element<'static, Message> {
    container(Space::new(Fill, Length::Fixed(1.0)))
        .width(Fill)
        .height(Length::Fixed(1.0))
        .style(|_t| container::Style {
            background: Some(Background::Color(stile::BORDO_SEPARATORE)),
            ..container::Style::default()
        })
        .into()
}

fn voce_menu_visualizza(
    etichetta: &'static str,
    attivo: bool,
    comando: Command,
) -> Element<'static, Message> {
    button(text(etichetta).size(12))
        .padding([6, 12])
        .width(Fill)
        .style(move |t, s| stile::bottone_voce_menu(t, s, attivo))
        .on_press(Message::Command(comando))
        .into()
}

/// Menu classico a discesa sotto la voce "Visualizza" nella barra superiore.
pub fn menu_visualizza_classico(
    pannello_inferiore_aperto: bool,
    scheda_inferiore: SchedaInferiore,
    mostra_warning_sintassi: bool,
    mostra_outline: bool,
) -> Element<'static, Message> {
    let scheda_output_attiva =
        pannello_inferiore_aperto && scheda_inferiore == SchedaInferiore::Output;
    let scheda_problemi_attiva =
        pannello_inferiore_aperto && scheda_inferiore == SchedaInferiore::Problemi;
    let scheda_terminale_attiva =
        pannello_inferiore_aperto && scheda_inferiore == SchedaInferiore::Terminale;

    let tendina_visualizza = container(
        column![
            voce_menu_visualizza(
                if pannello_inferiore_aperto {
                    "✓ Pannello inferiore (Ctrl+Shift+T)"
                } else {
                    "   Pannello inferiore (Ctrl+Shift+T)"
                },
                pannello_inferiore_aperto,
                Command::ToggleBottomPanel,
            ),
            separatore_menu(),
            voce_menu_visualizza(
                if scheda_output_attiva {
                    "✓ Scheda Output"
                } else {
                    "   Scheda Output"
                },
                scheda_output_attiva,
                Command::SelectBottomTab(SchedaInferiore::Output),
            ),
            voce_menu_visualizza(
                if scheda_problemi_attiva {
                    "✓ Scheda Problemi"
                } else {
                    "   Scheda Problemi"
                },
                scheda_problemi_attiva,
                Command::SelectBottomTab(SchedaInferiore::Problemi),
            ),
            voce_menu_visualizza(
                if scheda_terminale_attiva {
                    "✓ Scheda Terminale (Ctrl+`)"
                } else {
                    "   Scheda Terminale (Ctrl+`)"
                },
                scheda_terminale_attiva,
                Command::SelectBottomTab(SchedaInferiore::Terminale),
            ),
            separatore_menu(),
            voce_menu_visualizza(
                if mostra_warning_sintassi {
                    "✓ Mostra warning di sintassi"
                } else {
                    "   Mostra warning di sintassi"
                },
                mostra_warning_sintassi,
                Command::ToggleSyntaxWarnings,
            ),
            separatore_menu(),
            voce_menu_visualizza(
                if mostra_outline {
                    "✓ Barra laterale Outline"
                } else {
                    "   Barra laterale Outline"
                },
                mostra_outline,
                Command::ToggleOutline,
            ),
        ]
        .spacing(2)
        .width(Length::Fixed(275.0)),
    )
    .padding(4)
    .style(container::bordered_box);

    let strato = container(tendina_visualizza)
        .padding(padding_menu(Point::new(265.0, 30.0)))
        .width(Fill)
        .height(Fill);

    mouse_area(strato)
        .on_press(Message::Command(Command::CloseContextMenu))
        .into()
}

/// Menu classico a discesa sotto la voce "Opzioni" nella barra superiore, con voce
/// "Compilazione...", "Scorciatoie da tastiera..." e sottomenu laterale "Temi"
/// che si apre a destra al passaggio del mouse.
pub fn menu_opzioni_classico(
    lock_scores: bool,
    menu_temi_aperto: bool,
    temi: &[EditorTheme],
    tema_attivo_id: &str,
) -> Element<'static, Message> {
    let riga_temi = row![
        text("Temi").size(12),
        horizontal_space(),
        text("▸").size(12).color(stile::TESTO_ATTENUATO),
    ]
    .width(Fill)
    .align_y(Alignment::Center);

    let btn_temi = button(riga_temi)
        .padding([6, 12])
        .width(Fill)
        .style(move |t, s| stile::bottone_voce_menu(t, s, menu_temi_aperto))
        .on_press(Message::HoverMenuTemi(!menu_temi_aperto));

    let voce_temi = mouse_area(btn_temi).on_enter(Message::HoverMenuTemi(true));

    let etichetta_blocco = if lock_scores {
        "Sblocca aggiornamento pesi (bloccato)"
    } else {
        "Blocca aggiornamento pesi"
    };

    let tendina_opzioni = container(
        column![
            voce_menu_standard("Compilazione...", Command::OpenBuildOptions),
            voce_menu_standard("Scorciatoie da tastiera...", Command::OpenKeybindings),
            voce_temi,
            separatore_menu(),
            voce_menu_standard(
                "Modifica comandi prioritari (supersede.tcwl)",
                Command::EditSupersede
            ),
            voce_menu_standard("Modifica punteggi (scores.tcwl)", Command::EditScores),
            voce_menu_standard(etichetta_blocco, Command::ToggleLockScores),
            voce_menu_standard(
                "Nuovo dizionario .tcwl (senza pesi)...",
                Command::NewUserTcwl
            ),
            voce_menu_standard(
                "Importa preset utente (sovrascrive)...",
                Command::ImportUserCwl
            ),
            voce_menu_standard(
                "Esporta preset utente (.tcwl)...",
                Command::ExportUserCwl
            ),
            voce_menu_standard(
                "Esporta preset utente (.cwl TeXstudio)...",
                Command::ExportUserCwlAsCwl
            ),
        ]
        .spacing(2)
        .width(Length::Fixed(330.0)),
    )
    .padding(4)
    .style(container::bordered_box);

    let mut riga_menu: Row<'static, Message> = Row::new()
        .spacing(2)
        .align_y(Alignment::Start)
        .push(tendina_opzioni);

    if menu_temi_aperto {
        let mut voci_temi: Column<'static, Message> =
            Column::new().spacing(2).width(Length::Fixed(220.0));

        for tema in temi {
            let attivo = tema.id == tema_attivo_id;
            let prefisso = if attivo { "✓ " } else { "   " };
            let etichetta = format!("{prefisso}{}", tema.name);
            let id_tema = tema.id.clone();

            let btn = button(text(etichetta).size(12))
                .padding([6, 12])
                .width(Fill)
                .style(move |t, s| stile::bottone_voce_menu(t, s, attivo))
                .on_press(Message::Command(Command::SelectTheme(id_tema)));

            voci_temi = voci_temi.push(btn);
        }

        let btn_personalizza = button(text("Personalizza temi...").size(12))
            .padding([6, 12])
            .width(Fill)
            .style(|t, s| stile::bottone_voce_menu(t, s, false))
            .on_press(Message::Command(Command::OpenThemeEditor));

        let btn_importa = button(text("Importa tema...").size(12))
            .padding([6, 12])
            .width(Fill)
            .style(|t, s| stile::bottone_voce_menu(t, s, false))
            .on_press(Message::Command(Command::ImportTheme));

        let btn_esporta = button(text("Esporta tema attivo...").size(12))
            .padding([6, 12])
            .width(Fill)
            .style(|t, s| stile::bottone_voce_menu(t, s, false))
            .on_press(Message::Command(Command::ExportActiveTheme));

        voci_temi = voci_temi
            .push(separatore_menu())
            .push(btn_personalizza)
            .push(btn_importa)
            .push(btn_esporta);

        let tendina_temi = container(voci_temi)
            .padding(4)
            .style(container::bordered_box);

        let pannello_temi = mouse_area(tendina_temi).on_enter(Message::HoverMenuTemi(true));
        riga_menu = riga_menu.push(pannello_temi);
    }

    let strato = container(riga_menu)
        .padding(padding_menu(Point::new(335.0, 30.0)))
        .width(Fill)
        .height(Fill);

    mouse_area(strato)
        .on_press(Message::Command(Command::CloseContextMenu))
        .into()
}

/// Finestra flottante di conferma sovrascrittura quando si importa un tema gia' esistente
/// nella cartella permanente dei temi, con spunta "Non mostrare più questo avviso".
pub fn modale_sovrascrittura_tema<'a>(
    avviso: &'a AvvisoSovrascritturaTema,
    viewport: Size,
) -> Element<'a, Message> {
    let descrizione = format!(
        "Esiste già un tema salvato con identificativo «{}» («{}»). Vuoi sovrascrivere il file {}.toml esistente?",
        avviso.tema.id, avviso.tema.name, avviso.tema.id
    );

    let spunta = checkbox("Non mostrare più questo avviso", avviso.non_mostrare_piu)
        .on_toggle(|v| Message::Command(Command::SetThemeOverwriteDontShowAgain(v)))
        .text_size(12);

    let bottoni = row![
        horizontal_space(),
        button(text("Annulla").size(12))
            .padding([6, 14])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::CancelThemeOverwrite)),
        button(text("Sovrascrivi").size(12))
            .padding([6, 14])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::ConfirmThemeOverwrite)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    let contenuto = container(
        column![
            text(descrizione).size(12).color(stile::TESTO_CHIARO),
            spunta,
            Space::new(Fill, Fill),
            bottoni,
        ]
        .spacing(12)
        .width(Fill)
        .height(Fill),
    )
    .padding(16)
    .width(Fill)
    .height(Fill);

    let finestra = finestra_flottante(
        FinestraId::AvvisoTema,
        "Sovrascrittura tema esistente",
        &avviso.finestra,
        viewport,
        Message::Command(Command::CancelThemeOverwrite),
        Message::Finestra,
        contenuto,
    );

    let sfondo = mouse_area(
        container(Space::new(Fill, Fill))
            .width(Fill)
            .height(Fill)
            .style(|_t| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.55))),
                ..container::Style::default()
            }),
    )
    .on_press(Message::Finestra(super::finestra::FinestraMessage::AssorbiClick));

    Stack::with_children(vec![sfondo.into(), finestra]).into()
}

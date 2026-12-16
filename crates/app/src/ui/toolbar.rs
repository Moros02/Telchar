use super::finestra::{finestra_flottante, FinestraId};
use super::stile;
use crate::app::{AvvisoSovrascritturaTema, Message, SchedaInferiore, Telchar};
use crate::command::{self, Command};
use iced::widget::{
    button, checkbox, column, container, horizontal_space, mouse_area, pick_list, row, text,
    tooltip, Column, Row, Space, Stack,
};
use iced::{Alignment, Background, Color, Element, Fill, Font, Length, Padding, Point, Size};
use telchar_core::{EditorTheme, Engine, KeybindingMap};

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

/// Avvolge un elemento UI in un tooltip uniformemente stilizzato.
pub(super) fn con_tooltip<'a>(
    contenuto: impl Into<Element<'a, Message>>,
    testo: impl Into<String>,
    posizione: tooltip::Position,
) -> Element<'a, Message> {
    tooltip(
        contenuto,
        container(text(testo.into()).size(11).color(stile::TESTO_CHIARO))
            .padding([4, 8])
            .style(stile::contenitore_tooltip),
        posizione,
    )
    .gap(4)
    .into()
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

/// Strato per `Stack` con un menu contestuale collegato a `Command`, che mostra
/// dinamicamente la scorciatoia attiva accanto a ciascuna voce.
pub(super) fn strato_menu_comandi<'a>(
    posizione: Point,
    voci: Vec<(&'a str, Command)>,
    keybindings: &KeybindingMap,
    chiudi: Message,
) -> Element<'a, Message> {
    let bottoni: Vec<Element<'a, Message>> = voci
        .into_iter()
        .map(|(etichetta, cmd)| {
            let scorciatoia = command::scorciatoia_per_comando(&cmd, keybindings);
            let mut riga = row![text(etichetta).size(13)].align_y(Alignment::Center);
            if let Some(sc) = scorciatoia {
                riga = riga
                    .push(Space::new(Length::Fixed(18.0), Length::Fixed(1.0)))
                    .push(
                        text(sc)
                            .font(Font::MONOSPACE)
                            .size(11)
                            .color(stile::TESTO_ATTENUATO),
                    );
            }
            button(riga)
                .padding([4, 12])
                .style(button::text)
                .on_press(Message::Command(cmd))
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
    let kb_map = app.mappa_keybindings();
    let testo_stato = if app.modificato {
        format!("{} *", app.stato)
    } else {
        app.stato.clone()
    };

    let btn_apri = con_tooltip(
        button(text("Apri").size(12))
            .padding([2, 8])
            .style(button::text)
            .on_press(Message::Command(Command::Open)),
        command::etichetta_con_scorciatoia("Apri file", &Command::Open, &kb_map),
        tooltip::Position::Bottom,
    );

    let btn_salva = con_tooltip(
        button(text("Salva").size(12))
            .padding([2, 8])
            .style(button::text)
            .on_press(Message::Command(Command::Save)),
        command::etichetta_con_scorciatoia("Salva file", &Command::Save, &kb_map),
        tooltip::Position::Bottom,
    );

    let btn_compila = con_tooltip(
        button(text("Compila").size(12))
            .padding([2, 8])
            .style(button::text)
            .on_press(Message::Command(Command::Build)),
        command::etichetta_con_scorciatoia("Compila documento", &Command::Build, &kb_map),
        tooltip::Position::Bottom,
    );

    let btn_outline = con_tooltip(
        button(text("Outline").size(12))
            .padding([2, 8])
            .style(button::text)
            .on_press(Message::Command(Command::ToggleOutline)),
        command::etichetta_con_scorciatoia(
            "Mostra/nascondi barra laterale",
            &Command::ToggleOutline,
            &kb_map,
        ),
        tooltip::Position::Bottom,
    );

    let contenuto = row![
        text("Telchar").size(13).color(stile::TESTO_CHIARO),
        btn_apri,
        btn_salva,
        btn_compila,
        btn_outline,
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
    let kb_map = app.mappa_keybindings();
    let in_corso = app.in_compilazione();

    let btn_apri = con_tooltip(
        button(text(command::etichetta_con_scorciatoia("Apri", &Command::Open, &kb_map)).size(13))
            .padding([6, 12])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::Open)),
        command::etichetta_con_scorciatoia("Apri un file LaTeX", &Command::Open, &kb_map),
        tooltip::Position::Bottom,
    );

    let btn_salva = con_tooltip(
        button(text(command::etichetta_con_scorciatoia("Salva", &Command::Save, &kb_map)).size(13))
            .padding([6, 12])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::Save)),
        command::etichetta_con_scorciatoia(
            "Salva il documento corrente",
            &Command::Save,
            &kb_map,
        ),
        tooltip::Position::Bottom,
    );

    let btn_compila_raw = if in_corso {
        button(text("Compilazione...").size(13))
            .padding([6, 12])
            .style(stile::bottone_barra)
    } else {
        button(
            text(command::etichetta_con_scorciatoia(
                "Compila",
                &Command::Build,
                &kb_map,
            ))
            .size(13),
        )
        .padding([6, 12])
        .style(stile::bottone_barra)
        .on_press(Message::Command(Command::Build))
    };
    let btn_compila = con_tooltip(
        btn_compila_raw,
        command::etichetta_con_scorciatoia("Compila il documento", &Command::Build, &kb_map),
        tooltip::Position::Bottom,
    );

    let btn_annulla = con_tooltip(
        button(
            text(command::etichetta_con_scorciatoia(
                "Annulla",
                &Command::CancelBuild,
                &kb_map,
            ))
            .size(13),
        )
        .padding([6, 12])
        .style(stile::bottone_barra)
        .on_press_maybe(in_corso.then_some(Message::Command(Command::CancelBuild))),
        command::etichetta_con_scorciatoia(
            "Annulla la compilazione in corso",
            &Command::CancelBuild,
            &kb_map,
        ),
        tooltip::Position::Bottom,
    );

    let btn_vai_al_pdf = con_tooltip(
        button(
            text(command::etichetta_con_scorciatoia(
                "Vai al PDF",
                &Command::ForwardSearch,
                &kb_map,
            ))
            .size(13),
        )
        .padding([6, 12])
        .style(stile::bottone_barra)
        .on_press(Message::Command(Command::ForwardSearch)),
        command::etichetta_con_scorciatoia(
            "SyncTeX: vai alla posizione corrispondente nel PDF",
            &Command::ForwardSearch,
            &kb_map,
        ),
        tooltip::Position::Bottom,
    );

    let btn_definizione = con_tooltip(
        button(
            text(command::etichetta_con_scorciatoia(
                "Definizione",
                &Command::GoToDefinition,
                &kb_map,
            ))
            .size(13),
        )
        .padding([6, 12])
        .style(stile::bottone_barra)
        .on_press(Message::Command(Command::GoToDefinition)),
        command::etichetta_con_scorciatoia(
            "Vai alla definizione del simbolo",
            &Command::GoToDefinition,
            &kb_map,
        ),
        tooltip::Position::Bottom,
    );

    let btn_cerca = con_tooltip(
        button(
            text(command::etichetta_con_scorciatoia(
                "Cerca",
                &Command::OpenFind,
                &kb_map,
            ))
            .size(13),
        )
        .padding([6, 12])
        .style(stile::bottone_barra)
        .on_press(Message::Command(Command::OpenFind)),
        command::etichetta_con_scorciatoia("Cerca nel documento", &Command::OpenFind, &kb_map),
        tooltip::Position::Bottom,
    );

    let base_outline = if app.mostra_outline {
        "Outline: sì"
    } else {
        "Outline: no"
    };
    let btn_outline = con_tooltip(
        button(
            text(command::etichetta_con_scorciatoia(
                base_outline,
                &Command::ToggleOutline,
                &kb_map,
            ))
            .size(13),
        )
        .padding([6, 12])
        .style(stile::bottone_barra)
        .on_press(Message::Command(Command::ToggleOutline)),
        command::etichetta_con_scorciatoia(
            "Mostra/nascondi barra laterale",
            &Command::ToggleOutline,
            &kb_map,
        ),
        tooltip::Position::Bottom,
    );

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
        btn_apri,
        btn_salva,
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

fn voce_menu_standard<'a>(
    etichetta: &'a str,
    comando: Command,
    keybindings: &KeybindingMap,
) -> Element<'a, Message> {
    let scorciatoia = command::scorciatoia_per_comando(&comando, keybindings);
    let mut riga = row![text(etichetta).size(12)]
        .align_y(Alignment::Center)
        .width(Fill);
    if let Some(sc) = scorciatoia {
        riga = riga.push(horizontal_space()).push(
            text(sc)
                .font(Font::MONOSPACE)
                .size(11)
                .color(stile::TESTO_ATTENUATO),
        );
    }

    let btn = button(riga)
        .padding([6, 12])
        .width(Fill)
        .style(|t, s| stile::bottone_voce_menu(t, s, false))
        .on_press(Message::Command(comando));

    mouse_area(btn)
        .on_enter(Message::HoverMenuTemi(false))
        .into()
}

fn voce_sottomenu_comando(
    etichetta: &'static str,
    comando: Command,
    keybindings: &KeybindingMap,
) -> Element<'static, Message> {
    let scorciatoia = command::scorciatoia_per_comando(&comando, keybindings);
    let mut riga = row![text(etichetta).size(12)]
        .align_y(Alignment::Center)
        .width(Fill);
    if let Some(sc) = scorciatoia {
        riga = riga.push(horizontal_space()).push(
            text(sc)
                .font(Font::MONOSPACE)
                .size(11)
                .color(stile::TESTO_ATTENUATO),
        );
    }
    button(riga)
        .padding([6, 12])
        .width(Fill)
        .style(|t, s| stile::bottone_voce_menu(t, s, false))
        .on_press(Message::Command(comando))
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
    keybindings: &KeybindingMap,
) -> Element<'static, Message> {
    let scorciatoia = command::scorciatoia_per_comando(&comando, keybindings);
    let mut riga = row![text(etichetta).size(12)]
        .align_y(Alignment::Center)
        .width(Fill);
    if let Some(sc) = scorciatoia {
        riga = riga.push(horizontal_space()).push(
            text(sc)
                .font(Font::MONOSPACE)
                .size(11)
                .color(stile::TESTO_ATTENUATO),
        );
    }

    button(riga)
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
    keybindings: &KeybindingMap,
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
                    "✓ Pannello inferiore"
                } else {
                    "   Pannello inferiore"
                },
                pannello_inferiore_aperto,
                Command::ToggleBottomPanel,
                keybindings,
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
                keybindings,
            ),
            voce_menu_visualizza(
                if scheda_problemi_attiva {
                    "✓ Scheda Problemi"
                } else {
                    "   Scheda Problemi"
                },
                scheda_problemi_attiva,
                Command::SelectBottomTab(SchedaInferiore::Problemi),
                keybindings,
            ),
            voce_menu_visualizza(
                if scheda_terminale_attiva {
                    "✓ Scheda Terminale"
                } else {
                    "   Scheda Terminale"
                },
                scheda_terminale_attiva,
                Command::SelectBottomTab(SchedaInferiore::Terminale),
                keybindings,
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
                keybindings,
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
                keybindings,
            ),
        ]
        .spacing(2)
        .width(Length::Fixed(295.0)),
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
    keybindings: &KeybindingMap,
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
            voce_menu_standard("Compilazione...", Command::OpenBuildOptions, keybindings),
            voce_menu_standard(
                "Scorciatoie da tastiera...",
                Command::OpenKeybindings,
                keybindings
            ),
            voce_temi,
            separatore_menu(),
            voce_menu_standard(
                "Modifica comandi prioritari (supersede.tcwl)",
                Command::EditSupersede,
                keybindings
            ),
            voce_menu_standard(
                "Modifica punteggi (scores.tcwl)",
                Command::EditScores,
                keybindings
            ),
            voce_menu_standard(etichetta_blocco, Command::ToggleLockScores, keybindings),
            voce_menu_standard(
                "Nuovo dizionario .tcwl (senza pesi)...",
                Command::NewUserTcwl,
                keybindings
            ),
            voce_menu_standard(
                "Importa preset utente (sovrascrive)...",
                Command::ImportUserCwl,
                keybindings
            ),
            voce_menu_standard(
                "Esporta preset utente (.tcwl)...",
                Command::ExportUserCwl,
                keybindings
            ),
            voce_menu_standard(
                "Esporta preset utente (.cwl TeXstudio)...",
                Command::ExportUserCwlAsCwl,
                keybindings
            ),
        ]
        .spacing(2)
        .width(Length::Fixed(360.0)),
    )
    .padding(4)
    .style(container::bordered_box);

    let mut riga_menu: Row<'static, Message> = Row::new()
        .spacing(2)
        .align_y(Alignment::Start)
        .push(tendina_opzioni);

    if menu_temi_aperto {
        let mut voci_temi: Column<'static, Message> =
            Column::new().spacing(2).width(Length::Fixed(250.0));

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

        let btn_personalizza = voce_sottomenu_comando(
            "Personalizza temi...",
            Command::OpenThemeEditor,
            keybindings,
        );
        let btn_importa =
            voce_sottomenu_comando("Importa tema...", Command::ImportTheme, keybindings);
        let btn_esporta = voce_sottomenu_comando(
            "Esporta tema attivo...",
            Command::ExportActiveTheme,
            keybindings,
        );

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

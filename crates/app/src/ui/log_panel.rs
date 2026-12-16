use super::stile;
use super::toolbar::con_tooltip;
use crate::app::{
    BuildEventMsg, EditorMessage, Message, SchedaInferiore, Telchar, TerminaleMessage,
};
use crate::command::{self, Command};
use iced::widget::{
    button, checkbox, column, container, horizontal_space, row, scrollable, text, text_editor,
    text_input, tooltip, Column,
};
use iced::{Alignment, Background, Color, Element, Fill, Font, Length};
use telchar_core::{KeybindingMap, Severity};

fn pulsante_scheda(
    etichetta: String,
    descrizione_tooltip: &'static str,
    scheda: SchedaInferiore,
    attiva: bool,
    keybindings: &KeybindingMap,
) -> Element<'static, Message> {
    let comando = Command::SelectBottomTab(scheda);
    let testo_tip = command::etichetta_con_scorciatoia(descrizione_tooltip, &comando, keybindings);
    let btn = button(text(etichetta).size(12))
        .padding([4, 12])
        .style(move |t, s| stile::bottone_voce_menu(t, s, attiva))
        .on_press(Message::Command(comando));
    con_tooltip(btn, testo_tip, tooltip::Position::Top)
}

fn separatore_orizzontale() -> Element<'static, Message> {
    container(iced::widget::Space::new(Fill, Length::Fixed(1.0)))
        .width(Fill)
        .height(Length::Fixed(1.0))
        .style(|_t| container::Style {
            background: Some(Background::Color(stile::BORDO_SEPARATORE)),
            ..container::Style::default()
        })
        .into()
}

fn vista_output(app: &Telchar) -> Element<'_, Message> {
    let build_interattiva = app.build_stdin_tx.is_some();

    let mut col: Column<'_, Message> = Column::new().spacing(6).width(Fill).height(Fill);

    // Log selezionabile e copiabile, ma non modificabile.
    col = col.push(
        text_editor(&app.log_content)
            .font(Font::MONOSPACE)
            .height(Fill)
            .style(stile::stile_terminale)
            .on_action(|a| Message::Editor(EditorMessage::LogAction(a))),
    );

    if build_interattiva {
        let barra_stdin = row![
            text("stdin >")
                .size(12)
                .font(Font::MONOSPACE)
                .color(Color::from_rgb8(138, 212, 160)),
            text_input(
                "Inserisci risposta per TeX (es. x per uscire, Invio per continuare)...",
                &app.build_stdin_input,
            )
            .on_input(|s| Message::Build(BuildEventMsg::StdinInput(s)))
            .on_submit(Message::Build(BuildEventMsg::InviaStdin))
            .size(12)
            .padding([4, 8])
            .width(Fill),
            button(text("Invia").size(12))
                .padding([4, 12])
                .style(stile::bottone_barra)
                .on_press(Message::Build(BuildEventMsg::InviaStdin)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Fill);

        col = col.push(barra_stdin);
    }

    col.into()
}

fn vista_problemi<'a>(app: &'a Telchar, keybindings: &KeybindingMap) -> Element<'a, Message> {
    let n_errori = app
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let n_avvisi = app
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .count();

    let riepilogo = text(format!("Errori: {n_errori}   |   Avvisi: {n_avvisi}"))
        .size(12)
        .color(stile::TESTO_CHIARO);

    let filtro_warning = con_tooltip(
        checkbox(
            "Mostra warning di sintassi",
            app.impostazioni.mostra_warning_sintassi,
        )
        .on_toggle(|_| Message::Command(Command::ToggleSyntaxWarnings))
        .text_size(12),
        command::etichetta_con_scorciatoia(
            "Mostra/nascondi warning di sintassi",
            &Command::ToggleSyntaxWarnings,
            keybindings,
        ),
        tooltip::Position::Top,
    );

    let barra_filtro = row![riepilogo, horizontal_space(), filtro_warning]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Fill);

    let contenuto_lista: Element<'_, Message> = if app.diagnostics.is_empty() {
        container(
            text("Nessun errore o avviso rilevato.")
                .size(12)
                .color(stile::TESTO_ATTENUATO),
        )
        .padding([6, 4])
        .width(Fill)
        .height(Fill)
        .into()
    } else {
        let voci: Vec<Element<'_, Message>> = app
            .diagnostics
            .iter()
            .map(|d| {
                let (tipo, colore) = match (d.severity, d.source.is_spelling()) {
                    (_, true) => ("Ortografia", Color::from_rgb(0.62, 0.82, 1.0)),
                    (Severity::Error, _) => ("Errore", Color::from_rgb(1.0, 0.52, 0.52)),
                    (Severity::Warning, _) => ("Avviso", Color::from_rgb(1.0, 0.84, 0.45)),
                };
                let posizione = match &d.file {
                    Some(f) => format!("{}:{}", app.percorso_relativo(f), d.line),
                    None => format!("riga {}", d.line),
                };
                button(
                    text(format!("{tipo} ({posizione}): {}", d.message))
                        .size(12)
                        .color(colore),
                )
                .style(button::text)
                .padding([2, 6])
                .on_press(Message::Command(app.comando_per_diagnostica(d)))
                .into()
            })
            .collect();

        scrollable(column(voci).spacing(2).width(Fill))
            .height(Fill)
            .width(Fill)
            .into()
    };

    column![barra_filtro, contenuto_lista]
        .spacing(6)
        .width(Fill)
        .height(Fill)
        .into()
}

fn vista_terminale<'a>(app: &'a Telchar, keybindings: &KeybindingMap) -> Element<'a, Message> {
    let stato_shell = if app.terminale.attivo {
        text("● Shell attiva")
            .size(12)
            .color(Color::from_rgb8(138, 212, 160))
    } else {
        text("○ Shell non attiva")
            .size(12)
            .color(stile::TESTO_ATTENUATO)
    };

    let btn_avvia = con_tooltip(
        button(text("Avvia").size(12))
            .padding([3, 10])
            .style(stile::bottone_barra)
            .on_press_maybe(
                (!app.terminale.attivo).then_some(Message::Command(Command::ToggleTerminal)),
            ),
        command::etichetta_con_scorciatoia(
            "Avvia terminale integrato",
            &Command::ToggleTerminal,
            keybindings,
        ),
        tooltip::Position::Top,
    );

    let btn_riavvia = con_tooltip(
        button(text("Riavvia").size(12))
            .padding([3, 10])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::RestartTerminal)),
        command::etichetta_con_scorciatoia(
            "Riavvia terminale integrato",
            &Command::RestartTerminal,
            keybindings,
        ),
        tooltip::Position::Top,
    );

    let btn_ferma = button(text("Ferma").size(12))
        .padding([3, 10])
        .style(stile::bottone_barra)
        .on_press_maybe(
            app.terminale
                .attivo
                .then_some(Message::Command(Command::StopTerminal)),
        );

    let btn_pulisci = con_tooltip(
        button(text("Pulisci").size(12))
            .padding([3, 10])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::ClearTerminal)),
        command::etichetta_con_scorciatoia(
            "Pulisci terminale",
            &Command::ClearTerminal,
            keybindings,
        ),
        tooltip::Position::Top,
    );

    let barra_controlli = row![
        stato_shell,
        horizontal_space(),
        btn_avvia,
        btn_riavvia,
        btn_ferma,
        btn_pulisci,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    let area_output = text_editor(&app.terminale.contenuto)
        .font(Font::MONOSPACE)
        .height(Fill)
        .style(stile::stile_terminale)
        .on_action(|a| Message::Terminale(TerminaleMessage::Action(a)));

    let barra_comando = row![
        text("$")
            .size(12)
            .font(Font::MONOSPACE)
            .color(stile::TESTO_CHIARO),
        text_input("Scrivi un comando shell e premi Invio...", &app.terminale.input)
            .on_input(|s| Message::Terminale(TerminaleMessage::InputChanged(s)))
            .on_submit(Message::Terminale(TerminaleMessage::InviaComando))
            .size(12)
            .padding([4, 8])
            .width(Fill),
        button(text("Invia").size(12))
            .padding([4, 12])
            .style(stile::bottone_barra)
            .on_press(Message::Terminale(TerminaleMessage::InviaComando)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    column![barra_controlli, area_output, barra_comando]
        .spacing(6)
        .width(Fill)
        .height(Fill)
        .into()
}

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let kb_map = app.mappa_keybindings();
    let build_interattiva = app.build_stdin_tx.is_some();

    let etichetta_problemi = if app.diagnostics.is_empty() {
        "Problemi".to_string()
    } else {
        format!("Problemi ({})", app.diagnostics.len())
    };

    let etichetta_terminale = if app.terminale.attivo {
        "Terminale ●".to_string()
    } else {
        "Terminale".to_string()
    };

    let mut barra_schede = row![
        pulsante_scheda(
            "Output".to_string(),
            "Mostra scheda Output",
            SchedaInferiore::Output,
            app.scheda_inferiore == SchedaInferiore::Output,
            &kb_map,
        ),
        pulsante_scheda(
            etichetta_problemi,
            "Mostra scheda Problemi",
            SchedaInferiore::Problemi,
            app.scheda_inferiore == SchedaInferiore::Problemi,
            &kb_map,
        ),
        pulsante_scheda(
            etichetta_terminale,
            "Mostra scheda Terminale",
            SchedaInferiore::Terminale,
            app.scheda_inferiore == SchedaInferiore::Terminale,
            &kb_map,
        ),
        horizontal_space(),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Fill);

    if build_interattiva {
        barra_schede = barra_schede.push(
            text("● Modalità interattiva attiva")
                .size(11)
                .color(Color::from_rgb8(138, 212, 160)),
        );
    }

    barra_schede = barra_schede.push(con_tooltip(
        button(text("✕").size(11))
            .padding([3, 8])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::ToggleBottomPanel)),
        command::etichetta_con_scorciatoia(
            "Chiudi pannello inferiore",
            &Command::ToggleBottomPanel,
            &kb_map,
        ),
        tooltip::Position::Top,
    ));

    let corpo_scheda = match app.scheda_inferiore {
        SchedaInferiore::Output => vista_output(app),
        SchedaInferiore::Problemi => vista_problemi(app, &kb_map),
        SchedaInferiore::Terminale => vista_terminale(app, &kb_map),
    };

    let pannello = column![barra_schede, separatore_orizzontale(), corpo_scheda]
        .spacing(6)
        .width(Fill)
        .height(Fill);

    container(pannello)
        .width(Fill)
        .height(Fill)
        .padding(8)
        .style(stile::contenitore_slate)
        .into()
}

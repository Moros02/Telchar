//! Schermata modale "Opzioni -> Scorciatoie da tastiera" con ricerca istantanea,
//! filtro per categorie funzionali e tabella raggruppata per assegnare, riassegnare
//! o rimuovere combinazioni da tastiera.

use super::stile;
use crate::app::{FinestraKeybindingsState, KeybindingsMessage, Message};
use iced::widget::{
    button, column, container, horizontal_space, mouse_area, row, scrollable, text, text_input,
    Column, Row, Space, Stack,
};
use iced::{Alignment, Background, Border, Color, Element, Fill, Font, Length, Size};
use telchar_core::{filter_descriptors, KeybindingCategory, KeybindingDescriptor};

const LARGHEZZA_MODALE: f32 = 940.0;
const ALTEZZA_MODALE: f32 = 680.0;

fn separatore_orizzontale() -> Element<'static, Message> {
    container(Space::new(Fill, Length::Fixed(1.0)))
        .width(Fill)
        .height(Length::Fixed(1.0))
        .style(|_t| container::Style {
            background: Some(Background::Color(stile::BORDO_SEPARATORE)),
            ..container::Style::default()
        })
        .into()
}

fn intestazione_sezione(titolo: &'static str, conteggio: usize) -> Element<'static, Message> {
    row![
        separatore_orizzontale(),
        text(format!("{titolo} ({conteggio})"))
            .size(13)
            .color(stile::TESTO_CHIARO),
        separatore_orizzontale(),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Fill)
    .into()
}

fn chip_categoria(
    etichetta: &'static str,
    selezionata: bool,
    messaggio: KeybindingsMessage,
) -> Element<'static, Message> {
    button(text(etichetta).size(11))
        .padding([4, 9])
        .style(move |t, s| stile::bottone_voce_menu(t, s, selezionata))
        .on_press(Message::Keybindings(messaggio))
        .into()
}

fn riga_azione<'a>(
    desc: &'static KeybindingDescriptor,
    state: &'a FinestraKeybindingsState,
) -> Element<'a, Message> {
    let id = desc.id;
    let in_cattura = state.azione_in_cattura == Some(id);
    let scorciatoia_attiva = state.mappa_anteprima.shortcut_for(id);
    let personalizzata = state
        .mappa_anteprima
        .is_overridden(id, &state.bozza);

    let badge_scorciatoia: Element<'a, Message> = if in_cattura {
        container(
            text("In ascolto...")
                .size(11)
                .color(Color::from_rgb8(255, 224, 130)),
        )
        .padding([3, 8])
        .style(|_t| container::Style {
            background: Some(Background::Color(Color::from_rgb8(64, 52, 24))),
            border: Border {
                color: Color::from_rgb8(245, 194, 66),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        })
        .into()
    } else if let Some(spec) = scorciatoia_attiva {
        let colore_testo = if personalizzata {
            Color::from_rgb8(138, 212, 160)
        } else {
            stile::TESTO_CHIARO
        };
        container(
            text(spec.to_string())
                .font(Font::MONOSPACE)
                .size(11)
                .color(colore_testo),
        )
        .padding([3, 8])
        .style(move |_t| container::Style {
            background: Some(Background::Color(Color::from_rgb8(34, 44, 50))),
            border: Border {
                color: if personalizzata {
                    Color::from_rgb8(92, 168, 120)
                } else {
                    stile::BORDO_SEPARATORE
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        })
        .into()
    } else {
        text("—")
            .size(11)
            .color(stile::TESTO_ATTENUATO)
            .into()
    };

    let btn_assegna = if in_cattura {
        button(text("Annulla").size(11))
            .padding([4, 8])
            .style(stile::bottone_barra)
            .on_press(Message::Keybindings(KeybindingsMessage::AnnullaCattura))
    } else {
        let etichetta = if scorciatoia_attiva.is_some() {
            "Cambia"
        } else {
            "Assegna"
        };
        button(text(etichetta).size(11))
            .padding([4, 8])
            .style(stile::bottone_barra)
            .on_press(Message::Keybindings(KeybindingsMessage::IniziaCattura(id)))
    };

    let btn_rimuovi = button(text("Rimuovi").size(11))
        .padding([4, 8])
        .style(stile::bottone_barra)
        .on_press_maybe(
            scorciatoia_attiva
                .is_some()
                .then_some(Message::Keybindings(KeybindingsMessage::RimuoviBinding(id))),
        );

    let btn_ripristina = button(text("Ripristina").size(11))
        .padding([4, 8])
        .style(stile::bottone_barra)
        .on_press_maybe(
            personalizzata
                .then_some(Message::Keybindings(KeybindingsMessage::RipristinaSingolo(id))),
        );

    let controlli = row![btn_assegna, btn_rimuovi, btn_ripristina]
        .spacing(4)
        .align_y(Alignment::Center);

    let mut etichetta_col = row![text(desc.label).size(12).color(stile::TESTO_CHIARO)]
        .spacing(6)
        .align_y(Alignment::Center);
    if personalizzata {
        etichetta_col = etichetta_col.push(
            text("•")
                .size(12)
                .color(Color::from_rgb8(138, 212, 160)),
        );
    }

    let riga = row![
        container(etichetta_col).width(Length::Fixed(215.0)),
        container(
            text(desc.description)
                .size(11)
                .color(stile::TESTO_ATTENUATO),
        )
        .width(Fill),
        container(badge_scorciatoia)
            .width(Length::Fixed(155.0))
            .align_x(Alignment::Center),
        container(controlli)
            .width(Length::Fixed(205.0))
            .align_x(Alignment::End),
    ]
    .spacing(10)
    .padding([5, 8])
    .align_y(Alignment::Center)
    .width(Fill);

    container(riga)
        .width(Fill)
        .style(move |_t| container::Style {
            background: Some(Background::Color(if in_cattura {
                Color::from_rgb8(48, 56, 62)
            } else {
                Color::from_rgb8(39, 49, 55)
            })),
            border: Border {
                color: if in_cattura {
                    Color::from_rgb8(245, 194, 66)
                } else {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.04)
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// Costruisce la finestra modale `Opzioni -> Scorciatoie da tastiera...`
/// centrata sul viewport (940 x 680 px) con sfondo semitrasparente.
pub fn view_con_viewport<'a>(
    state: &'a FinestraKeybindingsState,
    viewport: Size,
) -> Element<'a, Message> {
    let larghezza_effettiva = LARGHEZZA_MODALE.min((viewport.width - 32.0).max(520.0));
    let altezza_effettiva = ALTEZZA_MODALE.min((viewport.height - 32.0).max(420.0));

    // --- Barra del titolo della modale ---
    let mut titolo_row = row![
        text("Opzioni — Scorciatoie da tastiera")
            .size(14)
            .color(stile::TESTO_CHIARO),
        horizontal_space(),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Fill);

    if state.modificata {
        titolo_row = titolo_row.push(
            text("● Modifiche non salvate")
                .size(11)
                .color(Color::from_rgb8(245, 194, 66)),
        );
    }

    titolo_row = titolo_row.push(
        button(text("✕").size(13))
            .padding([3, 9])
            .style(stile::bottone_barra)
            .on_press(Message::Keybindings(KeybindingsMessage::Chiudi)),
    );

    let barra_titolo = container(titolo_row)
        .padding([0, 12])
        .width(Fill)
        .height(Length::Fixed(34.0))
        .align_y(Alignment::Center)
        .style(stile::barra_titolo_finestra);

    // --- Barra di ricerca istantanea + pulizia rapida ---
    let mut barra_ricerca = row![
        text_input(
            "Cerca azione, descrizione o scorciatoia (es. Ctrl+S, compila, commenta)...",
            &state.query_ricerca,
        )
        .on_input(|q| Message::Keybindings(KeybindingsMessage::RicercaCambiata(q)))
        .size(12)
        .padding([6, 10])
        .width(Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Fill);

    if !state.query_ricerca.is_empty() {
        barra_ricerca = barra_ricerca.push(
            button(text("Pulisci").size(11))
                .padding([5, 10])
                .style(stile::bottone_barra)
                .on_press(Message::Keybindings(KeybindingsMessage::RicercaCambiata(
                    String::new(),
                ))),
        );
    }

    // --- Barra filtro categorie (Tutte + le 9 KeybindingCategory) ---
    let mut riga_cat_1: Row<'static, Message> = Row::new()
        .spacing(4)
        .align_y(Alignment::Center)
        .push(chip_categoria(
            "Tutte",
            state.categoria_filtro.is_none(),
            KeybindingsMessage::CategoriaSelezionata(None),
        ));

    let mut riga_cat_2: Row<'static, Message> = Row::new().spacing(4).align_y(Alignment::Center);

    for (idx, cat) in KeybindingCategory::ALL.iter().copied().enumerate() {
        let selezionata = state.categoria_filtro == Some(cat);
        let chip = chip_categoria(
            cat.label(),
            selezionata,
            KeybindingsMessage::CategoriaSelezionata(Some(cat)),
        );
        if idx < 4 {
            riga_cat_1 = riga_cat_1.push(chip);
        } else {
            riga_cat_2 = riga_cat_2.push(chip);
        }
    }

    let barra_categorie = column![riga_cat_1, riga_cat_2].spacing(4).width(Fill);

    // --- Banner cattura tasti e avviso conflitti ---
    let mut colonna_avvisi: Column<'a, Message> = Column::new().spacing(6).width(Fill);

    if let Some(azione_id) = state.azione_in_cattura {
        let banner_cattura = container(
            row![
                text(format!(
                    "Premi la combinazione di tasti desiderata per «{azione_id}» (Esc per annullare)..."
                ))
                .size(12)
                .color(Color::from_rgb8(255, 224, 130))
                .width(Fill),
                button(text("Annulla cattura").size(11))
                    .padding([4, 10])
                    .style(stile::bottone_barra)
                    .on_press(Message::Keybindings(KeybindingsMessage::AnnullaCattura)),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .padding([8, 12])
        .width(Fill)
        .style(|_t| container::Style {
            background: Some(Background::Color(Color::from_rgb8(64, 52, 24))),
            border: Border {
                color: Color::from_rgb8(245, 194, 66),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        });
        colonna_avvisi = colonna_avvisi.push(banner_cattura);
    }

    if let Some(avviso) = &state.conflitto_avviso {
        let banner_conflitto = container(
            text(avviso.as_str())
                .size(12)
                .color(Color::from_rgb8(255, 179, 179)),
        )
        .padding([7, 12])
        .width(Fill)
        .style(|_t| container::Style {
            background: Some(Background::Color(Color::from_rgb8(68, 34, 38))),
            border: Border {
                color: Color::from_rgb8(224, 96, 96),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        });
        colonna_avvisi = colonna_avvisi.push(banner_conflitto);
    }

    // --- Intestazione colonne tabella ---
    let intestazione_tabella = container(
        row![
            container(text("Azione").size(11).color(stile::TESTO_ATTENUATO))
                .width(Length::Fixed(215.0)),
            container(text("Descrizione").size(11).color(stile::TESTO_ATTENUATO)).width(Fill),
            container(text("Scorciatoia").size(11).color(stile::TESTO_ATTENUATO))
                .width(Length::Fixed(155.0))
                .align_x(Alignment::Center),
            container(text("Controlli").size(11).color(stile::TESTO_ATTENUATO))
                .width(Length::Fixed(205.0))
                .align_x(Alignment::End),
        ]
        .spacing(10)
        .padding([4, 8])
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .width(Fill);

    // --- Corpo scrollabile raggruppato per categoria ---
    let filtrati = filter_descriptors(
        &state.query_ricerca,
        state.categoria_filtro,
        &state.mappa_anteprima,
    );

    let mut elenco_sezioni: Column<'a, Message> = Column::new()
        .spacing(12)
        .padding([4, 8])
        .width(Fill);

    if filtrati.is_empty() {
        elenco_sezioni = elenco_sezioni.push(
            container(
                text("Nessuna scorciatoia corrisponde ai criteri di ricerca selezionati.")
                    .size(12)
                    .color(stile::TESTO_ATTENUATO),
            )
            .padding([24, 12])
            .width(Fill)
            .align_x(Alignment::Center),
        );
    } else {
        for cat in KeybindingCategory::ALL {
            let voci_cat: Vec<&'static KeybindingDescriptor> = filtrati
                .iter()
                .copied()
                .filter(|d| d.category == cat)
                .collect();
            if voci_cat.is_empty() {
                continue;
            }

            let mut blocco_cat: Column<'a, Message> = Column::new().spacing(5).width(Fill);
            blocco_cat = blocco_cat.push(intestazione_sezione(cat.label(), voci_cat.len()));
            for desc in voci_cat {
                blocco_cat = blocco_cat.push(riga_azione(desc, state));
            }
            elenco_sezioni = elenco_sezioni.push(blocco_cat);
        }
    }

    let corpo_scrollabile = scrollable(elenco_sezioni).width(Fill).height(Fill);

    // --- Barra inferiore pulsanti ---
    let footer = row![
        button(text("Ripristina predefiniti").size(12))
            .padding([6, 12])
            .style(stile::bottone_barra)
            .on_press(Message::Keybindings(KeybindingsMessage::RipristinaTutti)),
        horizontal_space(),
        button(text("Annulla").size(12))
            .padding([6, 16])
            .style(stile::bottone_barra)
            .on_press(Message::Keybindings(KeybindingsMessage::Chiudi)),
        button(text("Applica").size(12))
            .padding([6, 16])
            .style(stile::bottone_barra)
            .on_press(Message::Keybindings(KeybindingsMessage::Applica)),
        button(text("OK").size(12))
            .padding([6, 20])
            .style(stile::bottone_barra)
            .on_press(Message::Keybindings(KeybindingsMessage::SalvaEChiudi)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    let contenuto_interno = container(
        column![
            barra_ricerca,
            barra_categorie,
            colonna_avvisi,
            intestazione_tabella,
            separatore_orizzontale(),
            corpo_scrollabile,
            separatore_orizzontale(),
            footer,
        ]
        .spacing(8)
        .width(Fill)
        .height(Fill),
    )
    .padding(14)
    .width(Fill)
    .height(Fill);

    let finestra = mouse_area(
        container(
            column![barra_titolo, contenuto_interno]
                .spacing(0)
                .width(Fill)
                .height(Fill),
        )
        .width(Length::Fixed(larghezza_effettiva))
        .height(Length::Fixed(altezza_effettiva))
        .style(stile::cornice_finestra_flottante),
    )
    .on_press(Message::Finestra(
        super::finestra::FinestraMessage::AssorbiClick,
    ));

    let sfondo = mouse_area(
        container(finestra)
            .width(Fill)
            .height(Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(|_t| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.62))),
                ..container::Style::default()
            }),
    )
    .on_press(Message::Keybindings(KeybindingsMessage::Chiudi));

    Stack::with_children(vec![sfondo.into()]).into()
}

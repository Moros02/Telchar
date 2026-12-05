//! Popup di autocompletamento: uno strato per lo `Stack` dell'editor, posizionato vicino al cursore.
//! Navigazione da tastiera in `ui::editor::tasto_editor`; qui solo il disegno.

use super::toolbar::padding_menu;
use crate::app::{CompletionState, Message, Telchar};
use crate::command::Command;
use crate::editor::metriche;
use iced::widget::{column, container, horizontal_space, mouse_area, row, text};
use iced::{Alignment, Element, Fill, Length, Point, Theme};
use std::ops::Range;

/// Voci mostrate contemporaneamente.
const MAX_RIGHE: usize = 10;
const ALTEZZA_RIGA_POPUP: f32 = 24.0;
const LARGHEZZA_POPUP: f32 = 380.0;
/// Il dettaglio del server puo' essere lungo: si tronca per non allargare la voce.
const MAX_CARATTERI_DETTAGLIO: usize = 28;

/// Finestra delle voci visibili (posizioni dentro `visibili`) che contiene sempre la selezione.
pub fn finestra(totale: usize, selezione: usize) -> Range<usize> {
    let inizio = if selezione >= MAX_RIGHE {
        selezione + 1 - MAX_RIGHE
    } else {
        0
    };
    inizio..(inizio + MAX_RIGHE).min(totale)
}

fn altezza_popup(stato: &CompletionState) -> f32 {
    finestra(stato.visibili.len(), stato.selezione).len() as f32 * ALTEZZA_RIGA_POPUP + 8.0
}

/// Accorcia a `massimo` caratteri (non byte) aggiungendo "...".
fn abbrevia(s: &str, massimo: usize) -> String {
    if s.chars().count() <= massimo {
        s.to_string()
    } else {
        let corto: String = s.chars().take(massimo.saturating_sub(3)).collect();
        format!("{corto}...")
    }
}

/// Posizione del popup nel pannello dell'editor: sotto il cursore, oppure sopra se non c'e'
/// spazio. `ancora` e' in coordinate del contenuto: si sottrae lo scorrimento corrente.
pub fn posizione(
    ancora: Point,
    scorrimento_y: f32,
    altezza_vista: Option<f32>,
    altezza_popup: f32,
) -> Point {
    let y = ancora.y - scorrimento_y;
    let y = match altezza_vista {
        Some(h) if y + altezza_popup > h => (y - metriche::ALTEZZA_RIGA - altezza_popup).max(0.0),
        _ => y,
    };
    Point::new(ancora.x, y)
}

fn stile_voce_selezionata(tema: &Theme) -> container::Style {
    let palette = tema.extended_palette();
    container::Style {
        background: Some(palette.primary.weak.color.into()),
        text_color: Some(palette.primary.weak.text),
        ..container::Style::default()
    }
}

fn popup(stato: &CompletionState) -> Element<'_, Message> {
    let voci: Vec<Element<'_, Message>> = finestra(stato.visibili.len(), stato.selezione)
        .filter_map(|pos| {
            let candidato = &stato.candidati.get(*stato.visibili.get(pos)?)?.candidate;
            let selezionato = pos == stato.selezione;
            let mut riga = row![text(candidato.label.clone()).size(13), horizontal_space()]
                .spacing(8)
                .align_y(Alignment::Center);
            if let Some(dettaglio) = &candidato.detail {
                riga = riga.push(text(abbrevia(dettaglio, MAX_CARATTERI_DETTAGLIO)).size(11));
            }
            let tag = candidato.category.tag();
            if !tag.is_empty() {
                riga = riga.push(text(tag).size(11));
            }
            let box_voce = container(riga)
                .width(Length::Fixed(LARGHEZZA_POPUP))
                .padding([3, 8]);
            let box_voce = if selezionato {
                box_voce.style(stile_voce_selezionata)
            } else {
                box_voce
            };
            // `mouse_area` (invece di `button`) non toglie il fuoco al `text_editor` al clic:
            // lo strato cattura la pressione e l'editor sotto non la vede.
            Some(
                mouse_area(box_voce)
                    .on_press(Message::Command(Command::CompletionSelect(pos)))
                    .into(),
            )
        })
        .collect();

    container(column(voci))
        .padding(2)
        .style(container::bordered_box)
        .into()
}

/// Strato da aggiungere allo `Stack` dell'editor (nessun gestore di mouse fuori dalle voci:
/// non intercetta gli eventi altrove).
pub fn strato<'a>(app: &'a Telchar, stato: &'a CompletionState) -> Element<'a, Message> {
    let (scorrimento_y, altezza_vista) = match &app.editor_viewport {
        Some(vp) => (vp.absolute_offset().y, Some(vp.bounds().height)),
        None => (0.0, None),
    };
    let punto = posizione(stato.ancora, scorrimento_y, altezza_vista, altezza_popup(stato));
    container(popup(stato))
        .padding(padding_menu(punto))
        .width(Fill)
        .height(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finestra_senza_scorrimento() {
        assert_eq!(finestra(20, 0), 0..10);
        assert_eq!(finestra(20, 9), 0..10);
        assert_eq!(finestra(3, 0), 0..3);
        assert_eq!(finestra(0, 0), 0..0);
    }

    #[test]
    fn finestra_segue_la_selezione() {
        assert_eq!(finestra(20, 10), 1..11);
        assert_eq!(finestra(20, 19), 10..20);
    }

    #[test]
    fn la_selezione_e_sempre_nella_finestra() {
        for sel in 0..40 {
            let f = finestra(40, sel);
            assert!(f.contains(&sel), "selezione {sel} fuori da {f:?}");
        }
    }

    #[test]
    fn dettaglio_abbreviato_per_caratteri() {
        assert_eq!(abbrevia("corto", 28), "corto");
        let lungo = "è".repeat(40);
        let a = abbrevia(&lungo, 10);
        assert_eq!(a.chars().count(), 10);
        assert!(a.ends_with("..."));
        assert_eq!(abbrevia("abc", 3), "abc");
        assert_eq!(abbrevia("abcd", 3), "...");
    }

    #[test]
    fn popup_sotto_il_cursore_se_c_e_spazio() {
        let p = posizione(Point::new(50.0, 100.0), 40.0, Some(600.0), 200.0);
        assert_eq!(p, Point::new(50.0, 60.0));
    }

    #[test]
    fn popup_sopra_il_cursore_se_non_c_e_spazio() {
        let p = posizione(Point::new(50.0, 580.0), 0.0, Some(600.0), 200.0);
        assert_eq!(p.x, 50.0);
        assert!((p.y - (580.0 - metriche::ALTEZZA_RIGA - 200.0)).abs() < 1e-3);
    }

    #[test]
    fn senza_altezza_nota_non_si_inverte() {
        let p = posizione(Point::new(1.0, 2.0), 0.0, None, 999.0);
        assert_eq!(p, Point::new(1.0, 2.0));
    }

    #[test]
    fn popup_non_va_sopra_il_bordo_superiore() {
        let p = posizione(Point::new(0.0, 100.0), 0.0, Some(150.0), 500.0);
        assert_eq!(p.y, 0.0);
    }
}

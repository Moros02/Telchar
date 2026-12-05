use super::stile;
use crate::app::Message;
use iced::mouse;
use iced::widget::{container, mouse_area, Space};
use iced::{Element, Fill, Length, Point, Size};
use std::time::{Duration, Instant};

/// Altezza complessiva delle due barre superiori (`30 px + 50 px` da `code.txt`).
pub const ALTEZZA_INTESTAZIONE: f32 = 80.0;

/// Spessore dell'area cliccabile dei divisori.
pub const SPESSORE_DIVISORE: f32 = 5.0;

/// Intervallo massimo tra due clic (senza trascinamento) per ripristinare le dimensioni predefinite.
const SOGLIA_DOPPIO_CLICK: Duration = Duration::from_millis(350);

/// Dimensioni predefinite tratte da `code.txt` (`1440 x 1024`).
const LARGHEZZA_OUTLINE_DEFAULT: f32 = 300.0;
const RAPPORTO_EDITOR_PDF_DEFAULT: f32 = 578.0 / (578.0 + 560.0);
const RAPPORTO_EDITOR_TERMINALE_DEFAULT: f32 = (944.0 - 294.0) / 944.0;

/// Dimensioni minime di sicurezza per ciascun pannello.
const MIN_OUTLINE_W: f32 = 160.0;
const MIN_EDITOR_W: f32 = 220.0;
const MIN_PDF_W: f32 = 220.0;
const MIN_EDITOR_H: f32 = 120.0;
const MIN_TERMINALE_H: f32 = 90.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Divisore {
    Outline,
    EditorPdf,
    EditorTerminale,
}

#[derive(Debug, Clone, Copy)]
pub enum LayoutMessage {
    IniziaTrascinamento {
        divisore: Divisore,
        dimensione_corpo: Size,
    },
    Muovi(Point),
    TerminaTrascinamento,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeometriaLayout {
    pub larghezza_outline: f32,
    pub larghezza_editor: f32,
    pub larghezza_pdf: f32,
    pub altezza_editor: f32,
    pub altezza_terminale: f32,
}

#[derive(Debug, Clone)]
pub struct LayoutState {
    pub larghezza_outline: f32,
    pub rapporto_editor_pdf: f32,
    pub rapporto_editor_terminale: f32,
    pub trascinamento: Option<(Divisore, Size)>,
    ultimo_click: Option<(Divisore, Instant)>,
    trascinato: bool,
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            larghezza_outline: LARGHEZZA_OUTLINE_DEFAULT,
            rapporto_editor_pdf: RAPPORTO_EDITOR_PDF_DEFAULT,
            rapporto_editor_terminale: RAPPORTO_EDITOR_TERMINALE_DEFAULT,
            trascinamento: None,
            ultimo_click: None,
            trascinato: false,
        }
    }
}

fn clamp_sicuro(valore: f32, minimo: f32, massimo: f32) -> f32 {
    if !valore.is_finite() {
        return minimo;
    }
    if massimo <= minimo {
        minimo
    } else {
        valore.clamp(minimo, massimo)
    }
}

impl LayoutState {
    /// Calcola le dimensioni effettive in pixel di ogni riquadro dato lo spazio del corpo.
    pub fn calcola_geometria(&self, corpo: Size, mostra_outline: bool) -> GeometriaLayout {
        let (larghezza_outline, w_centro_destra) = if mostra_outline {
            let max_outline = (corpo.width - 2.0 * SPESSORE_DIVISORE - MIN_EDITOR_W - MIN_PDF_W)
                .max(MIN_OUTLINE_W);
            let w_out = clamp_sicuro(self.larghezza_outline, MIN_OUTLINE_W, max_outline);
            let w_rem = (corpo.width - w_out - 2.0 * SPESSORE_DIVISORE).max(1.0);
            (w_out, w_rem)
        } else {
            let w_rem = (corpo.width - SPESSORE_DIVISORE).max(1.0);
            (0.0, w_rem)
        };

        let min_r_ep = (MIN_EDITOR_W / w_centro_destra).min(0.5);
        let max_r_ep = (1.0 - MIN_PDF_W / w_centro_destra).max(0.5);
        let r_ep = clamp_sicuro(self.rapporto_editor_pdf, min_r_ep, max_r_ep);

        let larghezza_editor = w_centro_destra * r_ep;
        let larghezza_pdf = (w_centro_destra - larghezza_editor).max(0.0);

        let h_utile = (corpo.height - SPESSORE_DIVISORE).max(1.0);
        let min_r_et = (MIN_EDITOR_H / h_utile).min(0.5);
        let max_r_et = (1.0 - MIN_TERMINALE_H / h_utile).max(0.5);
        let r_et = clamp_sicuro(self.rapporto_editor_terminale, min_r_et, max_r_et);

        let altezza_editor = h_utile * r_et;
        let altezza_terminale = (h_utile - altezza_editor).max(0.0);

        GeometriaLayout {
            larghezza_outline,
            larghezza_editor,
            larghezza_pdf,
            altezza_editor,
            altezza_terminale,
        }
    }

    fn ripristina_divisore(&mut self, divisore: Divisore) {
        self.trascinamento = None;
        match divisore {
            Divisore::Outline => self.larghezza_outline = LARGHEZZA_OUTLINE_DEFAULT,
            Divisore::EditorPdf => self.rapporto_editor_pdf = RAPPORTO_EDITOR_PDF_DEFAULT,
            Divisore::EditorTerminale => {
                self.rapporto_editor_terminale = RAPPORTO_EDITOR_TERMINALE_DEFAULT;
            }
        }
    }

    pub fn update(&mut self, msg: LayoutMessage, mostra_outline: bool) {
        match msg {
            LayoutMessage::IniziaTrascinamento {
                divisore,
                dimensione_corpo,
            } => {
                let ora = Instant::now();
                if let Some((prec_div, prec_istante)) = self.ultimo_click {
                    if prec_div == divisore
                        && !self.trascinato
                        && ora.duration_since(prec_istante) <= SOGLIA_DOPPIO_CLICK
                    {
                        self.ultimo_click = None;
                        self.trascinato = false;
                        self.ripristina_divisore(divisore);
                        return;
                    }
                }
                self.ultimo_click = Some((divisore, ora));
                self.trascinato = false;
                self.trascinamento = Some((divisore, dimensione_corpo));
            }
            LayoutMessage::TerminaTrascinamento => {
                self.trascinamento = None;
            }
            LayoutMessage::Muovi(punto) => {
                let Some((attivo, dimensione_corpo)) = self.trascinamento else {
                    return;
                };
                self.trascinato = true;
                match attivo {
                    Divisore::Outline if mostra_outline => {
                        let max_outline = (dimensione_corpo.width
                            - 2.0 * SPESSORE_DIVISORE
                            - MIN_EDITOR_W
                            - MIN_PDF_W)
                            .max(MIN_OUTLINE_W);
                        self.larghezza_outline =
                            clamp_sicuro(punto.x, MIN_OUTLINE_W, max_outline);
                    }
                    Divisore::Outline => {}
                    Divisore::EditorPdf => {
                        let geo = self.calcola_geometria(dimensione_corpo, mostra_outline);
                        let x_inizio = if mostra_outline {
                            geo.larghezza_outline + SPESSORE_DIVISORE
                        } else {
                            0.0
                        };
                        let w_disp = (geo.larghezza_editor + geo.larghezza_pdf).max(1.0);
                        let min_r = (MIN_EDITOR_W / w_disp).min(0.5);
                        let max_r = (1.0 - MIN_PDF_W / w_disp).max(0.5);
                        let nuovo_rapporto = (punto.x - x_inizio) / w_disp;
                        self.rapporto_editor_pdf = clamp_sicuro(nuovo_rapporto, min_r, max_r);
                    }
                    Divisore::EditorTerminale => {
                        let h_utile = (dimensione_corpo.height - SPESSORE_DIVISORE).max(1.0);
                        let min_r = (MIN_EDITOR_H / h_utile).min(0.5);
                        let max_r = (1.0 - MIN_TERMINALE_H / h_utile).max(0.5);
                        let y_corpo = punto.y - ALTEZZA_INTESTAZIONE;
                        let nuovo_rapporto = y_corpo / h_utile;
                        self.rapporto_editor_terminale = clamp_sicuro(nuovo_rapporto, min_r, max_r);
                    }
                }
            }
        }
    }
}

/// Divisore verticale (trascinamento orizzontale ↔).
pub fn divisore_verticale<'a>(
    divisore: Divisore,
    attivo: bool,
    dimensione_corpo: Size,
) -> Element<'a, Message> {
    let barra = container(Space::new(Length::Fixed(SPESSORE_DIVISORE), Fill))
        .width(Length::Fixed(SPESSORE_DIVISORE))
        .height(Fill)
        .style(move |t| stile::stile_divisore(t, attivo));

    mouse_area(barra)
        .on_press(Message::Layout(LayoutMessage::IniziaTrascinamento {
            divisore,
            dimensione_corpo,
        }))
        .interaction(mouse::Interaction::ResizingHorizontally)
        .into()
}

/// Divisore orizzontale (trascinamento verticale ↕).
pub fn divisore_orizzontale<'a>(
    divisore: Divisore,
    attivo: bool,
    dimensione_corpo: Size,
) -> Element<'a, Message> {
    let barra = container(Space::new(Fill, Length::Fixed(SPESSORE_DIVISORE)))
        .width(Fill)
        .height(Length::Fixed(SPESSORE_DIVISORE))
        .style(move |t| stile::stile_divisore(t, attivo));

    mouse_area(barra)
        .on_press(Message::Layout(LayoutMessage::IniziaTrascinamento {
            divisore,
            dimensione_corpo,
        }))
        .interaction(mouse::Interaction::ResizingVertically)
        .into()
}
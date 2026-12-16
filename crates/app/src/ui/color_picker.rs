//! Selettore colore visivo interattivo (stile Google Color Picker) per l'editor dei temi:
//! - Riquadro anteprima colore corrente + mappa bidimensionale Saturazione/Luminosità (SV)
//! - Barra orizzontale spettro Tinta (Hue 0°..360°) e barra opzionale Opacità (Alpha)
//! - Campo esadecimale HEX editabile e schede informative RGB, CMYK, HSV e HSL

use super::stile;
use crate::app::Message;
use crate::command::{Command, ThemeElement};
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{Clipboard, Layout, Shell};
use iced::event::{self, Event};
use iced::mouse::{self, Interaction};
use iced::widget::{
    column, container, image, row, text, text_input, Space, Stack,
};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Fill, Font, Length, Padding, Point,
    Rectangle, Shadow, Size, Vector,
};
use std::cell::RefCell;
use std::sync::OnceLock;
use telchar_core::{RgbColor, RgbaColor};

/// Larghezza totale interna della scheda ispettore colore (`332 - 8 - 20 = 304 px`).
pub const LARGHEZZA_PICKER: f32 = 304.0;
const LARGHEZZA_ANTEPRIMA: f32 = 72.0;
const SPAZIO_TOP: f32 = 8.0;
const LARGHEZZA_SV: f32 = LARGHEZZA_PICKER - LARGHEZZA_ANTEPRIMA - SPAZIO_TOP; // 224.0 px
const ALTEZZA_SV: f32 = 148.0;
const DIAMETRO_CURSORE_SV: f32 = 14.0;

const ALTEZZA_BARRA_SLIDER: f32 = 18.0;
const ALTEZZA_TRACCIA_SLIDER: f32 = 12.0;
const DIAMETRO_MANIGLIA_SLIDER: f32 = 18.0;

const SV_TEX_W: u32 = LARGHEZZA_SV as u32;
const SV_TEX_H: u32 = ALTEZZA_SV as u32;
const HUE_TEX_W: u32 = 360;
const ALPHA_TEX_W: u32 = 160;
const ALPHA_TEX_H: u32 = 12;

thread_local! {
    static SV_CACHE: RefCell<Option<(u16, image::Handle)>> = const { RefCell::new(None) };
    static ALPHA_CACHE: RefCell<Option<((u8, u8, u8), image::Handle)>> = const { RefCell::new(None) };
    static ULTIMA_TINTA: RefCell<Option<(ThemeElement, (u8, u8, u8), f32)>> = const { RefCell::new(None) };
}

static HUE_HANDLE: OnceLock<image::Handle> = OnceLock::new();
static CHECKER_SWATCH_HANDLE: OnceLock<image::Handle> = OnceLock::new();

/// Converte una tripletta RGB (`0..=255`) in HSV (`h` in `0.0..=360.0`, `s` in `0.0..=1.0`, `v` in `0.0..=1.0`).
pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;

    let max_c = rf.max(gf).max(bf);
    let min_c = rf.min(gf).min(bf);
    let delta = max_c - min_c;

    let mut h = if delta < 1e-6 {
        0.0
    } else if (max_c - rf).abs() < 1e-6 {
        60.0 * (((gf - bf) / delta).rem_euclid(6.0))
    } else if (max_c - gf).abs() < 1e-6 {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };

    if h < 0.0 {
        h += 360.0;
    }

    let s = if max_c < 1e-6 { 0.0 } else { delta / max_c };
    let v = max_c;
    (h, s, v)
}

/// Converte coordinate HSV (`h` in `0.0..=360.0`, `s` in `0.0..=1.0`, `v` in `0.0..=1.0`) in RGB (`0..=255`).
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);

    let c = v * s;
    let x = c * (1.0 - (((h / 60.0).rem_euclid(2.0)) - 1.0).abs());
    let m = v - c;

    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };

    (
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

/// Converte RGB (`0..=255`) in HSL (`h` in `0.0..=360.0`, `s` in `0.0..=1.0`, `l` in `0.0..=1.0`).
pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (h, s_hsv, v) = rgb_to_hsv(r, g, b);
    let l = v * (1.0 - s_hsv * 0.5);
    let s_hsl = if l <= 1e-6 || l >= 1.0 - 1e-6 {
        0.0
    } else {
        (v - l) / l.min(1.0 - l)
    };
    (h, s_hsl.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

/// Converte RGB (`0..=255`) in CMYK (`c`, `m`, `y`, `k` in `0.0..=1.0`).
pub fn rgb_to_cmyk(r: u8, g: u8, b: u8) -> (f32, f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;

    let k = 1.0 - rf.max(gf).max(bf);
    if k >= 1.0 - 1e-6 {
        return (0.0, 0.0, 0.0, 1.0);
    }
    let denom = 1.0 - k;
    let c = ((1.0 - rf - k) / denom).clamp(0.0, 1.0);
    let m = ((1.0 - gf - k) / denom).clamp(0.0, 1.0);
    let y = ((1.0 - bf - k) / denom).clamp(0.0, 1.0);
    (c, m, y, k.clamp(0.0, 1.0))
}

fn risolvi_hsv_stabile(elemento: ThemeElement, r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (h_calc, s, v) = rgb_to_hsv(r, g, b);
    let rgb = (r, g, b);

    ULTIMA_TINTA.with(|cell| {
        let mut slot = cell.borrow_mut();
        let h_finale = match *slot {
            Some((prev_el, prev_rgb, prev_h)) if prev_el == elemento => {
                if s <= 1e-4 || prev_rgb == rgb {
                    prev_h
                } else {
                    h_calc
                }
            }
            _ => h_calc,
        };
        *slot = Some((elemento, rgb, h_finale));
        (h_finale, s, v)
    })
}

fn registra_tinta_attiva(elemento: ThemeElement, rgb: (u8, u8, u8), hue: f32) {
    ULTIMA_TINTA.with(|cell| {
        *cell.borrow_mut() = Some((elemento, rgb, hue.clamp(0.0, 360.0)));
    });
}

fn handle_gradiente_sv(hue: f32) -> image::Handle {
    let key = (hue.clamp(0.0, 360.0) * 10.0).round() as u16;
    SV_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some((cached_key, handle)) = cache.as_ref() {
            if *cached_key == key {
                return handle.clone();
            }
        }

        let mut pixels = Vec::with_capacity((SV_TEX_W * SV_TEX_H * 4) as usize);
        for py in 0..SV_TEX_H {
            let v = 1.0 - (py as f32 / (SV_TEX_H - 1) as f32);
            for px in 0..SV_TEX_W {
                let s = px as f32 / (SV_TEX_W - 1) as f32;
                let (r, g, b) = hsv_to_rgb(hue, s, v);
                pixels.extend_from_slice(&[r, g, b, 255]);
            }
        }

        let handle = image::Handle::from_rgba(SV_TEX_W, SV_TEX_H, pixels);
        *cache = Some((key, handle.clone()));
        handle
    })
}

fn handle_spettro_hue() -> image::Handle {
    HUE_HANDLE
        .get_or_init(|| {
            let mut pixels = Vec::with_capacity((HUE_TEX_W * 4) as usize);
            for px in 0..HUE_TEX_W {
                let h = (px as f32 / (HUE_TEX_W - 1) as f32) * 360.0;
                let (r, g, b) = hsv_to_rgb(h, 1.0, 1.0);
                pixels.extend_from_slice(&[r, g, b, 255]);
            }
            image::Handle::from_rgba(HUE_TEX_W, 1, pixels)
        })
        .clone()
}

fn handle_gradiente_alpha(r: u8, g: u8, b: u8) -> image::Handle {
    let rgb = (r, g, b);
    ALPHA_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some((cached_rgb, handle)) = cache.as_ref() {
            if *cached_rgb == rgb {
                return handle.clone();
            }
        }

        let mut pixels = Vec::with_capacity((ALPHA_TEX_W * ALPHA_TEX_H * 4) as usize);
        for py in 0..ALPHA_TEX_H {
            for px in 0..ALPHA_TEX_W {
                let checker_light = ((px / 4) + (py / 4)) % 2 == 0;
                let bg = if checker_light { 205.0 } else { 135.0 };
                let alpha = px as f32 / (ALPHA_TEX_W - 1) as f32;
                let inv = 1.0 - alpha;
                let out_r = (r as f32 * alpha + bg * inv).round().clamp(0.0, 255.0) as u8;
                let out_g = (g as f32 * alpha + bg * inv).round().clamp(0.0, 255.0) as u8;
                let out_b = (b as f32 * alpha + bg * inv).round().clamp(0.0, 255.0) as u8;
                pixels.extend_from_slice(&[out_r, out_g, out_b, 255]);
            }
        }

        let handle = image::Handle::from_rgba(ALPHA_TEX_W, ALPHA_TEX_H, pixels);
        *cache = Some((rgb, handle.clone()));
        handle
    })
}

fn handle_scacchiera_swatch() -> image::Handle {
    CHECKER_SWATCH_HANDLE
        .get_or_init(|| {
            let w = 36u32;
            let h = 74u32;
            let mut pixels = Vec::with_capacity((w * h * 4) as usize);
            for py in 0..h {
                for px in 0..w {
                    let light = ((px / 6) + (py / 6)) % 2 == 0;
                    let c = if light { 205u8 } else { 135u8 };
                    pixels.extend_from_slice(&[c, c, c, 255]);
                }
            }
            image::Handle::from_rgba(w, h, pixels)
        })
        .clone()
}

#[derive(Debug, Clone, Copy, Default)]
struct StatoTrascinamento {
    attivo: bool,
}

/// Wrapper interattivo per superfici 2D e barre 1D del color picker:
/// cattura clic e trascinamento continuo anche se il puntatore esce dai bordi.
struct AreaTrascinabile<'a, Message, Theme, Renderer> {
    contenuto: Element<'a, Message, Theme, Renderer>,
    on_drag: Box<dyn Fn(f32, f32) -> Message + 'a>,
}

impl<'a, Message, Theme, Renderer> AreaTrascinabile<'a, Message, Theme, Renderer> {
    fn new(
        contenuto: impl Into<Element<'a, Message, Theme, Renderer>>,
        on_drag: impl Fn(f32, f32) -> Message + 'a,
    ) -> Self {
        Self {
            contenuto: contenuto.into(),
            on_drag: Box::new(on_drag),
        }
    }

    fn calcola_normalizzato(bounds: Rectangle, pos: Point) -> (f32, f32) {
        let nx = if bounds.width > 0.0 {
            ((pos.x - bounds.x) / bounds.width).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let ny = if bounds.height > 0.0 {
            ((pos.y - bounds.y) / bounds.height).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (nx, ny)
    }
}

impl<'a, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for AreaTrascinabile<'a, Message, Theme, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<StatoTrascinamento>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(StatoTrascinamento::default())
    }

    fn size(&self) -> Size<Length> {
        self.contenuto.as_widget().size()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.contenuto
            .as_widget()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.contenuto.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.contenuto)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.contenuto));
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.contenuto.as_widget().operate(
            &mut tree.children[0],
            layout,
            renderer,
            operation,
        );
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> event::Status {
        let stato = tree.state.downcast_mut::<StatoTrascinamento>();
        let bounds = layout.bounds();

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_over(bounds) {
                    stato.attivo = true;
                    let (nx, ny) = Self::calcola_normalizzato(bounds, pos);
                    shell.publish((self.on_drag)(nx, ny));
                    return event::Status::Captured;
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if stato.attivo {
                    if let Some(pos) = cursor.position() {
                        let (nx, ny) = Self::calcola_normalizzato(bounds, pos);
                        shell.publish((self.on_drag)(nx, ny));
                        return event::Status::Captured;
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if stato.attivo {
                    stato.attivo = false;
                    return event::Status::Captured;
                }
            }
            _ => {}
        }

        self.contenuto.as_widget_mut().on_event(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        )
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> Interaction {
        let stato = tree.state.downcast_ref::<StatoTrascinamento>();
        if stato.attivo {
            Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            Interaction::Crosshair
        } else {
            Interaction::default()
        }
    }
}

impl<'a, Message, Theme, Renderer> From<AreaTrascinabile<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(widget: AreaTrascinabile<'a, Message, Theme, Renderer>) -> Self {
        Element::new(widget)
    }
}

fn scheda_valore_modello(etichetta: &'static str, valore: String) -> Element<'static, Message> {
    container(
        column![
            text(etichetta).size(10).color(stile::TESTO_ATTENUATO),
            text(valore)
                .size(11)
                .font(Font::MONOSPACE)
                .color(stile::TESTO_CHIARO),
        ]
        .spacing(2)
        .width(Fill),
    )
    .padding([5, 8])
    .width(Fill)
    .style(|_t| container::Style {
        background: Some(Background::Color(Color::from_rgb8(27, 35, 40))),
        border: Border {
            color: stile::BORDO_SEPARATORE,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..container::Style::default()
    })
    .into()
}

/// Costruisce il selettore colore completo in stile Color Picker:
/// anteprima colore a sinistra, mappa Saturazione/Luminosità 2D a destra,
/// cursore spettro Tinta (Hue), cursore Opacità (se `ha_alpha`), campo HEX e riquadri RGB/CMYK/HSV/HSL.
pub fn view<'a>(
    elemento: ThemeElement,
    rgba: RgbaColor,
    ha_alpha: bool,
    hex_input: &'a str,
    hex_valido: bool,
) -> Element<'a, Message> {
    let (hue, sat, val) = risolvi_hsv_stabile(elemento, rgba.r, rgba.g, rgba.b);
    let alpha_corrente = rgba.a;

    // 1. Riquadro sinistro: anteprima del colore attivo
    let colore_vivo = if ha_alpha {
        stile::rgba_to_color(rgba)
    } else {
        stile::rgb_to_color(RgbColor::new(rgba.r, rgba.g, rgba.b))
    };

    let riquadro_colore_pieno = container(Space::new(
        Length::Fixed(LARGHEZZA_ANTEPRIMA),
        Length::Fixed(ALTEZZA_SV),
    ))
    .width(Length::Fixed(LARGHEZZA_ANTEPRIMA))
    .height(Length::Fixed(ALTEZZA_SV))
    .style(move |_t| container::Style {
        background: Some(Background::Color(colore_vivo)),
        border: Border {
            color: stile::BORDO_SEPARATORE,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..container::Style::default()
    });

    let anteprima_sinistra: Element<'a, Message> = if ha_alpha {
        Stack::with_children(vec![
            image(handle_scacchiera_swatch())
                .width(Length::Fixed(LARGHEZZA_ANTEPRIMA))
                .height(Length::Fixed(ALTEZZA_SV))
                .content_fit(ContentFit::Fill)
                .into(),
            riquadro_colore_pieno.into(),
        ])
        .width(Length::Fixed(LARGHEZZA_ANTEPRIMA))
        .height(Length::Fixed(ALTEZZA_SV))
        .into()
    } else {
        riquadro_colore_pieno.into()
    };

    // 2. Riquadro destro: mappa bidimensionale Saturazione (X) / Luminosità (Y)
    let raggio_sv = DIAMETRO_CURSORE_SV * 0.5;
    let cursore_x = (sat * LARGHEZZA_SV - raggio_sv).clamp(0.0, LARGHEZZA_SV - DIAMETRO_CURSORE_SV);
    let cursore_y =
        ((1.0 - val) * ALTEZZA_SV - raggio_sv).clamp(0.0, ALTEZZA_SV - DIAMETRO_CURSORE_SV);

    let anello_cursore = container(Space::new(
        Length::Fixed(DIAMETRO_CURSORE_SV),
        Length::Fixed(DIAMETRO_CURSORE_SV),
    ))
    .width(Length::Fixed(DIAMETRO_CURSORE_SV))
    .height(Length::Fixed(DIAMETRO_CURSORE_SV))
    .style(|_t| container::Style {
        background: Some(Background::Color(Color::TRANSPARENT)),
        border: Border {
            color: Color::WHITE,
            width: 2.0,
            radius: 999.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.72),
            offset: Vector::new(0.0, 1.0),
            blur_radius: 3.0,
        },
        ..container::Style::default()
    });

    let strato_cursore_sv = container(anello_cursore)
        .padding(Padding {
            top: cursore_y,
            right: 0.0,
            bottom: 0.0,
            left: cursore_x,
        })
        .width(Length::Fixed(LARGHEZZA_SV))
        .height(Length::Fixed(ALTEZZA_SV));

    let cornice_sv = container(Space::new(
        Length::Fixed(LARGHEZZA_SV),
        Length::Fixed(ALTEZZA_SV),
    ))
    .width(Length::Fixed(LARGHEZZA_SV))
    .height(Length::Fixed(ALTEZZA_SV))
    .style(|_t| container::Style {
        background: None,
        border: Border {
            color: stile::BORDO_SEPARATORE,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..container::Style::default()
    });

    let stack_sv = Stack::with_children(vec![
        image(handle_gradiente_sv(hue))
            .width(Length::Fixed(LARGHEZZA_SV))
            .height(Length::Fixed(ALTEZZA_SV))
            .content_fit(ContentFit::Fill)
            .into(),
        strato_cursore_sv.into(),
        cornice_sv.into(),
    ])
    .width(Length::Fixed(LARGHEZZA_SV))
    .height(Length::Fixed(ALTEZZA_SV));

    let area_sv: Element<'a, Message> = AreaTrascinabile::new(stack_sv, move |nx, ny| {
        let nuova_sat = nx.clamp(0.0, 1.0);
        let nuova_val = (1.0 - ny).clamp(0.0, 1.0);
        let (nr, ng, nb) = hsv_to_rgb(hue, nuova_sat, nuova_val);
        registra_tinta_attiva(elemento, (nr, ng, nb), hue);
        Message::Command(Command::UpdateThemeElementChannel {
            r: nr,
            g: ng,
            b: nb,
            a: alpha_corrente,
        })
    })
    .into();

    let sezione_superiore = row![anteprima_sinistra, area_sv]
        .spacing(SPAZIO_TOP)
        .width(Length::Fixed(LARGHEZZA_PICKER))
        .height(Length::Fixed(ALTEZZA_SV));

    // 3. Barra spettro Tinta (Hue 0°..360°)
    let corsa_maniglia = (LARGHEZZA_PICKER - DIAMETRO_MANIGLIA_SLIDER).max(1.0);
    let maniglia_hue_x = ((hue / 360.0) * corsa_maniglia).clamp(0.0, corsa_maniglia);
    let (hr, hg, hb) = hsv_to_rgb(hue, 1.0, 1.0);
    let colore_maniglia_hue = Color::from_rgb8(hr, hg, hb);

    let traccia_hue = container(
        image(handle_spettro_hue())
            .width(Length::Fixed(LARGHEZZA_PICKER))
            .height(Length::Fixed(ALTEZZA_TRACCIA_SLIDER))
            .content_fit(ContentFit::Fill),
    )
    .padding(Padding {
        top: (ALTEZZA_BARRA_SLIDER - ALTEZZA_TRACCIA_SLIDER) * 0.5,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    })
    .width(Length::Fixed(LARGHEZZA_PICKER))
    .height(Length::Fixed(ALTEZZA_BARRA_SLIDER));

    let maniglia_hue = container(Space::new(
        Length::Fixed(DIAMETRO_MANIGLIA_SLIDER),
        Length::Fixed(DIAMETRO_MANIGLIA_SLIDER),
    ))
    .width(Length::Fixed(DIAMETRO_MANIGLIA_SLIDER))
    .height(Length::Fixed(DIAMETRO_MANIGLIA_SLIDER))
    .style(move |_t| container::Style {
        background: Some(Background::Color(colore_maniglia_hue)),
        border: Border {
            color: Color::WHITE,
            width: 2.5,
            radius: 999.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.65),
            offset: Vector::new(0.0, 1.0),
            blur_radius: 3.0,
        },
        ..container::Style::default()
    });

    let strato_maniglia_hue = container(maniglia_hue)
        .padding(Padding {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: maniglia_hue_x,
        })
        .width(Length::Fixed(LARGHEZZA_PICKER))
        .height(Length::Fixed(ALTEZZA_BARRA_SLIDER));

    let stack_hue = Stack::with_children(vec![traccia_hue.into(), strato_maniglia_hue.into()])
        .width(Length::Fixed(LARGHEZZA_PICKER))
        .height(Length::Fixed(ALTEZZA_BARRA_SLIDER));

    let barra_hue: Element<'a, Message> = AreaTrascinabile::new(stack_hue, move |nx, _ny| {
        let px = nx * LARGHEZZA_PICKER;
        let t = ((px - DIAMETRO_MANIGLIA_SLIDER * 0.5) / corsa_maniglia).clamp(0.0, 1.0);
        let nuova_hue = t * 360.0;
        let (nr, ng, nb) = hsv_to_rgb(nuova_hue, sat, val);
        registra_tinta_attiva(elemento, (nr, ng, nb), nuova_hue);
        Message::Command(Command::UpdateThemeElementChannel {
            r: nr,
            g: ng,
            b: nb,
            a: alpha_corrente,
        })
    })
    .into();

    // 4. Barra opzionale Opacità (Alpha) per gli elementi che la supportano (`selezione`)
    let mut blocco_picker = column![sezione_superiore, barra_hue]
        .spacing(8)
        .width(Length::Fixed(LARGHEZZA_PICKER));

    if ha_alpha {
        let maniglia_alpha_x =
            ((alpha_corrente as f32 / 255.0) * corsa_maniglia).clamp(0.0, corsa_maniglia);
        let perc_alpha = ((alpha_corrente as f32 / 255.0) * 100.0).round() as u8;

        let traccia_alpha = container(
            image(handle_gradiente_alpha(rgba.r, rgba.g, rgba.b))
                .width(Length::Fixed(LARGHEZZA_PICKER))
                .height(Length::Fixed(ALTEZZA_TRACCIA_SLIDER))
                .content_fit(ContentFit::Fill),
        )
        .padding(Padding {
            top: (ALTEZZA_BARRA_SLIDER - ALTEZZA_TRACCIA_SLIDER) * 0.5,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .width(Length::Fixed(LARGHEZZA_PICKER))
        .height(Length::Fixed(ALTEZZA_BARRA_SLIDER));

        let maniglia_alpha = container(Space::new(
            Length::Fixed(DIAMETRO_MANIGLIA_SLIDER),
            Length::Fixed(DIAMETRO_MANIGLIA_SLIDER),
        ))
        .width(Length::Fixed(DIAMETRO_MANIGLIA_SLIDER))
        .height(Length::Fixed(DIAMETRO_MANIGLIA_SLIDER))
        .style(move |_t| container::Style {
            background: Some(Background::Color(colore_vivo)),
            border: Border {
                color: Color::WHITE,
                width: 2.5,
                radius: 999.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.65),
                offset: Vector::new(0.0, 1.0),
                blur_radius: 3.0,
            },
            ..container::Style::default()
        });

        let strato_maniglia_alpha = container(maniglia_alpha)
            .padding(Padding {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: maniglia_alpha_x,
            })
            .width(Length::Fixed(LARGHEZZA_PICKER))
            .height(Length::Fixed(ALTEZZA_BARRA_SLIDER));

        let stack_alpha =
            Stack::with_children(vec![traccia_alpha.into(), strato_maniglia_alpha.into()])
                .width(Length::Fixed(LARGHEZZA_PICKER))
                .height(Length::Fixed(ALTEZZA_BARRA_SLIDER));

        let r_cur = rgba.r;
        let g_cur = rgba.g;
        let b_cur = rgba.b;
        let barra_alpha: Element<'a, Message> =
            AreaTrascinabile::new(stack_alpha, move |nx, _ny| {
                let px = nx * LARGHEZZA_PICKER;
                let t = ((px - DIAMETRO_MANIGLIA_SLIDER * 0.5) / corsa_maniglia).clamp(0.0, 1.0);
                let nuovo_a = (t * 255.0).round().clamp(0.0, 255.0) as u8;
                Message::Command(Command::UpdateThemeElementChannel {
                    r: r_cur,
                    g: g_cur,
                    b: b_cur,
                    a: nuovo_a,
                })
            })
            .into();

        blocco_picker = blocco_picker.push(
            column![
                row![
                    text("Opacità").size(10).color(stile::TESTO_ATTENUATO),
                    Space::new(Fill, Length::Fixed(1.0)),
                    text(format!("{perc_alpha}%"))
                        .size(10)
                        .font(Font::MONOSPACE)
                        .color(stile::TESTO_CHIARO),
                ]
                .width(Fill),
                barra_alpha,
            ]
            .spacing(3)
            .width(Fill),
        );
    }

    // 5. Scheda HEX centrata
    let mut colonna_hex = column![
        text("HEX").size(10).color(stile::TESTO_ATTENUATO),
        text_input(
            if ha_alpha { "#RRGGBBAA" } else { "#RRGGBB" },
            hex_input
        )
        .on_input(|s| Message::Command(Command::UpdateThemeElementHex(s)))
        .font(Font::MONOSPACE)
        .size(12)
        .padding([4, 8])
        .width(Fill),
    ]
    .spacing(3)
    .align_x(Alignment::Center)
    .width(Fill);

    if !hex_valido {
        colonna_hex = colonna_hex.push(
            text("Formato esadecimale non valido")
                .size(10)
                .color(Color::from_rgb8(242, 128, 128)),
        );
    }

    let scheda_hex = container(colonna_hex)
        .padding([6, 10])
        .width(Length::Fixed(LARGHEZZA_PICKER))
        .style(|_t| container::Style {
            background: Some(Background::Color(Color::from_rgb8(27, 35, 40))),
            border: Border {
                color: stile::BORDO_SEPARATORE,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        });

    // 6. Schede informative RGB, CMYK, HSV e HSL
    let (h_hsl, s_hsl, l_hsl) = rgb_to_hsl(rgba.r, rgba.g, rgba.b);
    let (c, m, y, k) = rgb_to_cmyk(rgba.r, rgba.g, rgba.b);

    let testo_rgb = if ha_alpha {
        format!("{}, {}, {}, {}", rgba.r, rgba.g, rgba.b, rgba.a)
    } else {
        format!("{}, {}, {}", rgba.r, rgba.g, rgba.b)
    };
    let testo_cmyk = format!(
        "{}%, {}%, {}%, {}%",
        (c * 100.0).round() as u8,
        (m * 100.0).round() as u8,
        (y * 100.0).round() as u8,
        (k * 100.0).round() as u8,
    );
    let testo_hsv = format!(
        "{}°, {}%, {}%",
        hue.round() as u16 % 360,
        (sat * 100.0).round() as u8,
        (val * 100.0).round() as u8,
    );
    let testo_hsl = format!(
        "{}°, {}%, {}%",
        h_hsl.round() as u16 % 360,
        (s_hsl * 100.0).round() as u8,
        (l_hsl * 100.0).round() as u8,
    );

    let griglia_modelli = column![
        row![
            scheda_valore_modello("RGB", testo_rgb),
            scheda_valore_modello("CMYK", testo_cmyk),
        ]
        .spacing(6)
        .width(Length::Fixed(LARGHEZZA_PICKER)),
        row![
            scheda_valore_modello("HSV", testo_hsv),
            scheda_valore_modello("HSL", testo_hsl),
        ]
        .spacing(6)
        .width(Length::Fixed(LARGHEZZA_PICKER)),
    ]
    .spacing(6)
    .width(Length::Fixed(LARGHEZZA_PICKER));

    blocco_picker
        .push(scheda_hex)
        .push(griglia_modelli)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversione_rgb_hsv_hsl_cmyk_corrisponde_a_valori_noti() {
        // Campione #eb4034 -> RGB(235, 64, 52)
        let (h, s, v) = rgb_to_hsv(235, 64, 52);
        assert_eq!(h.round() as u16, 4);
        assert_eq!((s * 100.0).round() as u8, 78);
        assert_eq!((v * 100.0).round() as u8, 92);

        let (hl, sl, ll) = rgb_to_hsl(235, 64, 52);
        assert_eq!(hl.round() as u16, 4);
        assert_eq!((sl * 100.0).round() as u8, 82);
        assert_eq!((ll * 100.0).round() as u8, 56);

        let (c, m, y, k) = rgb_to_cmyk(235, 64, 52);
        assert_eq!((c * 100.0).round() as u8, 0);
        assert_eq!((m * 100.0).round() as u8, 73);
        assert_eq!((y * 100.0).round() as u8, 78);
        assert_eq!((k * 100.0).round() as u8, 8);

        assert_eq!(hsv_to_rgb(h, s, v), (235, 64, 52));
    }

    #[test]
    fn roundtrip_primari_e_acromatici() {
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), (255, 0, 0));
        assert_eq!(hsv_to_rgb(120.0, 1.0, 1.0), (0, 255, 0));
        assert_eq!(hsv_to_rgb(240.0, 1.0, 1.0), (0, 0, 255));
        assert_eq!(hsv_to_rgb(180.0, 0.0, 1.0), (255, 255, 255));
        assert_eq!(hsv_to_rgb(180.0, 0.0, 0.0), (0, 0, 0));
        assert_eq!(rgb_to_cmyk(0, 0, 0), (0.0, 0.0, 0.0, 1.0));
    }
}

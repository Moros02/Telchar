//! Conversioni pt <-> px e geometria dello scorrimento continuo. Funzioni pure.
//!
//! px = pt * (dpi / 72) * (zoom_milli / 1000). Le coordinate di SyncTeX e della UI hanno
//! l'origine in alto a sinistra; il sistema nativo PDF ha l'origine in basso a sinistra
//! (vedi `ui_y_to_pdf_y` / `pdf_y_to_ui_y`).

use crate::PageSize;
use std::ops::Range;

pub const DPI_BASE: f32 = 96.0;
pub const PUNTI_PER_POLLICE: f32 = 72.0;

pub const ZOOM_MILLI_100: u32 = 1000;
pub const ZOOM_MILLI_MIN: u32 = 500;
pub const ZOOM_MILLI_MAX: u32 = 3000;
pub const ZOOM_MILLI_PASSO: u32 = 250;

/// Margine attorno alla pila di pagine.
pub const MARGINE_PX: f32 = 8.0;
/// Spazio verticale tra due pagine.
pub const SPAZIO_PAGINE_PX: f32 = 8.0;

pub fn zoom_to_milli(zoom: f32) -> u32 {
    (zoom * 1000.0).round().max(0.0) as u32
}

pub fn zoom_in(zoom_milli: u32) -> u32 {
    (zoom_milli + ZOOM_MILLI_PASSO).min(ZOOM_MILLI_MAX)
}

pub fn zoom_out(zoom_milli: u32) -> u32 {
    zoom_milli.saturating_sub(ZOOM_MILLI_PASSO).max(ZOOM_MILLI_MIN)
}

pub fn px_per_pt(zoom_milli: u32, dpi: f32) -> f32 {
    dpi / PUNTI_PER_POLLICE * (zoom_milli as f32 / 1000.0)
}

pub fn pt_to_px(pt: f32, zoom_milli: u32, dpi: f32) -> f32 {
    pt * px_per_pt(zoom_milli, dpi)
}

pub fn px_to_pt(px: f32, zoom_milli: u32, dpi: f32) -> f32 {
    px / px_per_pt(zoom_milli, dpi)
}

/// Dimensioni in pixel (arrotondate) della pagina: le stesse usate dal rendering e dal layout.
pub fn page_size_px(size: PageSize, zoom_milli: u32, dpi: f32) -> (f32, f32) {
    (
        pt_to_px(size.width_pt, zoom_milli, dpi).round().max(1.0),
        pt_to_px(size.height_pt, zoom_milli, dpi).round().max(1.0),
    )
}

/// Da y con origine in alto (UI/SyncTeX) a y con origine in basso (PDF nativo).
pub fn ui_y_to_pdf_y(y_top_pt: f32, page_height_pt: f32) -> f32 {
    page_height_pt - y_top_pt
}

/// Da y con origine in basso (PDF nativo) a y con origine in alto (UI/SyncTeX).
pub fn pdf_y_to_ui_y(y_pdf_pt: f32, page_height_pt: f32) -> f32 {
    page_height_pt - y_pdf_pt
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageHit {
    pub page: usize,
    /// Coordinate in pixel relative all'angolo in alto a sinistra della pagina.
    pub x_px: f32,
    pub y_px: f32,
}

/// Pila verticale di pagine (scorrimento continuo). Coordinate in pixel nel contenuto
/// dello scrollable, origine in alto a sinistra, pagine centrate orizzontalmente.
#[derive(Debug, Clone, PartialEq)]
pub struct PageLayout {
    zoom_milli: u32,
    dimensioni: Vec<(f32, f32)>,
    cime: Vec<f32>,
    larghezza_max: f32,
    altezza_totale: f32,
}

impl PageLayout {
    pub fn new(pages: &[PageSize], zoom_milli: u32) -> Self {
        let dimensioni: Vec<(f32, f32)> = pages
            .iter()
            .map(|p| page_size_px(*p, zoom_milli, DPI_BASE))
            .collect();
        let mut cime = Vec::with_capacity(dimensioni.len());
        let mut y = MARGINE_PX;
        for (i, (_, h)) in dimensioni.iter().enumerate() {
            cime.push(y);
            y += *h;
            if i + 1 < dimensioni.len() {
                y += SPAZIO_PAGINE_PX;
            }
        }
        let larghezza_max = dimensioni.iter().fold(0.0_f32, |m, (w, _)| m.max(*w));
        Self {
            zoom_milli,
            dimensioni,
            cime,
            larghezza_max,
            altezza_totale: y + MARGINE_PX,
        }
    }

    pub fn zoom_milli(&self) -> u32 {
        self.zoom_milli
    }

    pub fn len(&self) -> usize {
        self.dimensioni.len()
    }

    pub fn is_empty(&self) -> bool {
        self.dimensioni.is_empty()
    }

    pub fn total_height(&self) -> f32 {
        self.altezza_totale
    }

    pub fn total_width(&self) -> f32 {
        self.larghezza_max + 2.0 * MARGINE_PX
    }

    /// Massimo offset verticale raggiungibile con una vista alta `view_h`.
    pub fn max_scroll(&self, view_h: f32) -> f32 {
        (self.altezza_totale - view_h).max(0.0)
    }

    pub fn page_size_px(&self, page: usize) -> Option<(f32, f32)> {
        self.dimensioni.get(page).copied()
    }

    pub fn page_top(&self, page: usize) -> Option<f32> {
        self.cime.get(page).copied()
    }

    pub fn page_left(&self, page: usize) -> Option<f32> {
        let (w, _) = self.dimensioni.get(page)?;
        Some(MARGINE_PX + (self.larghezza_max - w) / 2.0)
    }

    fn fondo(&self, page: usize) -> f32 {
        self.cime[page] + self.dimensioni[page].1
    }

    /// Pagina "corrente" per l'offset dato: l'ultima la cui cima non e' oltre `y`.
    pub fn page_at_offset(&self, y: f32) -> Option<usize> {
        if self.is_empty() {
            return None;
        }
        Some(self.cime.iter().rposition(|t| *t <= y).unwrap_or(0))
    }

    /// Pagine che intersecano `[offset_y, offset_y + view_h)`.
    pub fn visible_range(&self, offset_y: f32, view_h: f32) -> Range<usize> {
        let n = self.len();
        let inizio = (0..n).find(|&i| self.fondo(i) > offset_y).unwrap_or(n);
        let limite = offset_y + view_h;
        let fine = (inizio..n).find(|&i| self.cime[i] >= limite).unwrap_or(n);
        inizio..fine
    }

    /// Pagine visibili piu' `buffer` pagine adiacenti per lato.
    pub fn buffered_range(&self, offset_y: f32, view_h: f32, buffer: usize) -> Range<usize> {
        let n = self.len();
        if n == 0 {
            return 0..0;
        }
        let visibili = self.visible_range(offset_y, view_h);
        let base = if visibili.is_empty() {
            let p = self.page_at_offset(offset_y).unwrap_or(0);
            p..p + 1
        } else {
            visibili
        };
        base.start.saturating_sub(buffer)..(base.end + buffer).min(n)
    }

    /// Hit-test nel contenuto dello scrollable: pagina colpita e coordinate locali.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<PageHit> {
        let i = self.cime.iter().rposition(|t| *t <= y)?;
        let (w, h) = self.dimensioni[i];
        let top = self.cime[i];
        if y >= top + h {
            return None;
        }
        let left = self.page_left(i)?;
        if x < left || x >= left + w {
            return None;
        }
        Some(PageHit {
            page: i,
            x_px: x - left,
            y_px: y - top,
        })
    }

    /// Offset verticale che porta il punto `y_px` (locale alla pagina) a circa un terzo
    /// dall'alto della vista, limitato all'intervallo scorrevole.
    pub fn scroll_offset_for(&self, page: usize, y_px: f32, view_h: f32) -> Option<f32> {
        let top = self.page_top(page)?;
        let voluto = top + y_px - view_h / 3.0;
        Some(voluto.clamp(0.0, self.max_scroll(view_h)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} != {b}");
    }

    fn quadrate(n: usize) -> Vec<PageSize> {
        vec![
            PageSize {
                width_pt: 72.0,
                height_pt: 72.0
            };
            n
        ]
    }

    #[test]
    fn roundtrip_su_zoom_e_dpi() {
        for &zoom in &[500_u32, 750, 1000, 1500, 2000, 3000] {
            for &dpi in &[72.0_f32, 96.0, 144.0] {
                let px = pt_to_px(123.0, zoom, dpi);
                close(px_to_pt(px, zoom, dpi), 123.0);
            }
        }
    }

    #[test]
    fn a_96_dpi_un_pollice_sono_96_px() {
        close(pt_to_px(72.0, 1000, 96.0), 96.0);
        close(pt_to_px(72.0, 1000, 72.0), 72.0);
    }

    #[test]
    fn zoom_raddoppia_i_pixel() {
        let a = pt_to_px(100.0, 1000, 96.0);
        let b = pt_to_px(100.0, 2000, 96.0);
        close(b, 2.0 * a);
    }

    #[test]
    fn dimensioni_pagina_arrotondate() {
        let a4 = PageSize {
            width_pt: 595.0,
            height_pt: 842.0,
        };
        assert_eq!(page_size_px(a4, 1000, 96.0), (793.0, 1123.0));
    }

    #[test]
    fn zoom_milli_e_limiti() {
        assert_eq!(zoom_to_milli(1.25), 1250);
        assert_eq!(zoom_in(2900), ZOOM_MILLI_MAX);
        assert_eq!(zoom_in(1000), 1250);
        assert_eq!(zoom_out(600), ZOOM_MILLI_MIN);
        assert_eq!(zoom_out(1000), 750);
    }

    #[test]
    fn conversione_origine_y() {
        close(ui_y_to_pdf_y(100.0, 842.0), 742.0);
        close(pdf_y_to_ui_y(ui_y_to_pdf_y(100.0, 842.0), 842.0), 100.0);
    }

    #[test]
    fn layout_posizioni_e_altezza_totale() {
        let l = PageLayout::new(&quadrate(3), 1000);
        assert_eq!(l.len(), 3);
        assert_eq!(l.page_top(0), Some(8.0));
        assert_eq!(l.page_top(1), Some(112.0));
        assert_eq!(l.page_top(2), Some(216.0));
        assert_eq!(l.page_top(3), None);
        assert_eq!(l.total_height(), 320.0);
        assert_eq!(l.total_width(), 112.0);
        assert_eq!(l.max_scroll(100.0), 220.0);
        assert_eq!(l.max_scroll(1000.0), 0.0);
    }

    #[test]
    fn layout_vuoto() {
        let l = PageLayout::new(&[], 1000);
        assert!(l.is_empty());
        assert_eq!(l.visible_range(0.0, 100.0), 0..0);
        assert_eq!(l.buffered_range(0.0, 100.0, 1), 0..0);
        assert_eq!(l.page_at_offset(0.0), None);
        assert_eq!(l.hit_test(10.0, 10.0), None);
        assert_eq!(l.total_height(), 16.0);
    }

    #[test]
    fn pagine_visibili() {
        let l = PageLayout::new(&quadrate(3), 1000);
        assert_eq!(l.visible_range(0.0, 50.0), 0..1);
        assert_eq!(l.visible_range(0.0, 105.0), 0..1);
        assert_eq!(l.visible_range(100.0, 20.0), 0..2);
        assert_eq!(l.visible_range(110.0, 10.0), 1..2);
        assert_eq!(l.visible_range(0.0, 1000.0), 0..3);
        assert_eq!(l.visible_range(5000.0, 100.0), 3..3);
    }

    #[test]
    fn pagine_con_buffer() {
        let l = PageLayout::new(&quadrate(3), 1000);
        assert_eq!(l.buffered_range(0.0, 50.0, 1), 0..2);
        assert_eq!(l.buffered_range(100.0, 20.0, 1), 0..3);
        assert_eq!(l.buffered_range(110.0, 10.0, 1), 0..3);
        assert_eq!(l.buffered_range(5000.0, 100.0, 1), 1..3);
    }

    #[test]
    fn pagina_all_offset() {
        let l = PageLayout::new(&quadrate(3), 1000);
        assert_eq!(l.page_at_offset(-5.0), Some(0));
        assert_eq!(l.page_at_offset(0.0), Some(0));
        assert_eq!(l.page_at_offset(150.0), Some(1));
        assert_eq!(l.page_at_offset(9999.0), Some(2));
    }

    #[test]
    fn hit_test_coordinate_locali() {
        let l = PageLayout::new(&quadrate(3), 1000);
        let hit = l.hit_test(18.0, 120.0).unwrap();
        assert_eq!(hit.page, 1);
        close(hit.x_px, 10.0);
        close(hit.y_px, 8.0);
    }

    #[test]
    fn hit_test_fuori_dalle_pagine() {
        let l = PageLayout::new(&quadrate(3), 1000);
        assert_eq!(l.hit_test(18.0, 106.0), None); // spazio tra pagine
        assert_eq!(l.hit_test(18.0, 4.0), None); // margine superiore
        assert_eq!(l.hit_test(18.0, 316.0), None); // margine inferiore
        assert_eq!(l.hit_test(4.0, 50.0), None); // margine sinistro
        assert_eq!(l.hit_test(104.0, 50.0), None); // oltre il bordo destro
    }

    #[test]
    fn pagine_strette_sono_centrate() {
        let pagine = [
            PageSize {
                width_pt: 72.0,
                height_pt: 72.0,
            },
            PageSize {
                width_pt: 36.0,
                height_pt: 72.0,
            },
        ];
        let l = PageLayout::new(&pagine, 1000);
        close(l.page_left(0).unwrap(), 8.0);
        close(l.page_left(1).unwrap(), 32.0);
        let hit = l.hit_test(40.0, 130.0).unwrap();
        assert_eq!(hit.page, 1);
        close(hit.x_px, 8.0);
        assert_eq!(l.hit_test(20.0, 130.0), None);
    }

    #[test]
    fn offset_di_scorrimento_verso_un_punto() {
        let l = PageLayout::new(&quadrate(3), 1000);
        close(l.scroll_offset_for(1, 0.0, 30.0).unwrap(), 102.0);
        close(l.scroll_offset_for(0, 0.0, 300.0).unwrap(), 0.0);
        close(l.scroll_offset_for(2, 96.0, 300.0).unwrap(), 20.0);
        assert_eq!(l.scroll_offset_for(9, 0.0, 30.0), None);
    }

    #[test]
    fn il_layout_cresce_con_lo_zoom() {
        let a = PageLayout::new(&quadrate(2), 1000);
        let b = PageLayout::new(&quadrate(2), 2000);
        assert!(b.total_height() > a.total_height());
        assert_eq!(b.zoom_milli(), 2000);
    }
}

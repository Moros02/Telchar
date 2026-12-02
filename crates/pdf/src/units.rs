/// Larghezza in pixel della pagina a zoom 100%.
pub const LARGHEZZA_BASE_PX: f32 = 750.0;

pub fn pt_to_px(pt: f32, page_width_pt: f32, zoom: f32) -> f32 {
    pt * (LARGHEZZA_BASE_PX * zoom / page_width_pt)
}

pub fn px_to_pt(px: f32, page_width_pt: f32, zoom: f32) -> f32 {
    px / (LARGHEZZA_BASE_PX * zoom / page_width_pt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_su_tutto_l_intervallo_di_zoom() {
        for &zoom in &[0.5_f32, 0.75, 1.0, 1.5, 2.0, 3.0] {
            let px = pt_to_px(123.0, 595.0, zoom);
            assert!((px_to_pt(px, 595.0, zoom) - 123.0).abs() < 1e-3);
        }
    }

    #[test]
    fn larghezza_pagina_a_zoom_100() {
        assert!((pt_to_px(595.0, 595.0, 1.0) - LARGHEZZA_BASE_PX).abs() < 1e-3);
    }

    #[test]
    fn zoom_raddoppia_i_pixel() {
        let a = pt_to_px(100.0, 595.0, 1.0);
        let b = pt_to_px(100.0, 595.0, 2.0);
        assert!((b - 2.0 * a).abs() < 1e-3);
    }
}

//! Rendering di una singola pagina con pdfium. Nessun I/O su file (invariante I1):
//! il documento viene aperto da un buffer in memoria dal worker.

use crate::units::{page_size_px, DPI_BASE};
use crate::PageSize;
use pdfium_render::prelude::{PdfDocument, PdfRenderConfig, Pdfium};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

/// Pagina rasterizzata. I pixel sono condivisi (`Arc`): clonare e' economico.
#[derive(Clone)]
pub struct PdfPageData {
    pub width: u32,
    pub height: u32,
    /// Pixel RGBA, 4 byte per pixel.
    pub pixels: Arc<[u8]>,
}

// Debug manuale: evita di stampare megabyte di pixel.
impl fmt::Debug for PdfPageData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfPageData")
            .field("size", &(self.width, self.height))
            .field("bytes", &self.pixels.len())
            .finish()
    }
}

/// Larghezza di rasterizzazione in pixel: identica a quella usata dal layout.
pub fn larghezza_render_px(size: PageSize, zoom_milli: u32) -> i32 {
    page_size_px(size, zoom_milli, DPI_BASE).0 as i32
}

/// Cerca pdfium accanto all'eseguibile (invariante I10), poi nella cartella corrente
/// (utile con `cargo run`), infine tra le librerie di sistema. Va chiamata una sola volta.
pub fn collega_pdfium() -> Result<Pdfium, String> {
    let mut cartelle: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cartelle.push(dir.to_path_buf());
        }
    }
    cartelle.push(PathBuf::from("./"));

    for dir in &cartelle {
        let libreria = Pdfium::pdfium_platform_library_name_at_path(dir);
        if let Ok(bindings) = Pdfium::bind_to_library(libreria) {
            return Ok(Pdfium::new(bindings));
        }
    }

    Pdfium::bind_to_system_library()
        .map(Pdfium::new)
        .map_err(|e| {
            format!("pdfium non trovato ({e}). Copia pdfium.dll accanto all'eseguibile o a Cargo.toml.")
        })
}

/// Dimensioni in punti di ogni pagina.
pub fn page_sizes(documento: &PdfDocument<'_>) -> Result<Vec<PageSize>, String> {
    let pagine = documento.pages();
    let totale = pagine.len() as usize;
    if totale == 0 {
        return Err("Il PDF non contiene pagine".into());
    }
    (0..totale)
        .map(|i| {
            pagine
                .get(i as u16)
                .map(|p| PageSize {
                    width_pt: p.width().value,
                    height_pt: p.height().value,
                })
                .map_err(|e| format!("Pagina {} non leggibile: {e}", i + 1))
        })
        .collect()
}

pub fn render_page(
    documento: &PdfDocument<'_>,
    page: usize,
    zoom_milli: u32,
) -> Result<PdfPageData, String> {
    let pagine = documento.pages();
    let totale = pagine.len() as usize;
    if page >= totale {
        return Err(format!(
            "Pagina {} fuori intervallo ({totale} pagine)",
            page + 1
        ));
    }
    let pagina_pdf = pagine
        .get(page as u16)
        .map_err(|e| format!("Pagina {} non leggibile: {e}", page + 1))?;
    let size = PageSize {
        width_pt: pagina_pdf.width().value,
        height_pt: pagina_pdf.height().value,
    };
    let config = PdfRenderConfig::new().set_target_width(larghezza_render_px(size, zoom_milli));
    let bitmap = pagina_pdf
        .render_with_config(&config)
        .map_err(|e| format!("Rendering fallito: {e}"))?;

    Ok(PdfPageData {
        width: bitmap.width() as u32,
        height: bitmap.height() as u32,
        pixels: Arc::from(bitmap.as_rgba_bytes()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn larghezza_coerente_con_il_layout() {
        let a4 = PageSize {
            width_pt: 595.0,
            height_pt: 842.0,
        };
        for &zoom in &[500_u32, 1000, 1250, 3000] {
            let (w, _) = page_size_px(a4, zoom, DPI_BASE);
            assert_eq!(larghezza_render_px(a4, zoom), w as i32);
        }
        assert_eq!(larghezza_render_px(a4, 1000), 793);
    }

    #[test]
    fn debug_non_stampa_i_pixel() {
        let d = PdfPageData {
            width: 2,
            height: 1,
            pixels: Arc::from(vec![0_u8; 8]),
        };
        let s = format!("{d:?}");
        assert!(s.contains("bytes"));
        assert!(!s.contains("[0, 0"));
    }
}

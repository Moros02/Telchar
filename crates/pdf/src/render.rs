//! Rendering delle pagine PDF con pdfium (libreria dinamica `pdfium.dll`).
//!
//! Il PDF viene letto per intero in RAM (`Arc<Vec<u8>>`): pdfium non tiene mai
//! aperto il file su disco, quindi pdflatex puo' sovrascriverlo senza errori di
//! condivisione su Windows. Il rendering gira in `spawn_blocking`.

use crate::units::LARGHEZZA_BASE_PX;
use pdfium_render::prelude::{PdfRenderConfig, Pdfium};
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// pdfium non e' pensato per istanze sovrapposte (init/destroy globali):
/// serializziamo tutto il lavoro.
static LOCK_PDFIUM: Mutex<()> = Mutex::new(());

#[derive(Clone)]
pub struct PdfPageData {
    pub width: u32,
    pub height: u32,
    /// Pixel RGBA, 4 byte per pixel.
    pub pixels: Vec<u8>,
    /// Indice della pagina renderizzata (0-based).
    pub pagina: usize,
    pub totale: usize,
    /// Zoom richiesto, serve a scartare risultati superati.
    pub zoom: f32,
}

// Debug manuale: evita di stampare megabyte di pixel.
impl fmt::Debug for PdfPageData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfPageData")
            .field("size", &(self.width, self.height))
            .field("pagina", &self.pagina)
            .field("totale", &self.totale)
            .field("zoom", &self.zoom)
            .finish()
    }
}

/// Legge il PDF da disco e renderizza `pagina`. Restituisce anche i byte in RAM,
/// riusati per i cambi di pagina/zoom senza toccare di nuovo il disco.
pub async fn carica_e_renderizza(
    path: PathBuf,
    pagina: usize,
    zoom: f32,
) -> Result<(Arc<Vec<u8>>, PdfPageData), String> {
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|e| format!("Impossibile leggere {}: {e}", path.display()))?;
    let bytes = Arc::new(bytes);
    let dati = render_da_memoria(Arc::clone(&bytes), pagina, zoom).await?;
    Ok((bytes, dati))
}

pub async fn render_da_memoria(
    bytes: Arc<Vec<u8>>,
    pagina: usize,
    zoom: f32,
) -> Result<PdfPageData, String> {
    tokio::task::spawn_blocking(move || render_sincrono(&bytes, pagina, zoom))
        .await
        .map_err(|e| format!("Thread di rendering interrotto: {e}"))?
}

/// Cerca pdfium.dll accanto all'eseguibile, poi nella cartella corrente
/// (utile con `cargo run`), infine tra le librerie di sistema.
fn collega_pdfium() -> Result<Pdfium, String> {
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

fn render_sincrono(bytes: &[u8], pagina: usize, zoom: f32) -> Result<PdfPageData, String> {
    let _guard = LOCK_PDFIUM.lock().unwrap_or_else(|e| e.into_inner());

    let pdfium = collega_pdfium()?;
    let documento = pdfium
        .load_pdf_from_byte_slice(bytes, None)
        .map_err(|e| format!("PDF non valido: {e}"))?;

    let pagine = documento.pages();
    let totale = pagine.len() as usize;
    if totale == 0 {
        return Err("Il PDF non contiene pagine".into());
    }

    let indice = pagina.min(totale - 1);
    let pagina_pdf = pagine
        .get(indice as u16)
        .map_err(|e| format!("Pagina {} non leggibile: {e}", indice + 1))?;

    let larghezza = (LARGHEZZA_BASE_PX * zoom).round() as i32;
    let config = PdfRenderConfig::new().set_target_width(larghezza);
    let bitmap = pagina_pdf
        .render_with_config(&config)
        .map_err(|e| format!("Rendering fallito: {e}"))?;

    Ok(PdfPageData {
        width: bitmap.width() as u32,
        height: bitmap.height() as u32,
        pixels: bitmap.as_rgba_bytes(),
        pagina: indice,
        totale,
        zoom,
    })
}

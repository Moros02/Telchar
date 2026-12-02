//! Rendering PDF con pdfium. Nessuna dipendenza dalla GUI.
//! Rendering PDF con pdfium su thread dedicato. Nessuna dipendenza dalla GUI.

pub mod cache;
pub mod render;
pub mod units;
pub mod worker;

pub use cache::{PageCache, PageKey};
pub use render::PdfPageData;
pub use worker::PdfWorker;

use std::sync::Arc;
use telchar_core::PdfLocation;

/// Ricevitore degli eventi del worker.
pub type EventReceiver = tokio::sync::mpsc::Receiver<PdfEvent>;

/// Dimensione di una pagina in punti tipografici (1/72 di pollice).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSize {
    pub width_pt: f32,
    pub height_pt: f32,
}

#[derive(Debug, Clone)]
pub struct PdfInfo {
    pub pages: Vec<PageSize>,
}

impl PdfInfo {
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
}

#[derive(Debug)]
#[non_exhaustive]
pub enum PdfRequest {
    /// Sostituisce il documento corrente e svuota la cache (invariante I1: PDF in RAM).
    Load {
        generation: u64,
        bytes: Arc<[u8]>,
    },
    Render {
        generation: u64,
        page: usize,
        zoom_milli: u32,
    },
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum PdfEvent {
    Loaded {
        generation: u64,
        info: PdfInfo,
    },
    Rendered {
        generation: u64,
        page: usize,
        zoom_milli: u32,
        data: PdfPageData,
    },
    Failed {
        generation: u64,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct PdfOverlay {
    pub rect: PdfLocation,
    /// Durata dell'overlay in millisecondi dalla sua creazione; `None` = permanente.
    pub expires_ms: Option<u64>,
}
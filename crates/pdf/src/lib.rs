//! Rendering PDF con pdfium. Nessuna dipendenza dalla GUI.

pub mod render;
pub mod units;

pub use render::{carica_e_renderizza, render_da_memoria, PdfPageData};

use std::sync::Arc;
use telchar_core::PdfLocation;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSize {
    pub width_pt: f32,
    pub height_pt: f32,
}

#[derive(Debug, Clone)]
pub struct PdfInfo {
    pub pages: Vec<PageSize>,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum PdfRequest {
    Load {
        generation: u64,
        bytes: Arc<Vec<u8>>,
    },
    Render {
        generation: u64,
        page: usize,
        zoom: f32,
    },
}

#[derive(Debug)]
#[non_exhaustive]
pub enum PdfEvent {
    Loaded { generation: u64, info: PdfInfo },
    Rendered { generation: u64, data: PdfPageData },
    Failed { generation: u64, message: String },
}

#[derive(Debug, Clone)]
pub struct PdfOverlay {
    pub rect: PdfLocation,
    pub expires_ms: Option<u64>,
}

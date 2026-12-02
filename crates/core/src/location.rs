use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLocation {
    pub file: PathBuf,
    pub line: usize,           // 1-based
    pub column: Option<usize>, // 0-based, byte
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfLocation {
    pub page: usize, // 0-based
    pub x_pt: f32,
    pub y_pt: f32,
    pub width_pt: f32,
    pub height_pt: f32,
}

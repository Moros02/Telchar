#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiagnosticSource {
    #[default]
    TexLog,
    Lsp,
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub severity: Severity,
    /// File relativo alla cartella della radice, senza "./". `None` se il log non lo dice.
    pub file: Option<String>,
    pub line: usize, // 1-based
    pub message: String,
    /// Offset in byte, nella riga, dove TeX si e' fermato (da `l.N ...`).
    pub column: Option<usize>, // 0-based, byte
    pub source: DiagnosticSource,
    /// Righe di contesto `l.N ...` del log (anche su due righe).
    pub context: Option<String>,
}

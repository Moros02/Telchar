#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// Origine di una diagnostica. `TexLog` e' la diagnostica della build (autorevole);
/// `Lsp` e' quella "live" di texlab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiagnosticSource {
    #[default]
    TexLog,
    Lsp,
}

impl DiagnosticSource {
    /// `true` se proviene dal log della compilazione.
    pub fn is_build(self) -> bool {
        self == DiagnosticSource::TexLog
    }

    /// `true` se proviene dal language server.
    pub fn is_lsp(self) -> bool {
        self == DiagnosticSource::Lsp
    }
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

fn normalizza(file: &str) -> String {
    let file = file.replace('\\', "/");
    file.strip_prefix("./").unwrap_or(&file).to_string()
}

fn stesso_file(a: &Option<String>, b: &Option<String>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => normalizza(x) == normalizza(y),
        (None, None) => true,
        _ => false,
    }
}

/// Fonde le diagnostiche della build con quelle live dell'LSP.
///
/// - Quelle della build sono autorevoli: restano tutte e vengono per prime, nell'ordine dato.
/// - Quelle LSP seguono, ordinate per (file, riga). Una diagnostica LSP e' scartata se la build ha
///   gia' segnalato la stessa gravita' sullo stesso file e sulla stessa riga, o se e' un doppione
///   (stessa riga e stesso messaggio) di un'altra diagnostica LSP.
pub fn merge_diagnostics(build: &[Diagnostic], lsp: &[Diagnostic]) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = build.to_vec();
    let mut live: Vec<Diagnostic> = Vec::new();

    for d in lsp {
        let gia_nella_build = build
            .iter()
            .any(|b| b.line == d.line && b.severity == d.severity && stesso_file(&b.file, &d.file));
        let doppione = live
            .iter()
            .any(|l| l.line == d.line && l.message == d.message && stesso_file(&l.file, &d.file));
        if !gia_nella_build && !doppione {
            live.push(d.clone());
        }
    }

    live.sort_by(|a, b| {
        (a.file.as_deref().unwrap_or(""), a.line).cmp(&(b.file.as_deref().unwrap_or(""), b.line))
    });
    out.extend(live);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(
        severity: Severity,
        file: Option<&str>,
        line: usize,
        message: &str,
        source: DiagnosticSource,
    ) -> Diagnostic {
        Diagnostic {
            severity,
            file: file.map(str::to_string),
            line,
            message: message.to_string(),
            column: None,
            source,
            context: None,
        }
    }

    fn build(file: &str, line: usize, severity: Severity) -> Diagnostic {
        d(severity, Some(file), line, "build", DiagnosticSource::TexLog)
    }

    fn live(file: &str, line: usize, severity: Severity, msg: &str) -> Diagnostic {
        d(severity, Some(file), line, msg, DiagnosticSource::Lsp)
    }

    #[test]
    fn origine_della_diagnostica() {
        assert!(DiagnosticSource::TexLog.is_build());
        assert!(!DiagnosticSource::TexLog.is_lsp());
        assert!(DiagnosticSource::Lsp.is_lsp());
        assert_eq!(DiagnosticSource::default(), DiagnosticSource::TexLog);
    }

    #[test]
    fn la_build_viene_per_prima_e_resta_intera() {
        let b = vec![build("main.tex", 9, Severity::Error), build("main.tex", 2, Severity::Warning)];
        let l = vec![live("main.tex", 1, Severity::Warning, "x")];
        let m = merge_diagnostics(&b, &l);
        assert_eq!(m.len(), 3);
        assert!(m[0].source.is_build() && m[0].line == 9);
        assert!(m[1].source.is_build() && m[1].line == 2);
        assert!(m[2].source.is_lsp());
    }

    #[test]
    fn scarta_la_lsp_se_la_build_ha_gia_segnalato_lo_stesso() {
        let b = vec![build("main.tex", 5, Severity::Error)];
        let l = vec![
            live("./main.tex", 5, Severity::Error, "stesso errore"),
            live("main.tex", 6, Severity::Error, "altra riga"),
        ];
        let m = merge_diagnostics(&b, &l);
        assert_eq!(m.len(), 2);
        assert_eq!(m[1].line, 6);
    }

    #[test]
    fn una_gravita_diversa_non_e_un_doppione() {
        let b = vec![build("main.tex", 5, Severity::Warning)];
        let l = vec![live("main.tex", 5, Severity::Error, "errore live")];
        assert_eq!(merge_diagnostics(&b, &l).len(), 2);
    }

    #[test]
    fn file_diversi_non_si_confondono() {
        let b = vec![build("main.tex", 5, Severity::Error)];
        let l = vec![live("sez/intro.tex", 5, Severity::Error, "altro file")];
        assert_eq!(merge_diagnostics(&b, &l).len(), 2);
    }

    #[test]
    fn doppioni_lsp_rimossi_e_ordinamento_per_file_e_riga() {
        let l = vec![
            live("b.tex", 3, Severity::Warning, "w"),
            live("a.tex", 9, Severity::Warning, "w"),
            live("a.tex", 2, Severity::Warning, "w"),
            live("a.tex", 2, Severity::Warning, "w"),
        ];
        let m = merge_diagnostics(&[], &l);
        let chiavi: Vec<(&str, usize)> = m
            .iter()
            .map(|d| (d.file.as_deref().unwrap_or(""), d.line))
            .collect();
        assert_eq!(chiavi, vec![("a.tex", 2), ("a.tex", 9), ("b.tex", 3)]);
    }

    #[test]
    fn input_vuoti() {
        assert!(merge_diagnostics(&[], &[]).is_empty());
    }
}

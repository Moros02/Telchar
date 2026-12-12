use crate::paths::{normalize_path, resolve_in};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// Origine di una diagnostica. `TexLog` e' la diagnostica della build (autorevole);
/// `Lsp` e' quella "live" di texlab; `Spelling` quella ortografica/grammaticale (ltex-ls).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiagnosticSource {
    #[default]
    TexLog,
    Lsp,
    /// Aggiunta in M5 (additiva): le diagnostiche ortografiche non si fondono con quelle della build.
    Spelling,
}

impl DiagnosticSource {
    /// `true` se proviene dal log della compilazione.
    pub fn is_build(self) -> bool {
        self == DiagnosticSource::TexLog
    }

    /// `true` se proviene dal language server dei comandi (texlab).
    pub fn is_lsp(self) -> bool {
        self == DiagnosticSource::Lsp
    }

    /// `true` se proviene dal correttore ortografico/grammaticale.
    pub fn is_spelling(self) -> bool {
        self == DiagnosticSource::Spelling
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub severity: Severity,
    /// Percorso del file. Dopo [`resolve_files`] (build) o l'assegnazione da parte dell'app (LSP)
    /// e' **assoluto e normalizzato**; il parser del log lo produce relativo (senza "./").
    /// `None` se il log non lo dice.
    pub file: Option<PathBuf>,
    pub line: usize, // 1-based
    pub message: String,
    /// Offset in byte, nella riga, dove TeX si e' fermato (da `l.N ...`).
    pub column: Option<usize>, // 0-based, byte
    pub source: DiagnosticSource,
    /// Righe di contesto `l.N ...` del log (anche su due righe).
    pub context: Option<String>,
}

/// Rende assoluti e normalizzati i percorsi relativi delle diagnostiche rispetto a `base`
/// (la cartella da cui e' partito TeX, cioe' `Project::dir()`).
pub fn resolve_files(diagnostics: &mut [Diagnostic], base: &Path) {
    for d in diagnostics {
        if let Some(f) = d.file.as_mut() {
            *f = resolve_in(base, f);
        }
    }
}

fn stesso_file(a: &Option<PathBuf>, b: &Option<PathBuf>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => normalize_path(x) == normalize_path(y),
        (None, None) => true,
        _ => false,
    }
}

/// Fonde le diagnostiche della build con quelle live (LSP, ortografia).
///
/// - Quelle della build sono autorevoli: restano tutte e vengono per prime, nell'ordine dato.
/// - Quelle live seguono, ordinate per (file, riga). Una diagnostica `Lsp` e' scartata se la build
///   ha gia' segnalato la stessa gravita' sullo stesso file e sulla stessa riga; le `Spelling` non
///   si confrontano con la build. In ogni caso e' scartato un doppione (stessa riga e stesso
///   messaggio) di un'altra diagnostica live.
pub fn merge_diagnostics(build: &[Diagnostic], lsp: &[Diagnostic]) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = build.to_vec();
    let mut live: Vec<Diagnostic> = Vec::new();

    for d in lsp {
        let gia_nella_build = !d.source.is_spelling()
            && build.iter().any(|b| {
                b.line == d.line && b.severity == d.severity && stesso_file(&b.file, &d.file)
            });
        let doppione = live.iter().any(|l| {
            l.line == d.line && l.message == d.message && stesso_file(&l.file, &d.file)
        });
        if !gia_nella_build && !doppione {
            live.push(d.clone());
        }
    }

    live.sort_by(|a, b| (a.file.as_deref(), a.line).cmp(&(b.file.as_deref(), b.line)));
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
            file: file.map(PathBuf::from),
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

    fn orto(file: &str, line: usize, msg: &str) -> Diagnostic {
        d(Severity::Warning, Some(file), line, msg, DiagnosticSource::Spelling)
    }

    #[test]
    fn origine_della_diagnostica() {
        assert!(DiagnosticSource::TexLog.is_build());
        assert!(!DiagnosticSource::TexLog.is_lsp());
        assert!(DiagnosticSource::Lsp.is_lsp());
        assert!(DiagnosticSource::Spelling.is_spelling());
        assert!(!DiagnosticSource::Spelling.is_lsp());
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
        let chiavi: Vec<(PathBuf, usize)> = m
            .iter()
            .map(|d| (d.file.clone().unwrap_or_default(), d.line))
            .collect();
        assert_eq!(
            chiavi,
            vec![
                (PathBuf::from("a.tex"), 2),
                (PathBuf::from("a.tex"), 9),
                (PathBuf::from("b.tex"), 3)
            ]
        );
    }

    #[test]
    fn l_ortografia_non_si_confonde_con_la_build() {
        // Stessa riga e stessa gravita' di un avviso della build: l'ortografia resta.
        let b = vec![build("/p/main.tex", 5, Severity::Warning)];
        let l = vec![orto("/p/main.tex", 5, "Possibile errore [LTeX]")];
        assert_eq!(merge_diagnostics(&b, &l).len(), 2);
    }

    #[test]
    fn doppioni_ortografici_rimossi() {
        let l = vec![orto("/p/a.tex", 5, "x"), orto("/p/a.tex", 5, "x"), orto("/p/a.tex", 5, "y")];
        assert_eq!(merge_diagnostics(&[], &l).len(), 2);
    }

    #[test]
    fn percorsi_equivalenti_coincidono() {
        let b = vec![build("/p/sez/../main.tex", 5, Severity::Error)];
        let l = vec![live("/p/main.tex", 5, Severity::Error, "x")];
        assert_eq!(merge_diagnostics(&b, &l).len(), 1);
    }

    #[test]
    fn input_vuoti() {
        assert!(merge_diagnostics(&[], &[]).is_empty());
    }

    #[test]
    fn resolve_files_rende_assoluti_e_normalizzati() {
        let mut v = vec![
            d(Severity::Error, Some("main.tex"), 1, "a", DiagnosticSource::TexLog),
            d(Severity::Error, Some("sez/../cap/x.tex"), 2, "b", DiagnosticSource::TexLog),
            d(Severity::Error, Some("/abs/./y.tex"), 3, "c", DiagnosticSource::TexLog),
            d(Severity::Warning, None, 4, "d", DiagnosticSource::TexLog),
        ];
        resolve_files(&mut v, Path::new("/proj"));
        assert_eq!(v[0].file, Some(PathBuf::from("/proj/main.tex")));
        assert_eq!(v[1].file, Some(PathBuf::from("/proj/cap/x.tex")));
        assert_eq!(v[2].file, Some(PathBuf::from("/abs/y.tex")));
        assert_eq!(v[3].file, None);
    }
}

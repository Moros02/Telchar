use std::path::{Path, PathBuf};
use telchar_core::{resolve_files, Diagnostic, DiagnosticSource, Severity};

/// Righe entro cui cercare `l.N` dopo un errore.
const RIGHE_ATTESA: usize = 12;
/// Righe massime saltate dopo `Overfull/Underfull \hbox` (contenuto del box).
const RIGHE_BOX: usize = 4;

/// Ultime `n` righe del log.
pub fn tail(log: &str, n: usize) -> String {
    let righe: Vec<&str> = log.lines().collect();
    righe[righe.len().saturating_sub(n)..].join("\n")
}

/// Messaggio di biblatex quando il `.bbl` manca o non corrisponde al `.bcf`.
pub const RICHIEDE_BIBER: &str = "Please (re)run Biber";

/// `true` se il log chiede di rilanciare biber.
pub fn log_richiede_biber(log: &str) -> bool {
    log.contains(RICHIEDE_BIBER)
}

/// `true` se il log chiede un'ulteriore passata TeX (riferimenti, citazioni, biblatex).
pub fn needs_rerun(log: &str) -> bool {
    [
        "Rerun to get cross-references right",
        "Please rerun LaTeX",
        RICHIEDE_BIBER,
        "Rerun to get citations correct",
        "There were undefined references",
    ]
    .iter()
    .any(|segnale| log.contains(*segnale))
}

/// Cerca `<file>:<riga>:<messaggio>` (formato di -file-line-error).
/// Funziona per qualsiasi file (.tex, .cls, .sty, ...) e ignora i due punti
/// delle lettere di unita' Windows (`C:/...`) perche' non sono seguiti da cifre.
fn parse_errore(line: &str) -> Option<(&str, usize, &str)> {
    let mut start = 0;
    while let Some(rel) = line[start..].find(':') {
        let i = start + rel;
        let dopo = &line[i + 1..];
        let n_cifre = dopo.bytes().take_while(|b| b.is_ascii_digit()).count();
        if i > 0 && n_cifre > 0 && dopo[n_cifre..].starts_with(':') {
            let file = &line[..i];
            if file.contains('.') {
                let riga = dopo[..n_cifre].parse().ok()?;
                return Some((file, riga, dopo[n_cifre + 1..].trim()));
            }
        }
        start = i + 1;
    }
    None
}

fn normalizza_percorso(p: &str) -> String {
    p.strip_prefix("./")
        .or_else(|| p.strip_prefix(".\\"))
        .unwrap_or(p)
        .to_string()
}

/// `l.12 testo` -> `(12, "testo")`.
fn parse_contesto(line: &str) -> Option<(usize, &str)> {
    let resto = line.strip_prefix("l.")?;
    let n_cifre = resto.bytes().take_while(|b| b.is_ascii_digit()).count();
    if n_cifre == 0 {
        return None;
    }
    let riga = resto[..n_cifre].parse().ok()?;
    let dopo = &resto[n_cifre..];
    Some((riga, dopo.strip_prefix(' ').unwrap_or(dopo)))
}

/// `(pacchetto)   testo` -> `"testo"` (continuazione di un messaggio su piu' righe).
fn continuazione(line: &str) -> Option<&str> {
    let resto = line.strip_prefix('(')?;
    let chiusa = resto.find(')')?;
    let nome = &resto[..chiusa];
    if nome.is_empty()
        || !nome
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    let dopo = &resto[chiusa + 1..];
    if dopo.is_empty() || dopo.starts_with(char::is_whitespace) {
        Some(dopo.trim())
    } else {
        None
    }
}

/// Il token dopo `(` e' un percorso di file (e non testo tra parentesi)?
fn sembra_file(tok: &str) -> bool {
    if tok.is_empty() {
        return false;
    }
    if tok.starts_with("./") || tok.starts_with(".\\") || tok.starts_with('/') || tok.starts_with('\\')
    {
        return true;
    }
    let b = tok.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
    {
        return true;
    }
    match tok.rsplit_once('.') {
        Some((nome, est)) => {
            !nome.is_empty()
                && (2..=4).contains(&est.len())
                && est.bytes().all(|c| c.is_ascii_lowercase())
        }
        None => false,
    }
}

/// Righe che non contribuiscono al file-stack (messaggi, contesto d'errore, riepilogo finale).
fn riga_senza_stack(line: &str) -> bool {
    const PREFISSI: [&str; 9] = [
        "Package",
        "Class",
        "LaTeX Info",
        "LaTeX Font",
        "Document Class",
        "Output written",
        "Transcript written",
        "<",
        "!",
    ];
    PREFISSI.iter().any(|p| line.starts_with(*p))
}

/// Ogni `(` apre un elemento (file o testo), ogni `)` ne chiude uno.
fn aggiorna_stack(line: &str, stack: &mut Vec<Option<String>>) {
    for (i, c) in line.char_indices() {
        match c {
            '(' => {
                let tok = line[i + 1..]
                    .split(|ch: char| ch.is_whitespace() || ch == '(' || ch == ')')
                    .next()
                    .unwrap_or("");
                stack.push(if sembra_file(tok) {
                    Some(normalizza_percorso(tok))
                } else {
                    None
                });
            }
            ')' => {
                stack.pop();
            }
            _ => {}
        }
    }
}

fn file_corrente(stack: &[Option<String>]) -> Option<String> {
    stack.iter().rev().find_map(|e| e.clone())
}

fn diag(severity: Severity, file: Option<String>, line: usize, message: String) -> Diagnostic {
    Diagnostic {
        severity,
        file: file.map(PathBuf::from),
        line,
        message,
        column: None,
        source: DiagnosticSource::TexLog,
        context: None,
    }
}

/// Chiude un avviso se il testo accumulato contiene `on input line N`.
fn chiudi_avviso(testo: &str, file: &Option<String>) -> Option<Diagnostic> {
    let pos = testo.rfind("on input line ")?;
    let cifre: String = testo[pos + "on input line ".len()..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let riga = cifre.parse::<usize>().ok()?;
    Some(diag(
        Severity::Warning,
        file.clone(),
        riga,
        testo[..pos].trim().to_string(),
    ))
}

/// `... in paragraph at lines 10--12` / `... detected at line 7` -> prima riga.
fn riga_da_box(line: &str) -> Option<usize> {
    let pos = line.rfind(" at line")?;
    let resto = &line[pos + " at line".len()..];
    let resto = resto.strip_prefix('s').unwrap_or(resto).trim_start();
    let cifre: String = resto.chars().take_while(|c| c.is_ascii_digit()).collect();
    cifre.parse().ok()
}

/// Come [`parse_diagnostics`], ma con i percorsi gia' resi **assoluti e normalizzati** rispetto a
/// `base` (la cartella da cui e' partito TeX: `Project::dir()`).
pub fn parse_diagnostics_in(log: &str, base: &Path) -> Vec<Diagnostic> {
    let mut d = parse_diagnostics(log);
    resolve_files(&mut d, base);
    d
}

/// Estrae errori (`file:12: messaggio` e `! messaggio` + `l.12 ...`), avvisi LaTeX
/// (anche su piu' righe, terminati da `on input line N.`) e `Overfull/Underfull \hbox`.
/// Il file degli avvisi si ricava dal file-stack delle parentesi del log.
/// I percorsi restituiti sono *relativi* (senza `./`), cosi' come appaiono nel log: per averli
/// assoluti si usa [`parse_diagnostics_in`] o `telchar_core::resolve_files`.
pub fn parse_diagnostics(log: &str) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    let mut stack: Vec<Option<String>> = Vec::new();
    let mut avviso: Option<(String, Option<String>)> = None;
    let mut classico: Option<(String, usize)> = None;
    let mut attesa_contesto: Option<(usize, usize)> = None;
    let mut secondo_contesto: Option<usize> = None;
    let mut salta_box = 0usize;

    for line in log.lines() {
        classico = classico
            .take()
            .and_then(|(m, n)| n.checked_sub(1).map(|r| (m, r)));
        attesa_contesto = attesa_contesto
            .take()
            .and_then(|(i, n)| n.checked_sub(1).map(|r| (i, r)));

        // Continuazione `(pacchetto) ...` di un avviso iniziato nella riga precedente.
        if let Some((testo, file)) = avviso.take() {
            if let Some(cont) = continuazione(line) {
                let testo = format!("{testo} {cont}");
                match chiudi_avviso(&testo, &file) {
                    Some(d) => out.push(d),
                    None => avviso = Some((testo, file)),
                }
                continue;
            }
        }

        // Contesto dell'errore: `l.12 testo`.
        if let Some((n, resto)) = parse_contesto(line) {
            let indice = match classico.take() {
                Some((messaggio, _)) => {
                    out.push(diag(Severity::Error, file_corrente(&stack), n, messaggio));
                    Some(out.len() - 1)
                }
                None => attesa_contesto.take().map(|(i, _)| i),
            };
            if let Some(i) = indice {
                out[i].column = Some(resto.len());
                out[i].context = Some(line.trim_end().to_string());
            }
            secondo_contesto = indice;
            continue;
        }

        // Seconda riga del contesto (resto della riga sorgente, indentato).
        if let Some(i) = secondo_contesto.take() {
            if line.starts_with(' ') && !line.trim().is_empty() {
                if let Some(c) = out[i].context.as_mut() {
                    c.push('\n');
                    c.push_str(line.trim_end());
                }
                continue;
            }
        }

        // Contenuto del box di un Overfull/Underfull.
        if salta_box > 0 {
            salta_box = if line.trim().is_empty() { 0 } else { salta_box - 1 };
            continue;
        }

        if let Some((file, riga, msg)) = parse_errore(line) {
            out.push(diag(
                Severity::Error,
                Some(normalizza_percorso(file)),
                riga,
                msg.to_string(),
            ));
            attesa_contesto = Some((out.len() - 1, RIGHE_ATTESA));
            classico = None;
            continue;
        }

        if let Some(msg) = line.strip_prefix("! ") {
            classico = Some((msg.trim().to_string(), RIGHE_ATTESA));
            attesa_contesto = None;
            continue;
        }

        if line.starts_with("Overfull \\hbox") || line.starts_with("Underfull \\hbox") {
            if let Some(riga) = riga_da_box(line) {
                out.push(diag(
                    Severity::Warning,
                    file_corrente(&stack),
                    riga,
                    line.trim().to_string(),
                ));
            }
            salta_box = RIGHE_BOX;
            continue;
        }

        if line.contains("Warning:") {
            let file = file_corrente(&stack);
            match chiudi_avviso(line, &file) {
                Some(d) => out.push(d),
                None => avviso = Some((line.to_string(), file)),
            }
            continue;
        }

        if !riga_senza_stack(line) {
            aggiorna_stack(line, &mut stack);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errore_semplice() {
        let d = parse_diagnostics("./main.tex:12: Undefined control sequence.\nl.12 \\foo\n");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(d[0].file.as_deref(), Some(Path::new("main.tex")));
        assert_eq!(d[0].line, 12);
        assert_eq!(d[0].message, "Undefined control sequence.");
        assert_eq!(d[0].column, Some(4));
        assert_eq!(d[0].context.as_deref(), Some("l.12 \\foo"));
        assert_eq!(d[0].source, DiagnosticSource::TexLog);
    }

    #[test]
    fn errore_con_contesto_su_due_righe() {
        let d = parse_diagnostics(
            "./main.tex:12: Undefined control sequence.\nl.12 \\foo\n         bar baz\n",
        );
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].context.as_deref(), Some("l.12 \\foo\n         bar baz"));
    }

    #[test]
    fn errore_con_aiuto_prima_del_contesto() {
        let log = "./main.tex:5: LaTeX Error: Environment foo undefined.\n\nSee the LaTeX manual or LaTeX Companion for explanation.\nType  H <return>  for immediate help.\n\nl.5 \\begin{foo}\n               \n";
        let d = parse_diagnostics(log);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].line, 5);
        assert_eq!(d[0].message, "LaTeX Error: Environment foo undefined.");
        assert_eq!(d[0].column, Some(11));
        assert_eq!(d[0].context.as_deref(), Some("l.5 \\begin{foo}"));
    }

    #[test]
    fn errore_formato_classico_con_file_dallo_stack() {
        let log = "(./main.tex\n! Undefined control sequence.\n<recently read> \\foo\n\nl.12 \\foo\n         bar\n";
        let d = parse_diagnostics(log);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(d[0].file.as_deref(), Some(Path::new("main.tex")));
        assert_eq!(d[0].line, 12);
        assert_eq!(d[0].message, "Undefined control sequence.");
        assert_eq!(d[0].column, Some(4));
        assert_eq!(d[0].context.as_deref(), Some("l.12 \\foo\n         bar"));
    }

    #[test]
    fn errore_classico_senza_contesto_e_scartato() {
        assert!(parse_diagnostics("! ==> Fatal error occurred, no output PDF file produced!\n").is_empty());
    }

    #[test]
    fn errore_con_percorso_windows() {
        let d = parse_diagnostics("C:/Users/x/doc.tex:7: Missing $ inserted.");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].file.as_deref(), Some(Path::new("C:/Users/x/doc.tex")));
        assert_eq!(d[0].line, 7);
        assert_eq!(d[0].message, "Missing $ inserted.");
    }

    #[test]
    fn errore_con_prefisso_backslash() {
        let d = parse_diagnostics(".\\main.tex:3: Oops.");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].file.as_deref(), Some(Path::new("main.tex")));
        assert_eq!(d[0].line, 3);
    }

    #[test]
    fn errore_in_file_incluso() {
        let d = parse_diagnostics("./sezioni/intro.tex:5: Undefined control sequence.");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].file.as_deref(), Some(Path::new("sezioni/intro.tex")));
        assert_eq!(d[0].line, 5);
    }

    #[test]
    fn avviso_con_riga_senza_file_noto() {
        let d = parse_diagnostics(
            "LaTeX Warning: Reference `x' on page 1 undefined on input line 25.",
        );
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].severity, Severity::Warning);
        assert_eq!(d[0].file, None);
        assert_eq!(d[0].line, 25);
        assert_eq!(d[0].message, "LaTeX Warning: Reference `x' on page 1 undefined");
    }

    #[test]
    fn avviso_su_piu_righe() {
        let log = "Package hyperref Warning: Token not allowed in a PDF string (Unicode):\n(hyperref)                removing `\\gdef' on input line 5.\n";
        let d = parse_diagnostics(log);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].line, 5);
        assert_eq!(
            d[0].message,
            "Package hyperref Warning: Token not allowed in a PDF string (Unicode): removing `\\gdef'"
        );
    }

    #[test]
    fn avviso_senza_riga_e_scartato() {
        let log = "LaTeX Warning: There were undefined references.\n\nSomething else\n";
        assert!(parse_diagnostics(log).is_empty());
    }

    #[test]
    fn file_stack_multi_file() {
        let log = "(./main.tex\n(./sezioni/intro.tex\nLaTeX Warning: Reference `x' on page 1 undefined on input line 25.\n)\nLaTeX Warning: Citation `y' on page 2 undefined on input line 40.\n)\n";
        let d = parse_diagnostics(log);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].file.as_deref(), Some(Path::new("sezioni/intro.tex")));
        assert_eq!(d[0].line, 25);
        assert_eq!(d[1].file.as_deref(), Some(Path::new("main.tex")));
        assert_eq!(d[1].line, 40);
    }

    #[test]
    fn file_stack_con_pacchetti_e_parentesi_nel_testo() {
        let log = "(./main.tex (/usr/share/texlive/article.cls\nDocument Class: article 2007/10/19 v1.4h Standard LaTeX document class\n(/usr/share/texlive/size12.clo)) (see the transcript)\nLaTeX Warning: Foo on input line 3.\n";
        let d = parse_diagnostics(log);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].file.as_deref(), Some(Path::new("main.tex")));
        assert_eq!(d[0].line, 3);
    }

    #[test]
    fn parentesi_nel_contesto_non_rompono_lo_stack() {
        let log = "(./main.tex\n./main.tex:3: Oops.\nl.3 text (unclosed\nLaTeX Warning: A on input line 9.\n)\n(./b.tex\nLaTeX Warning: B on input line 1.\n)\n";
        let d = parse_diagnostics(log);
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(d[1].file.as_deref(), Some(Path::new("main.tex")));
        assert_eq!(d[2].file.as_deref(), Some(Path::new("b.tex")));
    }

    #[test]
    fn overfull_e_underfull_hbox() {
        let log = "(./main.tex\nOverfull \\hbox (12.3pt too wide) in paragraph at lines 10--12\n[]\\OT1/cmr/m/n/10 Lorem (ipsum\n\nUnderfull \\hbox (badness 10000) detected at line 7\n)\n";
        let d = parse_diagnostics(log);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].severity, Severity::Warning);
        assert_eq!(d[0].file.as_deref(), Some(Path::new("main.tex")));
        assert_eq!(d[0].line, 10);
        assert_eq!(
            d[0].message,
            "Overfull \\hbox (12.3pt too wide) in paragraph at lines 10--12"
        );
        assert_eq!(d[1].line, 7);
        assert_eq!(d[1].file.as_deref(), Some(Path::new("main.tex")));
    }

    #[test]
    fn vbox_non_e_segnalato() {
        let log = "Underfull \\vbox (badness 10000) has occurred while \\output is active\n";
        assert!(parse_diagnostics(log).is_empty());
    }

    #[test]
    fn log_vuoto() {
        assert!(parse_diagnostics("").is_empty());
    }

    #[test]
    fn log_troncato() {
        assert!(parse_diagnostics("./main.tex:12").is_empty());
        assert!(parse_diagnostics("./main.tex:").is_empty());
        assert!(parse_diagnostics("LaTeX Warning: Qualcosa on input line ").is_empty());
    }

    #[test]
    fn righe_irrilevanti_ignorate() {
        let log = "This is pdfTeX, Version 3.14159265\nOutput written on main.pdf (1 page, 1234 bytes).\n";
        assert!(parse_diagnostics(log).is_empty());
    }

    #[test]
    fn errori_e_avvisi_in_ordine() {
        let log = "./a.tex:1: Errore uno.\nLaTeX Warning: Avviso due on input line 9.\n./a.tex:4: Errore tre.\n";
        let d = parse_diagnostics(log);
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].line, 1);
        assert_eq!(d[1].severity, Severity::Warning);
        assert_eq!(d[2].line, 4);
    }

    #[test]
    fn percorsi_assoluti_con_la_cartella_base() {
        let log = "(./main.tex\n(./sezioni/intro.tex\nLaTeX Warning: Foo on input line 25.\n)\n./sezioni/../main.tex:3: Oops.\n";
        let d = parse_diagnostics_in(log, Path::new("/proj"));
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].file, Some(PathBuf::from("/proj/sezioni/intro.tex")));
        assert_eq!(d[1].file, Some(PathBuf::from("/proj/main.tex")));
        assert_eq!(d[1].line, 3);
    }

    #[test]
    fn tail_ultime_righe() {
        assert_eq!(tail("a\nb\nc", 2), "b\nc");
        assert_eq!(tail("a\nb", 10), "a\nb");
        assert_eq!(tail("", 3), "");
    }

    #[test]
    fn needs_rerun_riconosce_i_segnali_latex() {
        assert!(needs_rerun(
            "LaTeX Warning: Label(s) may have changed. Rerun to get cross-references right.\n"
        ));
        assert!(needs_rerun(
            "LaTeX Warning: Citation(s) may have changed.\n(LaTeX)                Rerun to get citations correct.\n"
        ));
    }

    #[test]
    fn needs_rerun_riconosce_i_warning_di_biblatex() {
        assert!(needs_rerun("Package biblatex Warning: Please rerun LaTeX.\n"));
        assert!(needs_rerun(
            "Package biblatex Warning: Please (re)run Biber on the file:\n(biblatex)                main\n(biblatex)                and rerun LaTeX afterwards.\n"
        ));
    }

    #[test]
    fn needs_rerun_riconosce_i_riferimenti_non_risolti() {
        assert!(needs_rerun("LaTeX Warning: There were undefined references.\n"));
    }

    #[test]
    fn needs_rerun_negativo() {
        assert!(!needs_rerun("Output written on main.pdf (1 page, 1234 bytes).\n"));
        assert!(!needs_rerun(
            "LaTeX Warning: Reference `x' on page 1 undefined on input line 5.\n"
        ));
        assert!(!needs_rerun(""));
    }

    #[test]
    fn richiesta_di_biber_dal_log() {
        assert!(log_richiede_biber(
            "Package biblatex Warning: Please (re)run Biber on the file:\n"
        ));
        assert!(!log_richiede_biber("Package biblatex Warning: Please rerun LaTeX.\n"));
        assert!(!log_richiede_biber(""));
    }
}

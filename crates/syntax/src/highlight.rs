//! Tokenizzatore lessicale riga-per-riga per l'evidenziazione sintattica LaTeX
//! in stile TeXstudio (funzioni pure, nessuna dipendenza dalla GUI).
//!
//! Traccia lo stato matematico tra righe consecutive (`$...$`, `$$...$$`, `\(...\)`, `\[...\]`,
//! `\begin{equation}` / `\begin{align}` / ecc.), oltre a `\begin`/`\end`, `\\`, `&`,
//! comandi strutturali, parentesi e commenti `%`.

use crate::lexical::is_math_environment;
use std::ops::Range;

/// Categoria semantica di uno span sintattico sulla riga.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyntaxTokenKind {
    /// Testo ordinario del documento.
    Text,
    /// Contenuto in modalita' matematica (`$...$`, `\[...\]`, `\begin{equation}`...).
    MathText,
    /// Delimitatori matematici (`$`, `$$`, `\(`, `\)`, `\[`, `\]`).
    MathDelimiter,
    /// Comandi LaTeX all'interno della modalita' matematica (`\alpha`, `\frac`, `\sum`...).
    MathCommand,
    /// Comandi di inizio e fine ambiente (`\begin`, `\end`).
    EnvCommand,
    /// Nome dell'ambiente dentro `\begin{nome}` o `\end{nome}`.
    EnvName,
    /// Comandi di struttura e riferimento (`\section`, `\usepackage`, `\label`, `\ref`, `\cite`...).
    StructureCommand,
    /// Altri comandi LaTeX generici (`\textbf`, `\emph`, `\item`...).
    Command,
    /// Interruzione di riga LaTeX (`\\` e `\\*`).
    LineBreak,
    /// Caratteri speciali e di allineamento (`&`, `~`, `#`, `^`, `_`, `\$`, `\%`...).
    SpecialChar,
    /// Parentesi graffe e quadre (`{`, `}`, `[`, `]`).
    Braces,
    /// Commento (`%` fino a fine riga).
    Comment,
}

/// Intervallo (in byte UTF-8 nella riga) associato a una categoria sintattica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenSpan {
    pub range: Range<usize>,
    pub kind: SyntaxTokenKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum MathDelimiterState {
    #[default]
    None,
    InlineDollar,
    DisplayDollar,
    Paren,
    Bracket,
}

/// Stato lessicale propagato dalla fine di una riga all'inizio della successiva.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HighlightLineState {
    math_delim: MathDelimiterState,
    math_env_depth: usize,
}

impl HighlightLineState {
    /// `true` se il punto corrente si trova in modalita' matematica (delimitatori o ambiente).
    pub fn is_math(&self) -> bool {
        self.math_delim != MathDelimiterState::None || self.math_env_depth > 0
    }
}

fn is_command_letter(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'@'
}

fn is_structure_command(name: &str) -> bool {
    matches!(
        name,
        "documentclass"
            | "LoadClass"
            | "LoadClassWithOptions"
            | "usepackage"
            | "RequirePackage"
            | "RequirePackageWithOptions"
            | "part"
            | "chapter"
            | "section"
            | "subsection"
            | "subsubsection"
            | "paragraph"
            | "subparagraph"
            | "label"
            | "ref"
            | "eqref"
            | "pageref"
            | "autoref"
            | "cref"
            | "Cref"
            | "cite"
            | "citep"
            | "citet"
            | "citeauthor"
            | "citeyear"
            | "autocite"
            | "textcite"
            | "bibliography"
            | "bibliographystyle"
            | "addbibresource"
            | "input"
            | "include"
            | "includeonly"
            | "subfile"
            | "import"
            | "subimport"
            | "title"
            | "author"
            | "date"
            | "maketitle"
            | "tableofcontents"
            | "listoffigures"
            | "listoftables"
            | "appendix"
            | "newcommand"
            | "renewcommand"
            | "providecommand"
            | "DeclareMathOperator"
            | "newenvironment"
            | "renewenvironment"
    )
}

fn push_span(out: &mut Vec<TokenSpan>, start: usize, end: usize, kind: SyntaxTokenKind) {
    if start >= end {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.kind == kind && last.range.end == start {
            last.range.end = end;
            return;
        }
    }
    out.push(TokenSpan {
        range: start..end,
        kind,
    });
}

/// Tokenizza una singola riga aggiornando `state` per la riga successiva.
pub fn tokenize_line(line: &str, state: &mut HighlightLineState) -> Vec<TokenSpan> {
    if line.trim().is_empty() {
        // Un `$` o `$$` aperto non attraversa una riga vuota (fine paragrafo TeX).
        state.math_delim = MathDelimiterState::None;
        if line.is_empty() {
            return Vec::new();
        }
        let kind = if state.is_math() {
            SyntaxTokenKind::MathText
        } else {
            SyntaxTokenKind::Text
        };
        return vec![TokenSpan {
            range: 0..line.len(),
            kind,
        }];
    }

    let b = line.as_bytes();
    let len = b.len();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < len {
        match b[i] {
            // Commento `%`: copre tutto il resto della riga.
            b'%' => {
                push_span(&mut out, i, len, SyntaxTokenKind::Comment);
                break;
            }

            // Delimitatori matematici `$` e `$$`.
            b'$' => {
                if i + 1 < len && b[i + 1] == b'$' {
                    push_span(&mut out, i, i + 2, SyntaxTokenKind::MathDelimiter);
                    state.math_delim = match state.math_delim {
                        MathDelimiterState::DisplayDollar => MathDelimiterState::None,
                        MathDelimiterState::None => MathDelimiterState::DisplayDollar,
                        altro => altro,
                    };
                    i += 2;
                } else {
                    push_span(&mut out, i, i + 1, SyntaxTokenKind::MathDelimiter);
                    state.math_delim = match state.math_delim {
                        MathDelimiterState::InlineDollar => MathDelimiterState::None,
                        MathDelimiterState::None => MathDelimiterState::InlineDollar,
                        altro => altro,
                    };
                    i += 1;
                }
            }

            // Sequenze che iniziano con `\`.
            b'\\' => {
                let Some(&next) = b.get(i + 1) else {
                    push_span(&mut out, i, i + 1, SyntaxTokenKind::Command);
                    break;
                };

                // Interruzione di riga `\\` o `\\*`
                if next == b'\\' {
                    let end = if i + 2 < len && b[i + 2] == b'*' {
                        i + 3
                    } else {
                        i + 2
                    };
                    push_span(&mut out, i, end, SyntaxTokenKind::LineBreak);
                    i = end;
                    continue;
                }

                // Delimitatori matematici `\(` `\)` `\[` `\]`
                match next {
                    b'(' => {
                        push_span(&mut out, i, i + 2, SyntaxTokenKind::MathDelimiter);
                        if state.math_delim == MathDelimiterState::None {
                            state.math_delim = MathDelimiterState::Paren;
                        }
                        i += 2;
                        continue;
                    }
                    b')' => {
                        push_span(&mut out, i, i + 2, SyntaxTokenKind::MathDelimiter);
                        if state.math_delim == MathDelimiterState::Paren {
                            state.math_delim = MathDelimiterState::None;
                        }
                        i += 2;
                        continue;
                    }
                    b'[' => {
                        push_span(&mut out, i, i + 2, SyntaxTokenKind::MathDelimiter);
                        if state.math_delim == MathDelimiterState::None {
                            state.math_delim = MathDelimiterState::Bracket;
                        }
                        i += 2;
                        continue;
                    }
                    b']' => {
                        push_span(&mut out, i, i + 2, SyntaxTokenKind::MathDelimiter);
                        if state.math_delim == MathDelimiterState::Bracket {
                            state.math_delim = MathDelimiterState::None;
                        }
                        i += 2;
                        continue;
                    }
                    _ => {}
                }

                // Comandi alfabetici `\nome` o `\nome*`
                if is_command_letter(next) {
                    let mut j = i + 1;
                    while j < len && is_command_letter(b[j]) {
                        j += 1;
                    }
                    let cmd_name = &line[i + 1..j];
                    let cmd_end = if j < len && b[j] == b'*' { j + 1 } else { j };

                    if cmd_name == "begin" || cmd_name == "end" {
                        let is_begin = cmd_name == "begin";
                        push_span(&mut out, i, cmd_end, SyntaxTokenKind::EnvCommand);
                        i = cmd_end;

                        // Eventuali spazi tra `\begin` e `{`
                        let ws_start = i;
                        while i < len && matches!(b[i], b' ' | b'\t') {
                            i += 1;
                        }
                        if i > ws_start {
                            let ws_kind = if state.is_math() {
                                SyntaxTokenKind::MathText
                            } else {
                                SyntaxTokenKind::Text
                            };
                            push_span(&mut out, ws_start, i, ws_kind);
                        }

                        // Argomento `{nome_ambiente}` (anche incompleto durante la digitazione):
                        // il nome dell'ambiente mantiene sempre `EnvName`, indipendentemente
                        // dallo stato matematico attivo o dall'aggiornamento di `math_env_depth`.
                        if i < len && b[i] == b'{' {
                            push_span(&mut out, i, i + 1, SyntaxTokenKind::Braces);
                            i += 1;
                            let name_start = i;
                            while i < len && !matches!(b[i], b'}' | b'{' | b'\\' | b'%') {
                                i += 1;
                            }
                            let env_name = &line[name_start..i];
                            push_span(&mut out, name_start, i, SyntaxTokenKind::EnvName);

                            if i < len && b[i] == b'}' {
                                push_span(&mut out, i, i + 1, SyntaxTokenKind::Braces);
                                i += 1;
                                let trimmed_env = env_name.trim();
                                if !trimmed_env.is_empty() && is_math_environment(trimmed_env) {
                                    if is_begin {
                                        state.math_env_depth += 1;
                                    } else {
                                        state.math_env_depth =
                                            state.math_env_depth.saturating_sub(1);
                                    }
                                }
                            }
                        }
                    } else if is_structure_command(cmd_name) {
                        push_span(&mut out, i, cmd_end, SyntaxTokenKind::StructureCommand);
                        i = cmd_end;
                    } else {
                        let kind = if state.is_math() {
                            SyntaxTokenKind::MathCommand
                        } else {
                            SyntaxTokenKind::Command
                        };
                        push_span(&mut out, i, cmd_end, kind);
                        i = cmd_end;
                    }
                } else {
                    // Simbolo escapato di un carattere: `\$`, `\%`, `\&`, `\{`, `\}`, `\,`, `\ `...
                    // `next` e' un byte ASCII o primo byte UTF-8: avanziamo fino al prossimo char boundary.
                    let mut end = i + 2;
                    while end < len && !line.is_char_boundary(end) {
                        end += 1;
                    }
                    push_span(&mut out, i, end, SyntaxTokenKind::SpecialChar);
                    i = end;
                }
            }

            // Caratteri speciali TeX (`&`, `~`, `#`, `^`, `_`).
            b'&' | b'~' | b'#' | b'^' | b'_' => {
                push_span(&mut out, i, i + 1, SyntaxTokenKind::SpecialChar);
                i += 1;
            }

            // Parentesi graffe e quadre.
            b'{' | b'}' | b'[' | b']' => {
                push_span(&mut out, i, i + 1, SyntaxTokenKind::Braces);
                i += 1;
            }

            // Sequenza di testo ordinario o testo matematico.
            _ => {
                let start = i;
                i += 1;
                while i < len
                    && !matches!(
                        b[i],
                        b'%' | b'$' | b'\\' | b'&' | b'~' | b'#' | b'^' | b'_' | b'{' | b'}' | b'[' | b']'
                    )
                {
                    i += 1;
                }
                let kind = if state.is_math() {
                    SyntaxTokenKind::MathText
                } else {
                    SyntaxTokenKind::Text
                };
                push_span(&mut out, start, i, kind);
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokenizza_testo<'a>(
        line: &'a str,
        state: &mut HighlightLineState,
    ) -> Vec<(&'a str, SyntaxTokenKind)> {
        tokenize_line(line, state)
            .into_iter()
            .map(|s| (&line[s.range], s.kind))
            .collect()
    }

    #[test]
    fn evidenzia_begin_end_e_nome_ambiente() {
        let mut st = HighlightLineState::default();
        let tok = tokenizza_testo(r"\begin{equation}", &mut st);
        assert_eq!(
            tok,
            vec![
                (r"\begin", SyntaxTokenKind::EnvCommand),
                ("{", SyntaxTokenKind::Braces),
                ("equation", SyntaxTokenKind::EnvName),
                ("}", SyntaxTokenKind::Braces),
            ]
        );
        assert!(st.is_math());

        let interno = tokenizza_testo(r"  x + \alpha = 0 \\", &mut st);
        assert_eq!(
            interno,
            vec![
                ("  x + ", SyntaxTokenKind::MathText),
                (r"\alpha", SyntaxTokenKind::MathCommand),
                (" = 0 ", SyntaxTokenKind::MathText),
                (r"\\", SyntaxTokenKind::LineBreak),
            ]
        );

        let fine = tokenizza_testo(r"\end{equation}", &mut st);
        assert_eq!(
            fine,
            vec![
                (r"\end", SyntaxTokenKind::EnvCommand),
                ("{", SyntaxTokenKind::Braces),
                ("equation", SyntaxTokenKind::EnvName),
                ("}", SyntaxTokenKind::Braces),
            ]
        );
        assert!(!st.is_math());
    }

    #[test]
    fn evidenzia_ambiente_matematico_asterisco_e_singola_riga() {
        let mut st = HighlightLineState::default();
        let tok = tokenizza_testo(r"\begin{equation*}E = mc^2\end{equation*}", &mut st);
        assert_eq!(
            tok,
            vec![
                (r"\begin", SyntaxTokenKind::EnvCommand),
                ("{", SyntaxTokenKind::Braces),
                ("equation*", SyntaxTokenKind::EnvName),
                ("}", SyntaxTokenKind::Braces),
                ("E = mc", SyntaxTokenKind::MathText),
                ("^", SyntaxTokenKind::SpecialChar),
                ("2", SyntaxTokenKind::MathText),
                (r"\end", SyntaxTokenKind::EnvCommand),
                ("{", SyntaxTokenKind::Braces),
                ("equation*", SyntaxTokenKind::EnvName),
                ("}", SyntaxTokenKind::Braces),
            ]
        );
        assert!(!st.is_math());
    }

    #[test]
    fn evidenzia_begin_durante_autocompletamento() {
        let mut st_parziale = HighlightLineState::default();
        let parziale = tokenizza_testo(r"\begin{eq}", &mut st_parziale);
        assert_eq!(
            parziale,
            vec![
                (r"\begin", SyntaxTokenKind::EnvCommand),
                ("{", SyntaxTokenKind::Braces),
                ("eq", SyntaxTokenKind::EnvName),
                ("}", SyntaxTokenKind::Braces),
            ]
        );
        assert!(!st_parziale.is_math());

        let mut st_completo = HighlightLineState::default();
        let completo = tokenizza_testo(r"\begin{equation}", &mut st_completo);
        assert_eq!(
            completo,
            vec![
                (r"\begin", SyntaxTokenKind::EnvCommand),
                ("{", SyntaxTokenKind::Braces),
                ("equation", SyntaxTokenKind::EnvName),
                ("}", SyntaxTokenKind::Braces),
            ]
        );
        assert!(st_completo.is_math());
    }

    #[test]
    fn evidenzia_delimitatori_matematici_inline_e_display() {
        let mut st = HighlightLineState::default();
        let tok = tokenizza_testo(r"Testo $a + \beta$ e \[c^2\] fine", &mut st);
        assert_eq!(
            tok,
            vec![
                ("Testo ", SyntaxTokenKind::Text),
                ("$", SyntaxTokenKind::MathDelimiter),
                ("a + ", SyntaxTokenKind::MathText),
                (r"\beta", SyntaxTokenKind::MathCommand),
                ("$", SyntaxTokenKind::MathDelimiter),
                (" e ", SyntaxTokenKind::Text),
                (r"\[", SyntaxTokenKind::MathDelimiter),
                ("c", SyntaxTokenKind::MathText),
                ("^", SyntaxTokenKind::SpecialChar),
                ("2", SyntaxTokenKind::MathText),
                (r"\]", SyntaxTokenKind::MathDelimiter),
                (" fine", SyntaxTokenKind::Text),
            ]
        );
        assert!(!st.is_math());
    }

    #[test]
    fn dollaro_escapato_non_apre_matematica() {
        let mut st = HighlightLineState::default();
        let tok = tokenizza_testo(r"Costa \$50 e \textbf{ok}", &mut st);
        assert_eq!(
            tok,
            vec![
                ("Costa ", SyntaxTokenKind::Text),
                (r"\$", SyntaxTokenKind::SpecialChar),
                ("50 e ", SyntaxTokenKind::Text),
                (r"\textbf", SyntaxTokenKind::Command),
                ("{", SyntaxTokenKind::Braces),
                ("ok", SyntaxTokenKind::Text),
                ("}", SyntaxTokenKind::Braces),
            ]
        );
        assert!(!st.is_math());
    }

    #[test]
    fn tabelle_interruzioni_e_commenti() {
        let mut st = HighlightLineState::default();
        let tok = tokenizza_testo(r"a & b \\* % commento $x$", &mut st);
        assert_eq!(
            tok,
            vec![
                ("a ", SyntaxTokenKind::Text),
                ("&", SyntaxTokenKind::SpecialChar),
                (" b ", SyntaxTokenKind::Text),
                (r"\\*", SyntaxTokenKind::LineBreak),
                (" ", SyntaxTokenKind::Text),
                ("% commento $x$", SyntaxTokenKind::Comment),
            ]
        );
    }

    #[test]
    fn utf8_e_confini_validi() {
        let mut st = HighlightLineState::default();
        let riga = "È à € $x + \\gamma$ % èòà";
        let spans = tokenize_line(riga, &mut st);
        let mut prev = 0;
        for s in spans {
            assert_eq!(s.range.start, prev);
            assert!(riga.is_char_boundary(s.range.start));
            assert!(riga.is_char_boundary(s.range.end));
            prev = s.range.end;
        }
        assert_eq!(prev, riga.len());
    }
}

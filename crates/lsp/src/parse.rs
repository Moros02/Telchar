//! Conversione delle risposte LSP (JSON) nei tipi di `telchar-core`. Funzioni pure.
//! Righe LSP 0-based -> 1-based; `character` UTF-16 -> colonna in byte quando il testo e' noto.

use crate::encoding::{line_text, utf16_to_byte_col};
use crate::uri::uri_to_path;
use serde_json::Value;
use telchar_core::{
    nest_by_level, CompletionCandidate, CompletionCategory, Diagnostic, DiagnosticSource,
    OutlineSymbol, Severity, SourceLocation, SymbolKind,
};

fn position(v: &Value) -> Option<(usize, usize)> {
    Some((
        v.get("line")?.as_u64()? as usize,
        v.get("character")?.as_u64()? as usize,
    ))
}

fn range_start(range: &Value) -> Option<(usize, usize)> {
    position(range.get("start")?)
}

// ------------------------------------------------------------------------------ outline

/// Tipo di simbolo ricavato dalla riga sorgente (piu' affidabile dei `SymbolKind` numerici di
/// texlab): `\section{..}`, `\label{..}`, `\begin{..}`...
pub fn classify_line(line: &str) -> Option<SymbolKind> {
    let mut resto = line;
    while let Some(i) = resto.find('\\') {
        let dopo = &resto[i + 1..];
        let nome: String = dopo.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        let kind = match nome.as_str() {
            "part" => Some(SymbolKind::Part),
            "chapter" => Some(SymbolKind::Chapter),
            "section" => Some(SymbolKind::Section),
            "subsection" => Some(SymbolKind::SubSection),
            "subsubsection" => Some(SymbolKind::SubSubSection),
            "paragraph" | "subparagraph" => Some(SymbolKind::Paragraph),
            "label" => Some(SymbolKind::Label),
            "begin" => Some(SymbolKind::Environment),
            _ => None,
        };
        if kind.is_some() {
            return kind;
        }
        resto = dopo;
    }
    None
}

/// Come `classify_line`, ma se la riga contiene `\label{nome}` il simbolo e' una label
/// (una riga puo' avere sia `\section` sia `\label`).
pub fn classify_symbol(line: &str, name: &str) -> Option<SymbolKind> {
    if !name.is_empty() && line.contains(&format!("\\label{{{name}}}")) {
        return Some(SymbolKind::Label);
    }
    classify_line(line)
}

/// Ripiego sul `SymbolKind` numerico LSP (Module = 2, Constant = 14).
fn kind_from_lsp(kind: Option<u64>) -> SymbolKind {
    match kind {
        Some(2) => SymbolKind::Section,
        Some(14) => SymbolKind::Label,
        _ => SymbolKind::Other,
    }
}

fn nome_o_segnaposto(nome: String) -> String {
    if nome.is_empty() {
        "(senza nome)".to_string()
    } else {
        nome
    }
}

fn document_symbol(v: &Value, text: &str) -> Option<OutlineSymbol> {
    let name = v.get("name")?.as_str()?.trim().to_string();
    let range = v.get("selectionRange").or_else(|| v.get("range"))?;
    let (riga0, _) = range_start(range)?;
    let kind = classify_symbol(line_text(text, riga0), &name)
        .unwrap_or_else(|| kind_from_lsp(v.get("kind").and_then(Value::as_u64)));
    let children = v
        .get("children")
        .and_then(Value::as_array)
        .map(|c| c.iter().filter_map(|x| document_symbol(x, text)).collect())
        .unwrap_or_default();
    Some(OutlineSymbol {
        name: nome_o_segnaposto(name),
        kind,
        line: riga0 + 1,
        children,
    })
}

fn symbol_information(v: &Value, text: &str) -> Option<OutlineSymbol> {
    let name = v.get("name")?.as_str()?.trim().to_string();
    let range = v.get("location")?.get("range")?;
    let (riga0, _) = range_start(range)?;
    let kind = classify_symbol(line_text(text, riga0), &name)
        .unwrap_or_else(|| kind_from_lsp(v.get("kind").and_then(Value::as_u64)));
    Some(OutlineSymbol {
        name: nome_o_segnaposto(name),
        kind,
        line: riga0 + 1,
        children: Vec::new(),
    })
}

/// `textDocument/documentSymbol`: `DocumentSymbol[]` (gerarchico) o `SymbolInformation[]`
/// (piatto: si annida per livello di sezione). `null` = nessun simbolo.
pub fn parse_document_symbols(value: &Value, text: &str) -> Vec<OutlineSymbol> {
    let Some(voci) = value.as_array() else {
        return Vec::new();
    };
    let piatto = voci
        .first()
        .is_some_and(|v| v.get("location").is_some() && v.get("range").is_none());
    if piatto {
        nest_by_level(
            voci.iter()
                .filter_map(|v| symbol_information(v, text))
                .collect(),
        )
    } else {
        voci.iter().filter_map(|v| document_symbol(v, text)).collect()
    }
}

// ------------------------------------------------------------------------------ diagnostica

fn diagnostic(d: &Value, text: Option<&str>) -> Option<Diagnostic> {
    let severity = match d.get("severity").and_then(Value::as_u64).unwrap_or(2) {
        1 => Severity::Error,
        2 | 3 => Severity::Warning,
        _ => return None, // suggerimenti (hint): troppo rumorosi
    };
    let (riga0, carattere) = range_start(d.get("range")?)?;
    let messaggio = d.get("message")?.as_str()?.trim().to_string();
    let messaggio = match d.get("source").and_then(Value::as_str) {
        Some(s) if !s.is_empty() => format!("{messaggio} [{s}]"),
        _ => messaggio,
    };
    Some(Diagnostic {
        severity,
        file: None,
        line: riga0 + 1,
        message: messaggio,
        column: text.map(|t| utf16_to_byte_col(line_text(t, riga0), carattere)),
        source: DiagnosticSource::Lsp,
        context: None,
    })
}

/// Parametri di `textDocument/publishDiagnostics`. Il file lo compila chi chiama (dall'URI).
pub fn parse_diagnostics(params: &Value, text: Option<&str>) -> Vec<Diagnostic> {
    params
        .get("diagnostics")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|d| diagnostic(d, text)).collect())
        .unwrap_or_default()
}

// ------------------------------------------------------------------------------ completamento

/// Rimuove la sintassi snippet (`$1`, `${1:testo}`, `$0`, escape `\$ \} \\`), tenendo i
/// segnaposto come testo semplice.
pub fn strip_snippet(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '\\' if matches!(c.get(i + 1).copied(), Some('$' | '}' | '\\')) => {
                out.push(c[i + 1]);
                i += 2;
            }
            '$' => match c.get(i + 1).copied() {
                Some(d) if d.is_ascii_digit() => {
                    i += 1;
                    while c.get(i).is_some_and(|d| d.is_ascii_digit()) {
                        i += 1;
                    }
                }
                Some('{') => {
                    i += 2;
                    while c.get(i).is_some_and(|d| d.is_ascii_digit()) {
                        i += 1;
                    }
                    if c.get(i) == Some(&':') {
                        i += 1;
                    }
                    let mut profondita = 1;
                    while i < c.len() {
                        match c[i] {
                            '{' => {
                                profondita += 1;
                                out.push('{');
                            }
                            '}' => {
                                profondita -= 1;
                                if profondita == 0 {
                                    i += 1;
                                    break;
                                }
                                out.push('}');
                            }
                            altro => out.push(altro),
                        }
                        i += 1;
                    }
                }
                _ => {
                    out.push('$');
                    i += 1;
                }
            },
            altro => {
                out.push(altro);
                i += 1;
            }
        }
    }
    out
}

/// `CompletionItemKind` LSP -> categoria. Best effort: texlab non ha un mapping documentato.
fn categoria(kind: Option<u64>, label: &str) -> CompletionCategory {
    if label.starts_with('\\') {
        return CompletionCategory::Command;
    }
    match kind {
        Some(17) | Some(19) => CompletionCategory::File,
        Some(7) | Some(9) => CompletionCategory::Package,
        Some(13) => CompletionCategory::Environment,
        Some(12) | Some(21) => CompletionCategory::Label,
        Some(5) | Some(18) => CompletionCategory::Citation,
        Some(2) | Some(3) => CompletionCategory::Command,
        _ => CompletionCategory::Other,
    }
}

fn completion_item(item: &Value, text: Option<&str>) -> Option<(String, CompletionCandidate)> {
    let label = item.get("label")?.as_str()?.to_string();
    let kind = item.get("kind").and_then(Value::as_u64);
    let detail = item
        .get("detail")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|d| !d.is_empty());
    let edit = item.get("textEdit");
    let mut nuovo = edit
        .and_then(|e| e.get("newText"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            item.get("insertText")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| label.clone());
    if item.get("insertTextFormat").and_then(Value::as_u64) == Some(2) {
        nuovo = strip_snippet(&nuovo);
    }
    let replace_from = edit
        .and_then(|e| e.get("range").or_else(|| e.get("replace")))
        .and_then(range_start)
        .and_then(|(riga, ch)| text.map(|t| utf16_to_byte_col(line_text(t, riga), ch)));
    let chiave = item
        .get("sortText")
        .and_then(Value::as_str)
        .unwrap_or(&label)
        .to_string();
    let category = categoria(kind, &label);
    Some((
        chiave,
        CompletionCandidate {
            label,
            insert_text: nuovo,
            detail,
            category,
            replace_from,
        },
    ))
}

/// Risposta di `textDocument/completion`: `CompletionItem[]` o `CompletionList`. Ordinata per
/// `sortText` (poi etichetta), in modo stabile.
pub fn parse_completion(value: &Value, text: Option<&str>) -> Vec<CompletionCandidate> {
    let vuoto: &[Value] = &[];
    let voci: &[Value] = match value {
        Value::Array(a) => a.as_slice(),
        Value::Object(_) => value
            .get("items")
            .and_then(Value::as_array)
            .map_or(vuoto, Vec::as_slice),
        _ => vuoto,
    };
    let mut trovati: Vec<(String, CompletionCandidate)> = voci
        .iter()
        .filter_map(|v| completion_item(v, text))
        .collect();
    trovati.sort_by(|a, b| a.0.cmp(&b.0));
    trovati.into_iter().map(|(_, c)| c).collect()
}

// ------------------------------------------------------------------------------ definizione

/// `Location`, `Location[]` o `LocationLink[]`. `null` = nessuna definizione.
pub fn parse_definition(value: &Value) -> Vec<SourceLocation> {
    let voci: Vec<&Value> = match value {
        Value::Array(a) => a.iter().collect(),
        Value::Object(_) => vec![value],
        _ => Vec::new(),
    };
    voci.into_iter()
        .filter_map(|v| {
            let uri = v
                .get("targetUri")
                .or_else(|| v.get("uri"))
                .and_then(Value::as_str)?;
            let range = v
                .get("targetSelectionRange")
                .or_else(|| v.get("targetRange"))
                .or_else(|| v.get("range"))?;
            let (riga0, _) = range_start(range)?;
            Some(SourceLocation {
                file: uri_to_path(uri)?,
                line: riga0 + 1,
                column: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TESTO: &str = "\\section{Intro}\\label{sec:intro}\n\\begin{figure}\n\\caption{x}\n\\label{fig:a}\n\\end{figure}\n\\subsection{Dettagli}\n";

    #[test]
    fn classifica_le_righe() {
        assert_eq!(classify_line("\\section{A}"), Some(SymbolKind::Section));
        assert_eq!(classify_line("\\section*{A}"), Some(SymbolKind::Section));
        assert_eq!(classify_line("  \\subsection{A}"), Some(SymbolKind::SubSection));
        assert_eq!(classify_line("\\subsubsection{A}"), Some(SymbolKind::SubSubSection));
        assert_eq!(classify_line("\\chapter{A}"), Some(SymbolKind::Chapter));
        assert_eq!(classify_line("\\part{A}"), Some(SymbolKind::Part));
        assert_eq!(classify_line("\\paragraph{A}"), Some(SymbolKind::Paragraph));
        assert_eq!(classify_line("\\begin{figure}"), Some(SymbolKind::Environment));
        assert_eq!(classify_line("a \\\\ \\label{x}"), Some(SymbolKind::Label));
        assert_eq!(classify_line("testo normale"), None);
        assert_eq!(classify_line("\\textbf{x}"), None);
    }

    #[test]
    fn label_sulla_stessa_riga_di_una_sezione() {
        let riga = "\\section{Intro}\\label{sec:intro}";
        assert_eq!(classify_symbol(riga, "sec:intro"), Some(SymbolKind::Label));
        assert_eq!(classify_symbol(riga, "Intro"), Some(SymbolKind::Section));
        assert_eq!(classify_symbol(riga, ""), Some(SymbolKind::Section));
    }

    #[test]
    fn simboli_gerarchici() {
        let v = json!([
            {
                "name": "Intro", "kind": 2,
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 4, "character": 0}},
                "selectionRange": {"start": {"line": 0, "character": 9}, "end": {"line": 0, "character": 14}},
                "children": [
                    {
                        "name": "sec:intro", "kind": 14,
                        "range": {"start": {"line": 0, "character": 15}, "end": {"line": 0, "character": 34}},
                        "children": []
                    },
                    {
                        "name": "fig:a", "kind": 14,
                        "range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 14}}
                    }
                ]
            },
            {
                "name": "Dettagli", "kind": 2,
                "range": {"start": {"line": 5, "character": 0}, "end": {"line": 5, "character": 25}}
            }
        ]);
        let s = parse_document_symbols(&v, TESTO);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name, "Intro");
        assert_eq!(s[0].kind, SymbolKind::Section);
        assert_eq!(s[0].line, 1);
        assert_eq!(s[0].children.len(), 2);
        assert_eq!(s[0].children[0].kind, SymbolKind::Label);
        assert_eq!(s[0].children[1].line, 4);
        assert_eq!(s[1].kind, SymbolKind::SubSection);
        assert_eq!(s[1].line, 6);
    }

    #[test]
    fn simboli_piatti_si_annidano() {
        let loc = |riga: u64| {
            json!({"uri": "file:///a.tex", "range": {"start": {"line": riga, "character": 0}, "end": {"line": riga, "character": 5}}})
        };
        let v = json!([
            {"name": "Intro", "kind": 2, "location": loc(0)},
            {"name": "Dettagli", "kind": 2, "location": loc(5)},
        ]);
        let s = parse_document_symbols(&v, TESTO);
        // Sezione (livello 2) poi sottosezione (livello 3): la seconda e' figlia della prima.
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].children[0].name, "Dettagli");
    }

    #[test]
    fn simboli_nulli_o_vuoti() {
        assert!(parse_document_symbols(&Value::Null, "").is_empty());
        assert!(parse_document_symbols(&json!([]), "").is_empty());
    }

    #[test]
    fn nome_vuoto_diventa_segnaposto() {
        let v = json!([{"name": " ", "kind": 2, "range": {"start": {"line": 0, "character": 0}}}]);
        let s = parse_document_symbols(&v, "\\section{}");
        assert_eq!(s[0].name, "(senza nome)");
    }

    #[test]
    fn diagnostiche_con_colonna_in_byte() {
        let params = json!({
            "uri": "file:///a.tex",
            "diagnostics": [
                {"range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 6}},
                 "severity": 1, "message": "Undefined reference", "source": "texlab"},
                {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
                 "severity": 2, "message": "Attenzione"},
                {"range": {"start": {"line": 2, "character": 0}, "end": {"line": 2, "character": 1}},
                 "severity": 4, "message": "suggerimento"}
            ]
        });
        let d = parse_diagnostics(&params, Some("riga0\nà€x y\nz\n"));
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(d[0].line, 2);
        assert_eq!(d[0].column, Some(5)); // `à` 2 byte + `€` 3 byte
        assert_eq!(d[0].message, "Undefined reference [texlab]");
        assert_eq!(d[0].source, DiagnosticSource::Lsp);
        assert_eq!(d[0].file, None);
        assert_eq!(d[1].severity, Severity::Warning);
        assert_eq!(d[1].message, "Attenzione");
    }

    #[test]
    fn diagnostiche_senza_testo_non_hanno_colonna() {
        let params = json!({"diagnostics": [
            {"range": {"start": {"line": 0, "character": 4}}, "severity": 1, "message": "m"}
        ]});
        let d = parse_diagnostics(&params, None);
        assert_eq!(d[0].column, None);
        assert!(parse_diagnostics(&json!({}), None).is_empty());
    }

    #[test]
    fn snippet_ripulito() {
        assert_eq!(strip_snippet("foo$0"), "foo");
        assert_eq!(strip_snippet("${1:bar}baz"), "barbaz");
        assert_eq!(strip_snippet("a\\$b"), "a$b");
        assert_eq!(strip_snippet("\\begin{${1:env}}\n\t$0\n\\end{$1}"), "\\begin{env}\n\t\n\\end{}");
        assert_eq!(strip_snippet("prezzo $ 5"), "prezzo $ 5");
        assert_eq!(strip_snippet("${2}x"), "x");
        assert_eq!(strip_snippet("${1:a{b}c}"), "a{b}c");
    }

    #[test]
    fn completamento_con_text_edit_e_ordinamento() {
        let v = json!({
            "isIncomplete": false,
            "items": [
                {"label": "subsection", "kind": 3, "sortText": "02"},
                {"label": "section", "kind": 3, "sortText": "01", "detail": "Sezione",
                 "textEdit": {"newText": "section",
                              "range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}}}},
            ]
        });
        let c = parse_completion(&v, Some("x\nè\\sec\n"));
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].label, "section");
        assert_eq!(c[0].insert_text, "section");
        assert_eq!(c[0].detail.as_deref(), Some("Sezione"));
        assert_eq!(c[0].category, CompletionCategory::Command);
        assert_eq!(c[0].replace_from, Some(3)); // `è` = 2 byte, `\` = 1
        assert_eq!(c[1].label, "subsection");
        assert_eq!(c[1].replace_from, None);
    }

    #[test]
    fn completamento_come_array_e_snippet() {
        let v = json!([
            {"label": "\\frac", "insertText": "\\\\frac{${1:a}}{${2:b}}$0", "insertTextFormat": 2},
            {"label": "refs.bib", "kind": 17},
            {"label": "x"}
        ]);
        let c = parse_completion(&v, None);
        let frac = c.iter().find(|c| c.label == "\\frac").unwrap();
        assert_eq!(frac.insert_text, "\\frac{a}{b}");
        assert_eq!(frac.category, CompletionCategory::Command);
        let file = c.iter().find(|c| c.label == "refs.bib").unwrap();
        assert_eq!(file.category, CompletionCategory::File);
        assert_eq!(file.insert_text, "refs.bib");
        assert!(parse_completion(&Value::Null, None).is_empty());
    }

    #[test]
    fn categorie_dei_tipi_lsp() {
        assert_eq!(categoria(Some(18), "rossi2020"), CompletionCategory::Citation);
        assert_eq!(categoria(Some(5), "rossi2020"), CompletionCategory::Citation);
        assert_eq!(categoria(Some(14), "if"), CompletionCategory::Other);
        assert_eq!(categoria(Some(13), "figure"), CompletionCategory::Environment);
        assert_eq!(categoria(None, "\\frac"), CompletionCategory::Command);
    }

    #[test]
    fn definizione_location_e_link() {
        let loc = json!({"uri": "file:///tmp/a%20b.tex",
                         "range": {"start": {"line": 9, "character": 0}, "end": {"line": 9, "character": 3}}});
        let r = parse_definition(&loc);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].file.to_string_lossy(), "/tmp/a b.tex");
        assert_eq!(r[0].line, 10);
        assert_eq!(r[0].column, None);

        let link = json!([{"targetUri": "file:///x.bib",
                           "targetRange": {"start": {"line": 0, "character": 0}},
                           "targetSelectionRange": {"start": {"line": 3, "character": 1}}}]);
        let r = parse_definition(&link);
        assert_eq!(r[0].line, 4);
        assert_eq!(r[0].file.to_string_lossy(), "/x.bib");
    }

    #[test]
    fn definizione_nulla_o_non_file() {
        assert!(parse_definition(&Value::Null).is_empty());
        let web = json!({"uri": "http://x", "range": {"start": {"line": 0, "character": 0}}});
        assert!(parse_definition(&web).is_empty());
    }
}

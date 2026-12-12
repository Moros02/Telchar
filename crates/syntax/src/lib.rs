//! Parser sintattico incrementale LaTeX per Telchar basato su `tree-sitter` e `tree-sitter-latex`.
//!
//! Questo crate incapsula completamente i tipi C/FFI di `tree-sitter` ed espone
//! esclusivamente tipi Rust puri e `Send`, pronti per essere integrati nello stato
//! dell'applicazione GUI (`iced`) e nel motore di autocompletamento contestuale.

mod context;
mod error;
mod extractors;
pub mod highlight;
pub mod lexical;

pub use error::SyntaxError;
pub use highlight::{HighlightLineState, SyntaxTokenKind, TokenSpan};
pub use telchar_core::{CommandArgContext, DocumentZone, SyntaxContext};

use tree_sitter::{InputEdit, Parser, Point, Tree};

/// Contesto sintattico al cursore calcolato direttamente su `source` (nessun albero: vale anche
/// con codice incompleto e non dipende dalla sincronizzazione incrementale di [`SyntaxTree`]).
/// `byte_offset` e' 0-based in byte UTF-8.
pub fn context_in_text(source: &str, byte_offset: usize) -> SyntaxContext {
    lexical::analyze(source, byte_offset)
}

/// Aggiunge a `base` gli elementi di `extra` non ancora presenti, mantenendo l'ordine.
fn unisci(mut base: Vec<String>, extra: Vec<String>) -> Vec<String> {
    for e in extra {
        if !base.contains(&e) {
            base.push(e);
        }
    }
    base
}

/// Chunk di byte restituito alla callback di `tree_sitter::Parser::parse_with`
/// come valore owned (`AsRef<[u8]>`), evitando di far sfuggire riferimenti dalla closure `FnMut`.
enum LineChunk {
    Static(&'static [u8]),
    Owned(Vec<u8>),
}

impl AsRef<[u8]> for LineChunk {
    fn as_ref(&self) -> &[u8] {
        match self {
            Self::Static(slice) => slice,
            Self::Owned(vec) => vec.as_slice(),
        }
    }
}

/// Posizione nel documento espressa con riga e colonna **0-based in byte**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPosition {
    /// Indice di riga (0-based).
    pub row: usize,
    /// Offset di colonna all'interno della riga (0-based in byte).
    pub column: usize,
}

impl From<TextPosition> for Point {
    fn from(pos: TextPosition) -> Self {
        Point::new(pos.row, pos.column)
    }
}

/// Modifica incrementale del testo con intervalli espressi **0-based in byte**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    /// Offset iniziale in byte della modifica.
    pub start_byte: usize,
    /// Offset finale in byte prima della modifica.
    pub old_end_byte: usize,
    /// Offset finale in byte dopo la modifica.
    pub new_end_byte: usize,
    /// Posizione `(riga, colonna)` iniziale.
    pub start_position: TextPosition,
    /// Posizione `(riga, colonna)` finale prima della modifica.
    pub old_end_position: TextPosition,
    /// Posizione `(riga, colonna)` finale dopo della modifica.
    pub new_end_position: TextPosition,
}

impl TextEdit {
    fn to_ts_input_edit(&self) -> InputEdit {
        InputEdit {
            start_byte: self.start_byte,
            old_end_byte: self.old_end_byte,
            new_end_byte: self.new_end_byte,
            start_position: self.start_position.into(),
            old_end_position: self.old_end_position.into(),
            new_end_position: self.new_end_position.into(),
        }
    }
}

/// Albero sintattico incrementale LaTeX completamente incapsulato e `Send`.
pub struct SyntaxTree {
    parser: Parser,
    tree: Option<Tree>,
    /// Copia del testo corrente mantenuta sincronizzata per l'ispezione O(1) dei nodi CST.
    source: String,
}

impl SyntaxTree {
    /// Inizializza un nuovo parser `tree-sitter` configurato con la grammatica `tree-sitter-latex`.
    pub fn new() -> Result<Self, SyntaxError> {
        let mut parser = Parser::new();
        let language = tree_sitter_latex::LANGUAGE.into();
        parser
            .set_language(&language)
            .map_err(|err| SyntaxError::LanguageInit(err.to_string()))?;

        Ok(Self {
            parser,
            tree: None,
            source: String::new(),
        })
    }

    /// Ricostruisce l'albero sintattico da zero leggendo le righe tramite callback
    /// (inclusi i `\n` separatori tra una riga e l'altra) senza richiedere al chiamante
    /// di allocare un'unica `String` dell'intero buffer.
    pub fn parse_lines<F, S>(&mut self, line_count: usize, mut get_line: F) -> Result<(), SyntaxError>
    where
        F: FnMut(usize) -> Option<S>,
        S: AsRef<str>,
    {
        let mut lines_cache: Vec<Option<S>> = (0..line_count).map(|_| None).collect();
        let mut line_error: Option<SyntaxError> = None;

let new_tree = self.parser.parse_with_options(
            &mut |_byte: usize, position: Point| -> LineChunk {
                let row = position.row;
                let col = position.column;
                if row >= line_count || line_error.is_some() {
                    return LineChunk::Static(b"");
                }

                if lines_cache[row].is_none() {
                    match get_line(row) {
                        Some(line) => lines_cache[row] = Some(line),
                        None => {
                            line_error = Some(SyntaxError::InvalidLineIndex {
                                requested: row,
                                line_count,
                            });
                            return LineChunk::Static(b"");
                        }
                    }
                }

                let Some(ref line_ref) = lines_cache[row] else {
                    return LineChunk::Static(b"");
                };
                let bytes = line_ref.as_ref().as_bytes();

                if col < bytes.len() {
                    LineChunk::Owned(bytes[col..].to_vec())
                } else if col == bytes.len() && row + 1 < line_count {
                    LineChunk::Static(b"\n")
                } else {
                    LineChunk::Static(b"")
                }
            },
            None,
            None,
        );

        if let Some(err) = line_error {
            return Err(err);
        }

        let tree = new_tree.ok_or(SyntaxError::ParseFailed)?;

        // Ricompone il buffer interno leggendo le righe non ancora caricate in cache.
        let mut total_bytes = line_count.saturating_sub(1);
        for (row, slot) in lines_cache.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(get_line(row).ok_or(SyntaxError::InvalidLineIndex {
                    requested: row,
                    line_count,
                })?);
            }
            if let Some(ref line) = slot {
                total_bytes += line.as_ref().len();
            }
        }

        let mut rebuilt = String::with_capacity(total_bytes);
        for (row, slot) in lines_cache.iter().enumerate() {
            if row > 0 {
                rebuilt.push('\n');
            }
            if let Some(ref line) = slot {
                rebuilt.push_str(line.as_ref());
            }
        }

        self.source = rebuilt;
        self.tree = Some(tree);
        Ok(())
    }

    /// Applica una modifica incrementale [`TextEdit`] all'albero esistente (se presente)
    /// e aggiorna il CST tramite `parser.parse_with` passando il vecchio `Tree`.
    pub fn apply_edit_and_reparse<F, S>(
        &mut self,
        edit: &TextEdit,
        line_count: usize,
        mut get_line: F,
    ) -> Result<(), SyntaxError>
    where
        F: FnMut(usize) -> Option<S>,
        S: AsRef<str>,
    {
        if self.tree.is_none() {
            return self.parse_lines(line_count, get_line);
        }

        if let Some(ref mut existing_tree) = self.tree {
            existing_tree.edit(&edit.to_ts_input_edit());
        }

        let mut cached_line: Option<(usize, S)> = None;
        let mut line_error: Option<SyntaxError> = None;

        let updated_tree = self.parser.parse_with_options(
            &mut |_byte: usize, position: Point| -> LineChunk {
                let row = position.row;
                let col = position.column;
                if row >= line_count || line_error.is_some() {
                    return LineChunk::Static(b"");
                }

                let needs_fetch = match cached_line {
                    Some((cached_row, _)) => cached_row != row,
                    None => true,
                };

                if needs_fetch {
                    match get_line(row) {
                        Some(line) => cached_line = Some((row, line)),
                        None => {
                            line_error = Some(SyntaxError::InvalidLineIndex {
                                requested: row,
                                line_count,
                            });
                            return LineChunk::Static(b"");
                        }
                    }
                }

                let Some((_, ref line_ref)) = cached_line else {
                    return LineChunk::Static(b"");
                };
                let bytes = line_ref.as_ref().as_bytes();

                if col < bytes.len() {
                    LineChunk::Owned(bytes[col..].to_vec())
                } else if col == bytes.len() && row + 1 < line_count {
                    LineChunk::Static(b"\n")
                } else {
                    LineChunk::Static(b"")
                }
            },
            self.tree.as_ref(),
            None,
        );

        if let Some(err) = line_error {
            return Err(err);
        }

        let tree = updated_tree.ok_or(SyntaxError::ParseFailed)?;
        self.apply_edit_to_source(edit, line_count, &mut cached_line, &mut get_line)?;
        self.tree = Some(tree);
        Ok(())
    }

    /// Helper di comodita' per test e buffer contigui in memoria.
    pub fn parse_str(&mut self, source: &str) -> Result<(), SyntaxError> {
        let lines: Vec<&str> = source.split('\n').collect();
        self.parse_lines(lines.len(), |idx| lines.get(idx).copied())
    }

    /// Estrae il [`SyntaxContext`] completo al `byte_offset` (0-based in byte).
    pub fn context_at(&self, byte_offset: usize) -> SyntaxContext {
        lexical::analyze(&self.source, byte_offset)
    }

    /// Estrae tutti i pacchetti dichiarati in `\usepackage[...]{pkg1,pkg2}` e
    /// `\RequirePackage[...]{pkg1,pkg2}`, trimmando gli spazi ed evitando duplicati.
    ///
    /// Il risultato del CST e' integrato con una scansione lessicale del testo: se la grammatica
    /// non riconosce una dichiarazione (codice incompleto, scanner esterno assente) non si perde.
    pub fn extract_packages(&self) -> Vec<String> {
        let dal_cst = match &self.tree {
            Some(tree) => extractors::extract_packages_from_tree(tree, &self.source),
            None => Vec::new(),
        };
        unisci(dal_cst, lexical::packages(&self.source))
    }

    pub fn extract_inputs(&self) -> Vec<String> {
        let dal_cst = match self.tree.as_ref() {
            Some(tree) => extractors::extract_inputs_from_tree(tree, &self.source),
            None => Vec::new(),
        };
        unisci(dal_cst, lexical::inputs(&self.source))
    }

    pub fn extract_classes(&self) -> Vec<String> {
        let dal_cst = match self.tree.as_ref() {
            Some(tree) => extractors::extract_classes_from_tree(tree, &self.source),
            None => Vec::new(),
        };
        unisci(dal_cst, lexical::classes(&self.source))
    }

    /// Estrae tutte le chiavi dichiarate in `\label{chiave}`, senza duplicati.
    pub fn extract_labels(&self) -> Vec<String> {
        let dal_cst = match &self.tree {
            Some(tree) => extractors::extract_labels_from_tree(tree, &self.source),
            None => Vec::new(),
        };
        unisci(dal_cst, lexical::labels(&self.source))
    }

    /// Aggiorna incrementalmente `self.source` leggendo solo le righe coinvolte da `edit`.
    fn apply_edit_to_source<F, S>(
        &mut self,
        edit: &TextEdit,
        line_count: usize,
        cached_line: &mut Option<(usize, S)>,
        get_line: &mut F,
    ) -> Result<(), SyntaxError>
    where
        F: FnMut(usize) -> Option<S>,
        S: AsRef<str>,
    {
        let start_row = edit.start_position.row;
        let end_row = edit.new_end_position.row;
        let expected_inserted_len = edit.new_end_byte.saturating_sub(edit.start_byte);

        if line_count == 0 {
            self.source.clear();
            return Ok(());
        }

        if end_row < line_count
            && edit.old_end_byte <= self.source.len()
            && edit.start_byte <= edit.old_end_byte
            && self.source.is_char_boundary(edit.start_byte)
            && self.source.is_char_boundary(edit.old_end_byte)
        {
            let mut inserted = String::with_capacity(expected_inserted_len);
            let mut valid = true;

            for row in start_row..=end_row {
                let line_str = fetch_line_with_cache(row, line_count, cached_line, get_line)?;
                let col_start = if row == start_row {
                    edit.start_position.column
                } else {
                    0
                };
                let col_end = if row == end_row {
                    edit.new_end_position.column
                } else {
                    line_str.len()
                };

                if col_start <= col_end && col_end <= line_str.len() {
                    if let Some(slice) = line_str.get(col_start..col_end) {
                        inserted.push_str(slice);
                        if row < end_row {
                            inserted.push('\n');
                        }
                    } else {
                        valid = false;
                        break;
                    }
                } else {
                    valid = false;
                    break;
                }
            }

            if valid && inserted.len() == expected_inserted_len {
                self.source
                    .replace_range(edit.start_byte..edit.old_end_byte, &inserted);
                return Ok(());
            }
        }

        // Fallback sicuro in caso di coordinate non allineate: ricostruisce dalle righe.
        let mut rebuilt = String::new();
        for row in 0..line_count {
            if row > 0 {
                rebuilt.push('\n');
            }
            let line_str = fetch_line_with_cache(row, line_count, cached_line, get_line)?;
            rebuilt.push_str(line_str);
        }
        self.source = rebuilt;
        Ok(())
    }
}

fn fetch_line_with_cache<'a, F, S>(
    row: usize,
    line_count: usize,
    cached_line: &'a mut Option<(usize, S)>,
    get_line: &mut F,
) -> Result<&'a str, SyntaxError>
where
    F: FnMut(usize) -> Option<S>,
    S: AsRef<str>,
{
    let needs_fetch = match cached_line {
        Some((cached_row, _)) => *cached_row != row,
        None => true,
    };
    if needs_fetch {
        let line = get_line(row).ok_or(SyntaxError::InvalidLineIndex {
            requested: row,
            line_count,
        })?;
        *cached_line = Some((row, line));
    }

    cached_line
        .as_ref()
        .map(|(_, line)| line.as_ref())
        .ok_or(SyntaxError::InvalidLineIndex {
            requested: row,
            line_count,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send<T: Send>() {}

    #[test]
    fn syntax_tree_implementa_send() {
        assert_send::<SyntaxTree>();
    }

    #[test]
    fn zona_preamble_e_body_text() {
        let mut st = SyntaxTree::new().unwrap();
        let doc = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nTesto nel corpo.\n\\end{document}";
        st.parse_str(doc).unwrap();

        let pkg_offset = doc.find("\\usepackage").unwrap() + 4;
        assert_eq!(st.context_at(pkg_offset).zone, DocumentZone::Preamble);

        let body_offset = doc.find("Testo nel corpo").unwrap();
        assert_eq!(st.context_at(body_offset).zone, DocumentZone::BodyText);

        // Anche senza \begin{document}, la presenza di \documentclass identifica il preambolo.
        let incomplete_preamble = "\\documentclass{article}\n\\usepackage{geometry}\n";
        st.parse_str(incomplete_preamble).unwrap();
        assert_eq!(
            st.context_at(incomplete_preamble.len()).zone,
            DocumentZone::Preamble
        );
    }

    #[test]
    fn zona_math_inline_display_ambienti_e_ritorno_a_body_text() {
        let mut st = SyntaxTree::new().unwrap();
        let doc = concat!(
            "Prima $x^2$ dopo.\n",
            "Display $$y^2$$ fine.\n",
            "Parentesi \\[z^2\\] fine.\n",
            "\\begin{align*}\n  a &= b \\\\\n  c &= d\n\\end{align*}\n",
            "Ritorno al testo."
        );
        st.parse_str(doc).unwrap();

        let prima = doc.find("Prima").unwrap();
        assert_eq!(st.context_at(prima).zone, DocumentZone::BodyText);

        let inline_math = doc.find("x^2").unwrap() + 1;
        assert_eq!(st.context_at(inline_math).zone, DocumentZone::Math);

        let dopo_inline = doc.find("dopo").unwrap();
        assert_eq!(st.context_at(dopo_inline).zone, DocumentZone::BodyText);

        let double_dollar = doc.find("y^2").unwrap() + 1;
        assert_eq!(st.context_at(double_dollar).zone, DocumentZone::Math);

        let bracket_math = doc.find("z^2").unwrap() + 1;
        assert_eq!(st.context_at(bracket_math).zone, DocumentZone::Math);

        let align_star = doc.find("a &= b").unwrap();
        let align_ctx = st.context_at(align_star);
        assert_eq!(align_ctx.zone, DocumentZone::Math);
        assert_eq!(align_ctx.active_env.as_deref(), Some("align*"));

        let ritorno = doc.find("Ritorno al testo").unwrap();
        let ritorno_ctx = st.context_at(ritorno);
        assert_eq!(ritorno_ctx.zone, DocumentZone::BodyText);
        assert_eq!(ritorno_ctx.active_env, None);
    }

    #[test]
    fn zona_comment() {
        let mut st = SyntaxTree::new().unwrap();
        let doc = "Testo normale\n% commento \\alpha $x^2$\nAltro testo";
        st.parse_str(doc).unwrap();

        let in_comment = doc.find("\\alpha").unwrap();
        assert_eq!(st.context_at(in_comment).zone, DocumentZone::Comment);

        let end_of_comment = doc.find("\nAltro testo").unwrap();
        assert_eq!(st.context_at(end_of_comment).zone, DocumentZone::Comment);

        let after_comment = doc.find("Altro testo").unwrap();
        assert_eq!(st.context_at(after_comment).zone, DocumentZone::BodyText);
    }

    #[test]
    fn ambienti_annidati_e_ambiente_incompleto() {
        let mut st = SyntaxTree::new().unwrap();

        // Caso 1: ambienti annidati completi
        let complete = concat!(
            "\\begin{figure}\n",
            "  \\begin{tabular}{cc}\n",
            "    1 & 2 \\\\\n",
            "  \\end{tabular}\n",
            "\\end{figure}"
        );
        st.parse_str(complete).unwrap();
        let cell_offset = complete.find("1 & 2").unwrap();
        assert_eq!(
            st.context_at(cell_offset).active_env.as_deref(),
            Some("tabular")
        );

        // Caso 2: `\end{tabular}` non ancora scritto durante la digitazione
        let incomplete = concat!(
            "\\begin{figure}\n",
            "  \\begin{tabular}{cc}\n",
            "    1 & 2 "
        );
        st.parse_str(incomplete).unwrap();
        assert_eq!(
            st.context_at(incomplete.len()).active_env.as_deref(),
            Some("tabular")
        );
    }

    #[test]
    fn inside_arg_comandi_completi_e_incompleti() {
        let mut st = SyntaxTree::new().unwrap();

        // 1. `\begin{tabular}{` -> command: "begin", arg_index: 1
        let s1 = "\\begin{tabular}{";
        st.parse_str(s1).unwrap();
        assert_eq!(
            st.context_at(s1.len()).inside_arg,
            Some(CommandArgContext {
                command: "begin".into(),
                arg_index: 1,
            })
        );

        // 2. `\includegraphics[scale=0.5]{` -> command: "includegraphics", arg_index: 0
        let s2 = "\\includegraphics[scale=0.5]{";
        st.parse_str(s2).unwrap();
        assert_eq!(
            st.context_at(s2.len()).inside_arg,
            Some(CommandArgContext {
                command: "includegraphics".into(),
                arg_index: 0,
            })
        );

        // 3. `\eqref{eq:` -> command: "eqref", arg_index: 0
        let s3 = "\\eqref{eq:";
        st.parse_str(s3).unwrap();
        assert_eq!(
            st.context_at(s3.len()).inside_arg,
            Some(CommandArgContext {
                command: "eqref".into(),
                arg_index: 0,
            })
        );

        // 4. Secondo argomento obbligatorio in comando multi-argomento completo: `\frac{a}{b}`
        let s4 = "\\frac{a}{b}";
        st.parse_str(s4).unwrap();
        let inside_b = s4.find('b').unwrap();
        assert_eq!(
            st.context_at(inside_b).inside_arg,
            Some(CommandArgContext {
                command: "frac".into(),
                arg_index: 1,
            })
        );
    }

    #[test]
    fn aggiornamento_incrementale_identico_a_parse_da_zero() {
        let initial = concat!(
            "\\documentclass{article}\n",
            "\\begin{document}\n",
            "Testo iniziale\n",
            "\\end{document}"
        );
        // Inseriamo " $\\alpha + \\eqref{eq:1}$" alla fine della riga 2 ("Testo iniziale", col 14, byte 54).
        let insertion = " $\\alpha + \\eqref{eq:1}$";
        let start_byte = initial.find("\n\\end{document}").unwrap();
        let edit = TextEdit {
            start_byte,
            old_end_byte: start_byte,
            new_end_byte: start_byte + insertion.len(),
            start_position: TextPosition { row: 2, column: 14 },
            old_end_position: TextPosition { row: 2, column: 14 },
            new_end_position: TextPosition {
                row: 2,
                column: 14 + insertion.len(),
            },
        };

        let mut expected_doc = initial.to_string();
        expected_doc.insert_str(start_byte, insertion);

        let mut incremental = SyntaxTree::new().unwrap();
        incremental.parse_str(initial).unwrap();
        let updated_lines: Vec<&str> = expected_doc.split('\n').collect();
        incremental
            .apply_edit_and_reparse(&edit, updated_lines.len(), |idx| {
                updated_lines.get(idx).copied()
            })
            .unwrap();

        let mut fresh = SyntaxTree::new().unwrap();
        fresh.parse_str(&expected_doc).unwrap();

        for offset in 0..=expected_doc.len() {
            assert_eq!(
                incremental.context_at(offset),
                fresh.context_at(offset),
                "discrepanza di contesto all'offset {offset}"
            );
        }
    }

    #[test]
    fn estrazione_pacchetti_ed_etichette_senza_duplicati() {
        let mut st = SyntaxTree::new().unwrap();
        let doc = concat!(
            "\\documentclass{article}\n",
            "\\usepackage[utf8]{inputenc}\n",
            "\\usepackage[T1]{fontenc, amsmath, amssymb}\n",
            "\\RequirePackage{amsmath, geometry}\n",
            "\\begin{document}\n",
            "\\section{Introduzione}\\label{sec:intro}\n",
            "\\begin{equation}\\label{eq:eulero}\n",
            "  e^{i\\pi} + 1 = 0\n",
            "\\end{equation}\n",
            "\\label{sec:intro}\n",
            "\\end{document}"
        );
        st.parse_str(doc).unwrap();

        assert_eq!(
            st.extract_packages(),
            vec![
                "inputenc".to_string(),
                "fontenc".to_string(),
                "amsmath".to_string(),
                "amssymb".to_string(),
                "geometry".to_string(),
            ]
        );

        assert_eq!(
            st.extract_labels(),
            vec!["sec:intro".to_string(), "eq:eulero".to_string()]
        );
    }

    #[test]
    fn contesto_matematico_durante_la_digitazione_di_begin() {
        let doc = "\\begin{equation}\n  \\begin{ca";
        let ctx = context_in_text(doc, doc.len());
        assert_eq!(ctx.zone, DocumentZone::Math);
        assert_eq!(ctx.active_env.as_deref(), Some("equation"));
        assert_eq!(
            ctx.inside_arg,
            Some(CommandArgContext {
                command: "begin".into(),
                arg_index: 0,
            })
        );

        let mut st = SyntaxTree::new().unwrap();
        st.parse_str(doc).unwrap();
        assert_eq!(st.context_at(doc.len()), ctx);
    }

    #[test]
    fn pacchetti_trovati_anche_se_il_cst_non_li_riconosce() {
        let mut st = SyntaxTree::new().unwrap();
        st.parse_str("\\usepackage{amsmath}\n\\begin{document}\n").unwrap();
        assert!(st.extract_packages().contains(&"amsmath".to_string()));
    }
}
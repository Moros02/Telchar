//! Conversioni di posizione tra l'editor (riga 0-based, colonna in byte UTF-8) e il protocollo
//! LSP (riga 0-based, `character` in unita' UTF-16). Funzioni pure.

use crate::Range;
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LspPosition {
    pub line: u32,
    pub character: u32,
}

impl LspPosition {
    pub fn to_json(self) -> Value {
        json!({ "line": self.line, "character": self.character })
    }
}

/// Testo della riga `line` (0-based), senza `\r` finale. Riga inesistente = stringa vuota.
pub fn line_text(text: &str, line: usize) -> &str {
    let l = text.split('\n').nth(line).unwrap_or("");
    l.strip_suffix('\r').unwrap_or(l)
}

/// Colonna in byte -> unita' UTF-16. Una colonna oltre la fine si porta alla fine; una colonna
/// dentro un carattere si porta all'inizio del carattere.
pub fn byte_to_utf16_col(line: &str, col_byte: usize) -> usize {
    let mut fine = col_byte.min(line.len());
    while !line.is_char_boundary(fine) {
        fine -= 1;
    }
    line[..fine].encode_utf16().count()
}

/// Unita' UTF-16 -> colonna in byte. Oltre la fine = lunghezza della riga; dentro una coppia
/// surrogata = inizio del carattere.
pub fn utf16_to_byte_col(line: &str, col_utf16: usize) -> usize {
    let mut unita = 0;
    for (i, c) in line.char_indices() {
        if unita >= col_utf16 {
            return i;
        }
        let n = c.len_utf16();
        if unita + n > col_utf16 {
            return i;
        }
        unita += n;
    }
    line.len()
}

pub fn to_lsp_position(text: &str, line: usize, col_byte: usize) -> LspPosition {
    LspPosition {
        line: line as u32,
        character: byte_to_utf16_col(line_text(text, line), col_byte) as u32,
    }
}

/// `(riga 0-based, colonna in byte)`.
pub fn from_lsp_position(text: &str, pos: LspPosition) -> (usize, usize) {
    let line = pos.line as usize;
    (
        line,
        utf16_to_byte_col(line_text(text, line), pos.character as usize),
    )
}

/// Offset in byte nel testo di `(riga, colonna in byte)`, con clamp a fine riga/testo.
pub fn byte_offset(text: &str, line: usize, col_byte: usize) -> usize {
    let mut inizio = 0;
    for (i, l) in text.split('\n').enumerate() {
        if i == line {
            let senza_cr = l.strip_suffix('\r').unwrap_or(l);
            let mut c = col_byte.min(senza_cr.len());
            while !senza_cr.is_char_boundary(c) {
                c -= 1;
            }
            return inizio + c;
        }
        inizio += l.len() + 1;
    }
    text.len()
}

/// Applica una modifica con intervallo (colonne in byte) al testo.
pub fn apply_change(text: &str, range: &Range, nuovo: &str) -> String {
    let a = byte_offset(text, range.start.line, range.start.column);
    let b = byte_offset(text, range.end.line, range.end.column).max(a);
    format!("{}{}{}", &text[..a], nuovo, &text[b..])
}

/// Intervallo in JSON LSP (UTF-16), calcolato sul testo cui si riferisce.
pub fn range_to_json(text: &str, range: &Range) -> Value {
    json!({
        "start": to_lsp_position(text, range.start.line, range.start.column).to_json(),
        "end": to_lsp_position(text, range.end.line, range.end.column).to_json(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Position;

    #[test]
    fn ascii_identico() {
        assert_eq!(byte_to_utf16_col("hello", 3), 3);
        assert_eq!(utf16_to_byte_col("hello", 3), 3);
    }

    #[test]
    fn accentate_due_byte_una_unita() {
        assert_eq!(byte_to_utf16_col("àb", 2), 1);
        assert_eq!(utf16_to_byte_col("àb", 1), 2);
        assert_eq!(byte_to_utf16_col("àb", 1), 0); // dentro il carattere
    }

    #[test]
    fn simbolo_tre_byte() {
        assert_eq!(byte_to_utf16_col("a€b", 4), 2);
        assert_eq!(utf16_to_byte_col("a€b", 2), 4);
    }

    #[test]
    fn emoji_quattro_byte_due_unita() {
        let l = "a😀b";
        assert_eq!(byte_to_utf16_col(l, 5), 3);
        assert_eq!(utf16_to_byte_col(l, 3), 5);
        assert_eq!(utf16_to_byte_col(l, 2), 1); // in mezzo alla coppia surrogata
    }

    #[test]
    fn oltre_la_fine() {
        assert_eq!(byte_to_utf16_col("ab", 99), 2);
        assert_eq!(utf16_to_byte_col("ab", 99), 2);
        assert_eq!(utf16_to_byte_col("", 5), 0);
    }

    #[test]
    fn roundtrip() {
        let l = "è€😀x";
        for (i, _) in l.char_indices() {
            assert_eq!(utf16_to_byte_col(l, byte_to_utf16_col(l, i)), i);
        }
        assert_eq!(utf16_to_byte_col(l, byte_to_utf16_col(l, l.len())), l.len());
    }

    #[test]
    fn righe_e_crlf() {
        let t = "uno\r\ndue è\nterzo";
        assert_eq!(line_text(t, 0), "uno");
        assert_eq!(line_text(t, 1), "due è");
        assert_eq!(line_text(t, 2), "terzo");
        assert_eq!(line_text(t, 9), "");
    }

    #[test]
    fn posizioni_complete() {
        let t = "abc\nè😀z\n";
        let p = to_lsp_position(t, 1, 6);
        assert_eq!(p, LspPosition { line: 1, character: 3 });
        assert_eq!(from_lsp_position(t, p), (1, 6));
        assert_eq!(to_lsp_position(t, 7, 3), LspPosition { line: 7, character: 0 });
    }

    #[test]
    fn offset_in_byte() {
        let t = "ab\ncd\n";
        assert_eq!(byte_offset(t, 0, 1), 1);
        assert_eq!(byte_offset(t, 1, 1), 4);
        assert_eq!(byte_offset(t, 1, 99), 5);
        assert_eq!(byte_offset(t, 9, 0), t.len());
    }

    #[test]
    fn modifica_con_intervallo() {
        let r = Range {
            start: Position { line: 0, column: 1 },
            end: Position { line: 1, column: 1 },
        };
        assert_eq!(apply_change("ab\ncd\n", &r, "X"), "aXd\n");
    }

    #[test]
    fn modifica_con_intervallo_invertito_non_va_in_panico() {
        let r = Range {
            start: Position { line: 1, column: 1 },
            end: Position { line: 0, column: 0 },
        };
        assert_eq!(apply_change("ab\ncd\n", &r, "X"), "ab\ncXd\n");
    }

    #[test]
    fn intervallo_in_json_usa_utf16() {
        let r = Range {
            start: Position { line: 0, column: 0 },
            end: Position { line: 0, column: 5 },
        };
        let j = range_to_json("a😀b", &r);
        assert_eq!(j["end"]["character"], 3);
        assert_eq!(j["start"]["line"], 0);
    }
}

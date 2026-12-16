use crate::ui::stile;
use iced::advanced::text::highlighter::{Format, Highlighter};
use iced::font::{Family, Style, Weight};
use iced::widget::text_editor::{self, Action, Edit};
use iced::{Color, Font};
use std::ops::{Deref, Range};
use std::sync::atomic::{AtomicU64, Ordering};
use telchar_core::EditorTheme;
use telchar_syntax::highlight::{tokenize_line, HighlightLineState};
use telchar_syntax::{SyntaxTree, TextEdit, TextPosition};

/// Contatore monotono incrementato quando una modifica multi-riga (es. `Edit::Paste` con `\n`
/// nell'autocompletamento di `\begin{...}` o incolla da appunti) aggira `change_line` sulla
/// riga iniziale in `iced::widget::TextEditor`.
static REVISIONE_HIGHLIGHT: AtomicU64 = AtomicU64::new(0);

/// Restituisce la revisione corrente dell'evidenziazione sintattica.
pub(crate) fn revisione_highlight() -> u64 {
    REVISIONE_HIGHLIGHT.load(Ordering::Relaxed)
}

/// Forza la ri-tokenizzazione completa dall'inizio del documento al prossimo frame.
pub(crate) fn invalida_highlight() {
    REVISIONE_HIGHLIGHT.fetch_add(1, Ordering::Relaxed);
}

/// Span evidenziato passato a `iced::widget::TextEditor`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HighlightSpan {
    pub color: Color,
    pub bold: bool,
    pub italic: bool,
}

impl HighlightSpan {
    pub fn to_format(self) -> Format<Font> {
        let font = if self.bold || self.italic {
            Some(Font {
                family: Family::Monospace,
                weight: if self.bold {
                    Weight::Bold
                } else {
                    Weight::Normal
                },
                style: if self.italic {
                    Style::Italic
                } else {
                    Style::Normal
                },
                ..Font::MONOSPACE
            })
        } else {
            None
        };
        Format {
            color: Some(self.color),
            font,
        }
    }
}

/// Evidenziatore sintattico LaTeX pilotato dall'[`EditorTheme`] attivo e dalla revisione
/// delle modifiche multi-riga.
#[derive(Debug)]
pub struct LatexHighlighter {
    theme: EditorTheme,
    revision: u64,
    current_line: usize,
    line_states: Vec<HighlightLineState>,
}

impl Highlighter for LatexHighlighter {
    type Settings = (EditorTheme, u64);
    type Highlight = HighlightSpan;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, Self::Highlight)>;

    fn new(settings: &Self::Settings) -> Self {
        Self {
            theme: settings.0.clone(),
            revision: settings.1,
            current_line: 0,
            line_states: Vec::new(),
        }
    }

    fn update(&mut self, new_settings: &Self::Settings) {
        if self.theme != new_settings.0 || self.revision != new_settings.1 {
            self.theme = new_settings.0.clone();
            self.revision = new_settings.1;
            self.current_line = 0;
            self.line_states.clear();
        }
    }

    fn change_line(&mut self, line: usize) {
        if line < self.line_states.len() {
            self.line_states.truncate(line);
        }
        // Non avanzare mai oltre le righe gia' tokenizzate: se una modifica precedente nello
        // stesso ciclo ha invalidato una riga precedente (es. Backspace sulla riga 0 seguito
        // da Paste multi-riga che termina alla riga 2), `current_line` resta sulla prima riga
        // non ancora ricalcolata.
        self.current_line = self.line_states.len();
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let idx = self.current_line;
        let mut state = if idx == 0 {
            HighlightLineState::default()
        } else {
            self.line_states
                .get(idx - 1)
                .copied()
                .unwrap_or_default()
        };

        let spans = tokenize_line(line, &mut state);

        if idx < self.line_states.len() {
            self.line_states[idx] = state;
        } else {
            while self.line_states.len() < idx {
                self.line_states.push(HighlightLineState::default());
            }
            self.line_states.push(state);
        }
        self.current_line = idx + 1;

        let tema = &self.theme;
        let evidenziati: Vec<(Range<usize>, HighlightSpan)> = spans
            .into_iter()
            .map(|span| {
                let flags = stile::stile_token(tema, span.kind);
                (
                    span.range,
                    HighlightSpan {
                        color: stile::colore_token(tema, span.kind),
                        bold: flags.bold,
                        italic: flags.italic,
                    },
                )
            })
            .collect();

        evidenziati.into_iter()
    }

    fn current_line(&self) -> usize {
        self.current_line
    }
}

/// Adattatore zero-copy per passare il risultato di `Content::line` (`impl Deref<Target = str>`)
/// alle API di `telchar_syntax` che richiedono `AsRef<str>`.
struct LineStr<T>(T);

impl<T: Deref<Target = str>> AsRef<str> for LineStr<T> {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Ricostruisce l'intero albero sintattico leggendo le righe da `contenuto`
/// senza allocare una `String` dell'intero documento.
pub(crate) fn aggiorna_albero_intero(syntax: &mut SyntaxTree, contenuto: &text_editor::Content) {
    let n_righe = contenuto.line_count();
    let _ = syntax.parse_lines(n_righe, |riga| contenuto.line(riga).map(LineStr));
}

/// Restituisce l'offset 0-based in byte UTF-8 del cursore nel documento,
/// pronto da passare a `SyntaxTree::context_at(offset)`.
pub(crate) fn offset_cursore_byte(contenuto: &text_editor::Content) -> usize {
    let lunghezze = lunghezze_righe_byte(contenuto);
    pos_to_byte(&lunghezze, contenuto.cursor_position())
}

/// Esegue `action` su `contenuto` e, se l'azione modifica il testo, aggiorna
/// incrementalmente `syntax` tramite `apply_edit_and_reparse`.
pub(crate) fn esegui_azione_con_sintassi(
    syntax: &mut SyntaxTree,
    contenuto: &mut text_editor::Content,
    action: Action,
) {
    if !action.is_edit() {
        contenuto.perform(action);
        return;
    }

    let e_paste_multiriga = matches!(&action, Action::Edit(Edit::Paste(testo)) if testo.contains('\n'));
    let e_edit_puntuale = matches!(
        action,
        Action::Edit(
            Edit::Insert(_) | Edit::Paste(_) | Edit::Enter | Edit::Backspace | Edit::Delete
        )
    );

    if e_paste_multiriga || !e_edit_puntuale {
        // In `iced::widget::TextEditor`, un `Edit::Paste` contenente `\n` notifica `change_line`
        // solo sulla riga finale del blocco incollato, lasciando la riga iniziale con gli
        // attributi precedenti. Incrementare la revisione forza la ri-tokenizzazione completa.
        invalida_highlight();
    }

    if !e_edit_puntuale {
        contenuto.perform(action);
        aggiorna_albero_intero(syntax, contenuto);
        return;
    }

    let selezione_prima = contenuto.selection();
    let lunghezze_prima = lunghezze_righe_byte(contenuto);
    let totale_prima = somma_byte(&lunghezze_prima);
    let cursore_prima = contenuto.cursor_position();
    let byte_prima = pos_to_byte(&lunghezze_prima, cursore_prima);

    let e_backspace = matches!(action, Action::Edit(Edit::Backspace));
    let e_delete = matches!(action, Action::Edit(Edit::Delete));

    contenuto.perform(action);

    let lunghezze_dopo = lunghezze_righe_byte(contenuto);
    let totale_dopo = somma_byte(&lunghezze_dopo);
    let cursore_dopo = contenuto.cursor_position();
    let byte_dopo = pos_to_byte(&lunghezze_dopo, cursore_dopo);

    let edit = if let Some(sel) = selezione_prima {
        let old_len = sel.len();
        let delta = totale_dopo as isize - totale_prima as isize;
        let new_len_isize = old_len as isize + delta;
        if new_len_isize >= 0 && byte_dopo >= new_len_isize as usize {
            let start_byte = byte_dopo - new_len_isize as usize;
            let old_end_byte = start_byte + old_len;
            Some(TextEdit {
                start_byte,
                old_end_byte,
                new_end_byte: byte_dopo,
                start_position: byte_to_pos(&lunghezze_prima, start_byte),
                old_end_position: byte_to_pos(&lunghezze_prima, old_end_byte),
                new_end_position: TextPosition {
                    row: cursore_dopo.0,
                    column: cursore_dopo.1,
                },
            })
        } else {
            None
        }
    } else if e_backspace {
        let start = TextPosition {
            row: cursore_dopo.0,
            column: cursore_dopo.1,
        };
        Some(TextEdit {
            start_byte: byte_dopo,
            old_end_byte: byte_prima,
            new_end_byte: byte_dopo,
            start_position: start,
            old_end_position: TextPosition {
                row: cursore_prima.0,
                column: cursore_prima.1,
            },
            new_end_position: start,
        })
    } else if e_delete {
        let old_len = totale_prima.saturating_sub(totale_dopo);
        let old_end_byte = byte_prima + old_len;
        let start = TextPosition {
            row: cursore_prima.0,
            column: cursore_prima.1,
        };
        Some(TextEdit {
            start_byte: byte_prima,
            old_end_byte,
            new_end_byte: byte_prima,
            start_position: start,
            old_end_position: byte_to_pos(&lunghezze_prima, old_end_byte),
            new_end_position: start,
        })
    } else {
        // Insert, Paste, Enter senza selezione
        let start = TextPosition {
            row: cursore_prima.0,
            column: cursore_prima.1,
        };
        Some(TextEdit {
            start_byte: byte_prima,
            old_end_byte: byte_prima,
            new_end_byte: byte_dopo,
            start_position: start,
            old_end_position: start,
            new_end_position: TextPosition {
                row: cursore_dopo.0,
                column: cursore_dopo.1,
            },
        })
    };

    let n_righe = contenuto.line_count();
    let esito = match edit {
        Some(ref text_edit) => {
            syntax.apply_edit_and_reparse(text_edit, n_righe, |riga| contenuto.line(riga).map(LineStr))
        }
        None => syntax.parse_lines(n_righe, |riga| contenuto.line(riga).map(LineStr)),
    };

    if esito.is_err() {
        aggiorna_albero_intero(syntax, contenuto);
    }
}

fn lunghezze_righe_byte(contenuto: &text_editor::Content) -> Vec<usize> {
    (0..contenuto.line_count())
        .map(|r| contenuto.line(r).map(|l| l.len()).unwrap_or(0))
        .collect()
}

fn somma_byte(lunghezze: &[usize]) -> usize {
    let righe = lunghezze.len();
    lunghezze.iter().sum::<usize>() + righe.saturating_sub(1)
}

fn pos_to_byte(lunghezze: &[usize], pos: (usize, usize)) -> usize {
    let prima: usize = lunghezze.iter().take(pos.0).map(|len| len + 1).sum();
    prima + pos.1
}

fn byte_to_pos(lunghezze: &[usize], target_byte: usize) -> TextPosition {
    let mut residuo = target_byte;
    for (row, &len) in lunghezze.iter().enumerate() {
        if residuo <= len {
            return TextPosition {
                row,
                column: residuo,
            };
        }
        residuo = residuo.saturating_sub(len + 1);
    }
    TextPosition {
        row: lunghezze.len().saturating_sub(1),
        column: lunghezze.last().copied().unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use telchar_syntax::highlight::SyntaxTokenKind;

    #[test]
    fn highlighter_mantiene_colore_env_name_dopo_inserimento_multiriga() {
        let tema = EditorTheme::default_theme();
        let colore_atteso_env_name = stile::colore_token(&tema, SyntaxTokenKind::EnvName);
        let colore_atteso_env_cmd = stile::colore_token(&tema, SyntaxTokenKind::EnvCommand);
        let colore_atteso_math = stile::colore_token(&tema, SyntaxTokenKind::MathText);

        let mut hl = LatexHighlighter::new(&(tema.clone(), 0));
        let _ = hl.highlight_line(r"\begin{eq}");

        // Simula Backspace sulla riga 0 seguito da Paste multi-riga che termina alla riga 2.
        hl.change_line(0);
        hl.change_line(2);
        assert_eq!(hl.current_line(), 0);

        let spans_riga_0: Vec<_> = hl.highlight_line(r"\begin{equation}").collect();
        let spans_riga_1: Vec<_> = hl.highlight_line("  x = y").collect();
        let spans_riga_2: Vec<_> = hl.highlight_line(r"\end{equation}").collect();

        assert_eq!(spans_riga_0[0].0, 0..6);
        assert_eq!(spans_riga_0[0].1.color, colore_atteso_env_cmd);
        assert_eq!(spans_riga_0[2].0, 7..15);
        assert_eq!(spans_riga_0[2].1.color, colore_atteso_env_name);

        assert_eq!(spans_riga_1[0].1.color, colore_atteso_math);

        assert_eq!(spans_riga_2[0].0, 0..4);
        assert_eq!(spans_riga_2[0].1.color, colore_atteso_env_cmd);
        assert_eq!(spans_riga_2[2].0, 5..13);
        assert_eq!(spans_riga_2[2].1.color, colore_atteso_env_name);
    }

    #[test]
    fn paste_multiriga_incrementa_revisione_highlight() {
        let mut syntax = SyntaxTree::new().unwrap();
        let mut contenuto = text_editor::Content::with_text(r"\begin{");
        contenuto.perform(Action::Move(text_editor::Motion::End));

        let rev_prima = revisione_highlight();
        esegui_azione_con_sintassi(
            &mut syntax,
            &mut contenuto,
            Action::Edit(Edit::Paste(Arc::new("equation}\n\n\\end{equation}".into()))),
        );
        let rev_dopo = revisione_highlight();
        assert!(rev_dopo > rev_prima);
    }
}

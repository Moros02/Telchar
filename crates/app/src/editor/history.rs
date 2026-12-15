//! Cronologia Undo/Redo e azioni classiche di editing testo per l'editor LaTeX.
//!
//! Mantiene gli snapshot del testo e la posizione del cursore (riga, colonna in byte UTF-8)
//! sincronizzando sempre l'albero sintattico `SyntaxTree` al ripristino.

use super::sintassi;
use iced::widget::text_editor::{self, Action, Edit, Motion};
use std::sync::Arc;
use std::time::{Duration, Instant};
use telchar_syntax::SyntaxTree;

const MAX_SNAPSHOT_UNDO: usize = 200;
const SOGLIA_COALESCENZA: Duration = Duration::from_millis(650);

/// Azioni di editing testo attivabili tramite scorciatoia da tastiera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorKeyAction {
    Undo,
    Redo,
    DeleteWordBackward,
    DeleteWordForward,
    DuplicateLine,
    ToggleComment,
    SelectAll,
}

#[derive(Debug, Clone)]
struct Snapshot {
    testo: String,
    riga: usize,
    colonna_byte: usize,
}

/// Stack di cronologia Undo/Redo isolato per ciascuna scheda dell'editor.
#[derive(Debug, Clone, Default)]
pub struct UndoHistory {
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    ultima_modifica_coalescibile: Option<Instant>,
}

impl UndoHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.ultima_modifica_coalescibile = None;
    }

    /// Registra lo stato corrente prima di applicare una modifica al buffer.
    ///
    /// Se `coalescibile` e' `true` e la precedente modifica era anch'essa coalescibile
    /// entro `SOGLIA_COALESCENZA`, il nuovo snapshot viene accorpato al precedente.
    pub fn record_before_edit(&mut self, contenuto: &text_editor::Content, coalescibile: bool) {
        let ora = Instant::now();
        let accorpa = coalescibile
            && !self.undo_stack.is_empty()
            && self
                .ultima_modifica_coalescibile
                .is_some_and(|t| ora.duration_since(t) <= SOGLIA_COALESCENZA);

        self.redo_stack.clear();

        if accorpa {
            self.ultima_modifica_coalescibile = Some(ora);
            return;
        }

        let snap = cattura_snapshot(contenuto);
        if self
            .undo_stack
            .last()
            .is_some_and(|ultimo| ultimo.testo == snap.testo)
        {
            self.ultima_modifica_coalescibile = if coalescibile { Some(ora) } else { None };
            return;
        }

        if self.undo_stack.len() >= MAX_SNAPSHOT_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.ultima_modifica_coalescibile = if coalescibile { Some(ora) } else { None };
    }

    /// Ripristina lo snapshot precedente dallo stack Undo.
    pub fn undo(
        &mut self,
        contenuto: &mut text_editor::Content,
        syntax: &mut SyntaxTree,
    ) -> bool {
        let Some(target) = self.undo_stack.pop() else {
            return false;
        };
        let corrente = cattura_snapshot(contenuto);
        if self.redo_stack.len() >= MAX_SNAPSHOT_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(corrente);
        self.ultima_modifica_coalescibile = None;
        applica_snapshot(contenuto, syntax, &target);
        true
    }

    /// Riapplica lo snapshot successivo dallo stack Redo.
    pub fn redo(
        &mut self,
        contenuto: &mut text_editor::Content,
        syntax: &mut SyntaxTree,
    ) -> bool {
        let Some(target) = self.redo_stack.pop() else {
            return false;
        };
        let corrente = cattura_snapshot(contenuto);
        if self.undo_stack.len() >= MAX_SNAPSHOT_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(corrente);
        self.ultima_modifica_coalescibile = None;
        applica_snapshot(contenuto, syntax, &target);
        true
    }
}

fn cattura_snapshot(contenuto: &text_editor::Content) -> Snapshot {
    let (riga, colonna_byte) = contenuto.cursor_position();
    Snapshot {
        testo: testo_senza_newline_finale(contenuto),
        riga,
        colonna_byte,
    }
}

fn applica_snapshot(
    contenuto: &mut text_editor::Content,
    syntax: &mut SyntaxTree,
    snap: &Snapshot,
) {
    *contenuto = text_editor::Content::with_text(&snap.testo);
    sintassi::aggiorna_albero_intero(syntax, contenuto);
    posiziona_cursore(contenuto, snap.riga, snap.colonna_byte);
}

fn testo_senza_newline_finale(contenuto: &text_editor::Content) -> String {
    let mut s = contenuto.text();
    if s.ends_with('\n') {
        s.pop();
        if s.ends_with('\r') {
            s.pop();
        }
    }
    s
}

fn posiziona_cursore(contenuto: &mut text_editor::Content, riga: usize, colonna_byte: usize) {
    contenuto.perform(Action::Move(Motion::DocumentStart));
    let n_righe = contenuto.line_count().max(1);
    let r_target = riga.min(n_righe.saturating_sub(1));

    while contenuto.cursor_position().0 < r_target {
        let prima = contenuto.cursor_position();
        contenuto.perform(Action::Move(Motion::Down));
        if contenuto.cursor_position() == prima {
            break;
        }
    }

    contenuto.perform(Action::Move(Motion::Home));
    let n_chars = {
        let Some(linea) = contenuto.line(r_target) else {
            return;
        };
        let mut col = colonna_byte.min(linea.len());
        while col > 0 && !linea.is_char_boundary(col) {
            col -= 1;
        }
        linea[..col].chars().count()
    };

    for _ in 0..n_chars {
        contenuto.perform(Action::Move(Motion::Right));
    }
}

/// Esegue un'azione classica di editing sul buffer attivo restituendo `true` se il testo e' stato modificato.
pub(crate) fn esegui_azione_classica(
    azione: EditorKeyAction,
    history: &mut UndoHistory,
    contenuto: &mut text_editor::Content,
    syntax: &mut SyntaxTree,
) -> bool {
    match azione {
        EditorKeyAction::Undo => history.undo(contenuto, syntax),
        EditorKeyAction::Redo => history.redo(contenuto, syntax),
        EditorKeyAction::SelectAll => {
            contenuto.perform(Action::Move(Motion::DocumentStart));
            contenuto.perform(Action::Select(Motion::DocumentEnd));
            false
        }
        EditorKeyAction::DeleteWordBackward => {
            cancella_parola_indietro(history, contenuto, syntax)
        }
        EditorKeyAction::DeleteWordForward => {
            cancella_parola_avanti(history, contenuto, syntax)
        }
        EditorKeyAction::DuplicateLine => duplica_riga(history, contenuto, syntax),
        EditorKeyAction::ToggleComment => commenta_decommenta_riga(history, contenuto, syntax),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClasseCarattere {
    Spazio,
    Parola,
    Punteggiatura,
}

fn classifica(c: char) -> ClasseCarattere {
    if c.is_whitespace() {
        ClasseCarattere::Spazio
    } else if c.is_alphanumeric() || c == '_' || c == '@' || c == ':' {
        ClasseCarattere::Parola
    } else {
        ClasseCarattere::Punteggiatura
    }
}

fn cancella_parola_indietro(
    history: &mut UndoHistory,
    contenuto: &mut text_editor::Content,
    syntax: &mut SyntaxTree,
) -> bool {
    if contenuto.selection().is_some() {
        history.record_before_edit(contenuto, false);
        sintassi::esegui_azione_con_sintassi(syntax, contenuto, Action::Edit(Edit::Backspace));
        return true;
    }

    let (riga, col) = contenuto.cursor_position();
    if riga == 0 && col == 0 {
        return false;
    }

    history.record_before_edit(contenuto, false);

    if col == 0 {
        // Unisce la riga corrente con la precedente eliminando il newline.
        sintassi::esegui_azione_con_sintassi(syntax, contenuto, Action::Edit(Edit::Backspace));
        return true;
    }

    let da_cancellare = {
        let Some(linea) = contenuto.line(riga) else {
            return false;
        };
        let mut safe_col = col.min(linea.len());
        while safe_col > 0 && !linea.is_char_boundary(safe_col) {
            safe_col -= 1;
        }
        let prima = &linea[..safe_col];
        let chars: Vec<char> = prima.chars().collect();
        if chars.is_empty() {
            return false;
        }

        let mut idx = chars.len();
        // 1. Salta eventuali spazi subito a sinistra del cursore.
        while idx > 0 && classifica(chars[idx - 1]) == ClasseCarattere::Spazio {
            idx -= 1;
        }
        // 2. Elimina il blocco omogeneo precedente (parola o punteggiatura).
        if idx > 0 {
            let target_cls = classifica(chars[idx - 1]);
            while idx > 0 && classifica(chars[idx - 1]) == target_cls {
                idx -= 1;
            }
            // In LaTeX, includi il backslash iniziale se abbiamo appena cancellato il nome di una macro (`\comando`).
            if target_cls == ClasseCarattere::Parola && idx > 0 && chars[idx - 1] == '\\' {
                idx -= 1;
            }
        }

        chars.len().saturating_sub(idx)
    };

    if da_cancellare == 0 {
        return false;
    }

    for _ in 0..da_cancellare {
        contenuto.perform(Action::Select(Motion::Left));
    }
    sintassi::esegui_azione_con_sintassi(syntax, contenuto, Action::Edit(Edit::Backspace));
    true
}

fn cancella_parola_avanti(
    history: &mut UndoHistory,
    contenuto: &mut text_editor::Content,
    syntax: &mut SyntaxTree,
) -> bool {
    if contenuto.selection().is_some() {
        history.record_before_edit(contenuto, false);
        sintassi::esegui_azione_con_sintassi(syntax, contenuto, Action::Edit(Edit::Delete));
        return true;
    }

    let (riga, col) = contenuto.cursor_position();
    let n_righe = contenuto.line_count();

    enum AzioneAvanti {
        CancellaRigaSuccessiva,
        SelezionaECancella(usize),
    }

    let azione_avanti = {
        let Some(linea) = contenuto.line(riga) else {
            return false;
        };

        let mut safe_col = col.min(linea.len());
        while safe_col < linea.len() && !linea.is_char_boundary(safe_col) {
            safe_col += 1;
        }

        if safe_col >= linea.len() {
            if riga + 1 >= n_righe {
                return false;
            }
            AzioneAvanti::CancellaRigaSuccessiva
        } else {
            let dopo = &linea[safe_col..];
            let chars: Vec<char> = dopo.chars().collect();
            if chars.is_empty() {
                return false;
            }

            let mut idx = 0;
            if classifica(chars[0]) == ClasseCarattere::Spazio {
                while idx < chars.len() && classifica(chars[idx]) == ClasseCarattere::Spazio {
                    idx += 1;
                }
            } else if chars[0] == '\\'
                && chars.get(1).is_some_and(|c| classifica(*c) == ClasseCarattere::Parola)
            {
                // Cancella l'intero comando LaTeX `\comando` in un solo colpo.
                idx = 1;
                while idx < chars.len() && classifica(chars[idx]) == ClasseCarattere::Parola {
                    idx += 1;
                }
                while idx < chars.len() && classifica(chars[idx]) == ClasseCarattere::Spazio {
                    idx += 1;
                }
            } else {
                let target_cls = classifica(chars[0]);
                while idx < chars.len() && classifica(chars[idx]) == target_cls {
                    idx += 1;
                }
                while idx < chars.len() && classifica(chars[idx]) == ClasseCarattere::Spazio {
                    idx += 1;
                }
            }

            if idx == 0 {
                return false;
            }
            AzioneAvanti::SelezionaECancella(idx)
        }
    };

    history.record_before_edit(contenuto, false);

    match azione_avanti {
        AzioneAvanti::CancellaRigaSuccessiva => {
            sintassi::esegui_azione_con_sintassi(syntax, contenuto, Action::Edit(Edit::Delete));
        }
        AzioneAvanti::SelezionaECancella(idx) => {
            for _ in 0..idx {
                contenuto.perform(Action::Select(Motion::Right));
            }
            sintassi::esegui_azione_con_sintassi(syntax, contenuto, Action::Edit(Edit::Delete));
        }
    }

    true
}

fn duplica_riga(
    history: &mut UndoHistory,
    contenuto: &mut text_editor::Content,
    syntax: &mut SyntaxTree,
) -> bool {
    let (riga, col_byte) = contenuto.cursor_position();
    let linea = {
        let Some(linea_cow) = contenuto.line(riga) else {
            return false;
        };
        linea_cow.to_string()
    };

    history.record_before_edit(contenuto, false);

    contenuto.perform(Action::Move(Motion::End));
    sintassi::esegui_azione_con_sintassi(syntax, contenuto, Action::Edit(Edit::Enter));
    if !linea.is_empty() {
        sintassi::esegui_azione_con_sintassi(
            syntax,
            contenuto,
            Action::Edit(Edit::Paste(Arc::new(linea))),
        );
    }
    posiziona_cursore(contenuto, riga + 1, col_byte);
    true
}

fn commenta_decommenta_riga(
    history: &mut UndoHistory,
    contenuto: &mut text_editor::Content,
    syntax: &mut SyntaxTree,
) -> bool {
    let (riga_cursore, col_byte) = contenuto.cursor_position();
    let testo = testo_senza_newline_finale(contenuto);
    let mut righe: Vec<String> = testo.split('\n').map(|s| s.to_string()).collect();
    if righe.is_empty() {
        righe.push(String::new());
    }

    // Determina l'intervallo di righe coinvolte (singola riga al cursore o selezione multi-riga).
    let (prima_riga, ultima_riga) = if let Some(sel) = contenuto.selection() {
        let n_newline_sel = sel.matches('\n').count();
        if n_newline_sel == 0 {
            (riga_cursore, riga_cursore)
        } else if col_byte == 0 && riga_cursore >= n_newline_sel {
            // La selezione termina all'inizio della riga successiva.
            let inizio = riga_cursore.saturating_sub(n_newline_sel);
            (inizio, riga_cursore.saturating_sub(1))
        } else if riga_cursore + n_newline_sel < righe.len()
            && testo
                .split('\n')
                .nth(riga_cursore)
                .is_some_and(|l| l.get(..col_byte).is_some_and(|pref| sel.starts_with(pref)))
        {
            (riga_cursore, riga_cursore + n_newline_sel)
        } else {
            let inizio = riga_cursore.saturating_sub(n_newline_sel);
            (inizio, riga_cursore)
        }
    } else {
        (riga_cursore, riga_cursore)
    };

    let inizio = prima_riga.min(righe.len().saturating_sub(1));
    let fine = ultima_riga.min(righe.len().saturating_sub(1));

    let tutte_commentate = (inizio..=fine)
        .filter(|&i| !righe[i].trim().is_empty())
        .all(|i| righe[i].trim_start().starts_with('%'));

    let mut delta_col_cursore: isize = 0;

    if tutte_commentate && (inizio..=fine).any(|i| !righe[i].trim().is_empty()) {
        // Decommenta: rimuove `% ` o `%` dopo l'indentazione iniziale.
        for i in inizio..=fine {
            let indent_len = righe[i].len() - righe[i].trim_start().len();
            let resto = &righe[i][indent_len..];
            if let Some(dopo_spazio) = resto.strip_prefix("% ") {
                let nuova = format!("{}{}", &righe[i][..indent_len], dopo_spazio);
                righe[i] = nuova;
                if i == riga_cursore && col_byte > indent_len {
                    delta_col_cursore = -2;
                }
            } else if let Some(dopo) = resto.strip_prefix('%') {
                let nuova = format!("{}{}", &righe[i][..indent_len], dopo);
                righe[i] = nuova;
                if i == riga_cursore && col_byte > indent_len {
                    delta_col_cursore = -1;
                }
            }
        }
    } else {
        // Commenta: calcola l'indentazione minima tra le righe non vuote e inserisce `% `.
        let min_indent = (inizio..=fine)
            .filter(|&i| !righe[i].trim().is_empty())
            .map(|i| righe[i].len() - righe[i].trim_start().len())
            .min()
            .unwrap_or(0);

        for i in inizio..=fine {
            if righe[i].trim().is_empty() {
                continue;
            }
            let pos = min_indent.min(righe[i].len());
            righe[i].insert_str(pos, "% ");
            if i == riga_cursore && col_byte >= pos {
                delta_col_cursore = 2;
            }
        }
    }

    let nuovo_testo = righe.join("\n");
    if nuovo_testo == testo {
        return false;
    }

    history.record_before_edit(contenuto, false);
    *contenuto = text_editor::Content::with_text(&nuovo_testo);
    sintassi::aggiorna_albero_intero(syntax, contenuto);
    let nuova_col = (col_byte as isize + delta_col_cursore).max(0) as usize;
    posiziona_cursore(contenuto, riga_cursore, nuova_col);
    true
}

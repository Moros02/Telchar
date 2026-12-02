use crate::app::{id_scroll_editor, EditorMessage, IoMessage, Message, Telchar};
use crate::command::Command;
use crate::editor::metriche;
use iced::widget::scrollable;
use iced::widget::text_editor::{self, Action, Motion};
use iced::Task;
use std::path::Path;
use telchar_core::{Diagnostic, SourceLocation};

/// `true` se i due percorsi indicano lo stesso file (uguali o con stessa forma canonica).
fn stesso_file(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (a.canonicalize(), b.canonicalize()),
            (Ok(x), Ok(y)) if x == y
        )
}

impl Telchar {
    pub(crate) fn update_editor(&mut self, messaggio: EditorMessage) -> Task<Message> {
        match messaggio {
            EditorMessage::Action(action) => {
                if action.is_edit() {
                    self.modificato = true;
                }
                // Click/trascinamento/rotella non devono muovere la vista.
                let segui = matches!(
                    action,
                    Action::Move(_) | Action::Select(_) | Action::Edit(_)
                );
                self.contenuto.perform(action);
                if segui {
                    self.segui_cursore()
                } else {
                    Task::none()
                }
            }
            EditorMessage::Scrolled(viewport) => {
                self.editor_viewport = Some(viewport);
                Task::none()
            }
            EditorMessage::LogAction(action) => {
                // Consente selezione, scorrimento e Ctrl+C, ma blocca qualsiasi modifica al log.
                if !action.is_edit() {
                    self.log_content.perform(action);
                }
                Task::none()
            }
        }
    }

    /// `true` se la diagnostica si riferisce al file aperto nell'editor
    /// (gli errori in file inclusi con \input non sono saltabili: non sono nell'editor).
    pub(crate) fn riga_nel_file_corrente(&self, d: &Diagnostic) -> bool {
        let Some(file) = &d.file else {
            return true; // avvisi: file ignoto, assumiamo il principale
        };
        // `file` e' relativo alla cartella della radice dell'ultima build.
        let (Some(corrente), Some(radice)) = (&self.file_corrente, &self.radice_build) else {
            return false;
        };
        let cartella = radice.parent().unwrap_or_else(|| Path::new(""));
        corrente
            .strip_prefix(cartella)
            .is_ok_and(|relativo| relativo == Path::new(file))
    }

    pub(crate) fn imposta_log(&mut self, testo: &str) {
        self.log_content = text_editor::Content::with_text(testo);
        // Gli errori stanno in fondo al log: portiamo la vista li'.
        self.log_content.perform(Action::Move(Motion::DocumentEnd));
    }

    /// Posizione del cursore come `SourceLocation` (riga 1-based, colonna 0-based in byte).
    pub(crate) fn posizione_cursore(&self) -> Option<SourceLocation> {
        let file = self.file_corrente.clone()?;
        let (riga, colonna) = self.contenuto.cursor_position();
        Some(SourceLocation {
            file,
            line: riga + 1,
            column: Some(colonna),
        })
    }

    /// Porta l'editor alla posizione sorgente indicata, aprendo prima il file se e' diverso
    /// da quello attivo.
    pub(crate) fn vai_a_sorgente(&mut self, posizione: SourceLocation) -> Task<Message> {
        let e_aperto = self
            .file_corrente
            .as_deref()
            .is_some_and(|corrente| stesso_file(corrente, &posizione.file));
        if e_aperto {
            return self.vai_a_riga(posizione.line);
        }
        if self.modificato {
            self.stato = format!(
                "Salva le modifiche prima di aprire {}",
                posizione.file.display()
            );
            return Task::none();
        }
        let riga = posizione.line;
        let path = posizione.file;
        Task::perform(
            async move { crate::io::leggi(&path).await.map(|testo| (path, testo)) },
            |r| Message::Io(IoMessage::FileAperto(r)),
        )
        .chain(Task::done(Message::Command(Command::GoToLine(riga))))
    }

    pub(crate) fn vai_a_riga(&mut self, riga: usize) -> Task<Message> {
        let ultima = self.contenuto.line_count().saturating_sub(1);
        let target = riga.saturating_sub(1).min(ultima);

        self.contenuto.perform(Action::Move(Motion::DocumentStart));
        // `Down` si muove per riga *visuale* (con il wrapping): ripetiamo
        // finche' non siamo sulla riga logica voluta. Il guard evita loop infiniti.
        let mut guard = 0;
        while self.contenuto.cursor_position().0 < target && guard < 100_000 {
            self.contenuto.perform(Action::Move(Motion::Down));
            guard += 1;
        }
        self.contenuto.perform(Action::Move(Motion::Home));
        self.segui_cursore()
    }

    /// Fa scorrere l'editor in modo che il cursore resti visibile.
    /// La posizione e' una stima (vedi `metriche`): se il cursore e' gia' nell'area
    /// visibile non fa nulla.
    fn segui_cursore(&self) -> Task<Message> {
        let Some(vp) = &self.editor_viewport else {
            return Task::none();
        };
        let area = vp.bounds();
        let offset_y = vp.absolute_offset().y;

        let n_righe = self.contenuto.line_count().max(1);
        let colonne = metriche::colonne(area.width, n_righe);
        let testo = self.contenuto.text();
        let (riga, col) = self.contenuto.cursor_position();

        let righe_prima: usize = testo
            .lines()
            .take(riga)
            .map(|l| metriche::righe_visuali(l, colonne))
            .sum();
        let linea = testo.lines().nth(riga).unwrap_or("");
        let prefisso = linea.get(..col).unwrap_or(linea);
        let riga_nel_blocco = metriche::righe_visuali(prefisso, colonne).saturating_sub(1);

        let cima =
            metriche::PADDING_EDITOR + (righe_prima + riga_nel_blocco) as f32 * metriche::ALTEZZA_RIGA;
        let fondo = cima + metriche::ALTEZZA_RIGA;
        let margine = metriche::ALTEZZA_RIGA * 2.0;

        let nuovo_y = if cima < offset_y {
            Some((cima - margine).max(0.0))
        } else if fondo > offset_y + area.height {
            Some(fondo + margine - area.height)
        } else {
            None
        };

        match nuovo_y {
            Some(y) => scrollable::scroll_to(
                id_scroll_editor(),
                scrollable::AbsoluteOffset { x: 0.0, y },
            ),
            None => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stesso_file_per_percorsi_uguali() {
        let p = std::env::temp_dir().join("telchar_inesistente.tex");
        assert!(stesso_file(&p, &p));
    }

    #[test]
    fn file_diversi_non_coincidono() {
        let a = std::env::temp_dir().join("telchar_a_inesistente.tex");
        let b = std::env::temp_dir().join("telchar_b_inesistente.tex");
        assert!(!stesso_file(&a, &b));
    }

    #[test]
    fn stesso_file_con_percorso_equivalente() {
        let dir = std::env::temp_dir().join("telchar_stesso_file_test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.tex");
        std::fs::write(&file, b"").unwrap();
        let alternativo = dir.join(".").join("a.tex");
        assert!(stesso_file(&file, &alternativo));
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }
}

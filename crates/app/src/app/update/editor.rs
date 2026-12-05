use crate::app::{id_scroll_editor, EditorMessage, IoMessage, Message, Telchar};
use crate::editor::metriche;
use iced::widget::scrollable;
use iced::widget::text_editor::{self, Action, Edit, Motion};
use iced::Task;
use std::path::Path;
use telchar_core::{Diagnostic, SourceLocation};

/// Dimensioni assunte per l'editor finche' lo `scrollable` non ha notificato la sua area
/// (`on_scroll` scatta solo dopo il primo scorrimento): senza, un salto di riga subito dopo
/// l'apertura di un file non scorrerebbe affatto.
const LARGHEZZA_VISTA_PREDEFINITA: f32 = 800.0;
const ALTEZZA_VISTA_PREDEFINITA: f32 = 600.0;

/// `true` se i due percorsi indicano lo stesso file (uguali o con stessa forma canonica).
fn stesso_file(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (a.canonicalize(), b.canonicalize()),
            (Ok(x), Ok(y)) if x == y
        )
}

/// Ordinata (px, nel contenuto dello scrollable) della cima della riga logica `riga`
/// (0-based), date le righe visuali occupate da ogni riga logica. Stima: vedi `metriche`.
pub(crate) fn cima_riga_px(righe_visuali: &[usize], riga: usize) -> f32 {
    let prima: usize = righe_visuali.iter().take(riga).sum();
    metriche::PADDING_EDITOR + prima as f32 * metriche::ALTEZZA_RIGA
}

/// Offset dello scrollable che porta una riga con la cima in `cima` a circa un terzo
/// dall'alto della vista (come nel viewer PDF), mai negativo.
pub(crate) fn offset_per_mostrare(cima: f32, altezza_vista: f32) -> f32 {
    (cima - altezza_vista / 3.0).max(0.0)
}

impl Telchar {
    pub(crate) fn update_editor(&mut self, messaggio: EditorMessage) -> Task<Message> {
        match messaggio {
            EditorMessage::Action(action) => {
                let e_modifica = action.is_edit();
                if e_modifica {
                    self.modificato = true;
                    self.menu_editor = None;
                }
                // Click/trascinamento/rotella non devono muovere la vista.
                let segui = matches!(
                    action,
                    Action::Move(_) | Action::Select(_) | Action::Edit(_)
                );
                let inserito = match &action {
                    Action::Edit(Edit::Insert(c)) => Some(*c),
                    _ => None,
                };
                crate::editor::sintassi::esegui_azione_con_sintassi(
                    &mut self.syntax,
                    &mut self.contenuto,
                    action,
                );

                let mut compiti: Vec<Task<Message>> = Vec::new();
                if e_modifica {
                    // didChange con debounce: l'invio avviene a `LspEventMsg::DebounceScaduto`.
                    compiti.push(self.lsp_programma_debounce());
                }
                self.completamento_dopo_azione(inserito);
                if segui {
                    compiti.push(self.segui_cursore());
                }
                Task::batch(compiti)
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
            EditorMessage::Moved(punto) => {
                self.editor_cursor = Some(punto);
                Task::none()
            }
            EditorMessage::RightClicked => {
                if let Some(punto) = self.editor_cursor {
                    self.menu_pdf = None;
                    self.completamento = None;
                    self.menu_editor = Some(punto);
                }
                Task::none()
            }
            EditorMessage::ChiudiMenu => {
                self.menu_editor = None;
                Task::none()
            }
        }
    }

    /// `true` se la diagnostica si riferisce al file aperto nell'editor
    /// (gli errori in file inclusi con \input non sono saltabili: non sono nell'editor).
    /// Le diagnostiche live dell'LSP hanno lo stesso formato: percorso relativo a `cartella_base`.
    pub(crate) fn riga_nel_file_corrente(&self, d: &Diagnostic) -> bool {
        let Some(file) = &d.file else {
            return true; // avvisi: file ignoto, assumiamo il principale
        };
        // `file` e' relativo alla cartella della radice dell'ultima build (o del file aperto).
        let (Some(corrente), Some(cartella)) = (&self.file_corrente, self.cartella_base()) else {
            return false;
        };
        corrente
            .strip_prefix(&cartella)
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

    /// Porta l'editor alla posizione sorgente indicata. Se il file e' diverso da quello attivo
    /// lo apre e memorizza la riga in `riga_pendente`: il salto avviene in `update_io` appena
    /// il testo e' stato caricato nell'editor.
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
        self.riga_pendente = Some(posizione.line);
        let path = posizione.file;
        Task::perform(
            async move { crate::io::leggi(&path).await.map(|testo| (path, testo)) },
            |r| Message::Io(IoMessage::FileAperto(r)),
        )
    }

    /// Salta alla riga (1-based): sposta il cursore, seleziona la riga, mette a fuoco
    /// l'editor e scorre in modo che la riga sia ben visibile.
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
        // L'intera riga logica (anche se va a capo), cosi' il salto e' ben visibile.
        self.contenuto.perform(Action::SelectLine);
        self.menu_editor = None;
        self.completamento = None;

        // iced 0.13 non permette di mettere a fuoco un `text_editor` per id: `focus_next`
        // sceglie il primo widget focalizzabile, cioe' l'editor (e' il primo nell'albero).
        // Un clic altrove toglie gia' il fuoco agli editor, quindi di norma nessuno e' a fuoco.
        Task::batch([iced::widget::focus_next(), self.scorri_a_riga(target)])
    }

    /// Scorre lo `scrollable` dell'editor fino a mostrare la riga logica `target` (0-based).
    fn scorri_a_riga(&self, target: usize) -> Task<Message> {
        let (larghezza, altezza) = self
            .editor_viewport
            .as_ref()
            .map(|vp| (vp.bounds().width, vp.bounds().height))
            .unwrap_or((LARGHEZZA_VISTA_PREDEFINITA, ALTEZZA_VISTA_PREDEFINITA));

        let n_righe = self.contenuto.line_count().max(1);
        let colonne = metriche::colonne(larghezza, n_righe);
        let testo = self.contenuto.text();
        let righe = metriche::righe_per_linea(&testo, n_righe, colonne);

        let y = offset_per_mostrare(cima_riga_px(&righe, target), altezza);
        scrollable::scroll_to(
            id_scroll_editor(),
            scrollable::AbsoluteOffset { x: 0.0, y },
        )
    }

    /// Fa scorrere l'editor in modo che il cursore resti visibile.
    /// La posizione e' una stima (vedi `metriche`): se il cursore e' gia' nell'area
    /// visibile non fa nulla.
    pub(crate) fn segui_cursore(&self) -> Task<Message> {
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

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} != {b}");
    }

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

    #[test]
    fn cima_della_prima_riga_e_il_padding() {
        close(cima_riga_px(&[1, 1, 1], 0), metriche::PADDING_EDITOR);
    }

    #[test]
    fn cima_somma_le_righe_visuali_precedenti() {
        // La riga 2 segue una riga da 1 e una da 3 righe visuali.
        close(
            cima_riga_px(&[1, 3, 1], 2),
            metriche::PADDING_EDITOR + 4.0 * metriche::ALTEZZA_RIGA,
        );
    }

    #[test]
    fn cima_oltre_la_fine_non_va_in_panico() {
        close(
            cima_riga_px(&[2, 2], 10),
            metriche::PADDING_EDITOR + 4.0 * metriche::ALTEZZA_RIGA,
        );
        close(cima_riga_px(&[], 3), metriche::PADDING_EDITOR);
    }

    #[test]
    fn offset_porta_la_riga_a_un_terzo_dall_alto() {
        close(offset_per_mostrare(500.0, 300.0), 400.0);
    }

    #[test]
    fn offset_non_e_mai_negativo() {
        close(offset_per_mostrare(10.0, 300.0), 0.0);
        close(offset_per_mostrare(0.0, 600.0), 0.0);
    }
}

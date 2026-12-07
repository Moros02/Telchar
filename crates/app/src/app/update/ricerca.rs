//! Ricerca e sostituzione case-sensitive sul buffer attivo (barra in `ui::ricerca`).
//! La logica sul testo e' in `editor::ricerca` (pura, con test); qui il collegamento a `Content`.

use crate::app::{Message, Telchar};
use crate::editor::ricerca::{self as r, Corrispondenza};
use crate::editor::sintassi::{aggiorna_albero_intero, esegui_azione_con_sintassi};
use crate::ui::ricerca::id_cerca;
use iced::widget::text_editor::{Action, Content, Edit, Motion};
use iced::widget::text_input;
use iced::Task;
use std::sync::Arc;

/// Limite di sicurezza dei movimenti del cursore per un solo salto.
const MAX_MOVIMENTI: usize = 1_000_000;

impl Telchar {
    /// Apre la barra (Ctrl+F, o Ctrl+H con la riga "Sostituisci"). Una selezione su una sola
    /// riga diventa la query.
    pub(crate) fn apri_ricerca(&mut self, sostituisci: bool) -> Task<Message> {
        let selezione = self
            .contenuto
            .selection()
            .filter(|s| !s.is_empty() && !s.contains('\n') && !s.contains('\r'));
        if sostituisci || !self.ricerca.visibile {
            self.ricerca.sostituisci = sostituisci;
        }
        self.ricerca.visibile = true;
        self.ricerca.messaggio = None;
        if let Some(s) = selezione {
            self.ricerca.query = s;
        }
        self.ricerca_aggiorna();
        text_input::focus(id_cerca())
    }

    pub(crate) fn chiudi_ricerca(&mut self) -> Task<Message> {
        if !self.ricerca.visibile {
            return Task::none();
        }
        self.ricerca.visibile = false;
        self.ricerca.messaggio = None;
        iced::widget::focus_next()
    }

    /// Ricalcola il numero di corrispondenze nel buffer attivo (barra aperta).
    pub(crate) fn ricerca_aggiorna(&mut self) {
        self.ricerca.totale = if self.ricerca.visibile && !self.ricerca.query.is_empty() {
            r::conta(&self.contenuto.text(), &self.ricerca.query)
        } else {
            0
        };
    }

    pub(crate) fn ricerca_query(&mut self, query: String) -> Task<Message> {
        self.ricerca.query = query;
        self.ricerca.messaggio = None;
        self.ricerca_aggiorna();
        Task::none()
    }

    /// Seleziona la corrispondenza successiva/precedente (con giro). Il fuoco resta nella barra.
    pub(crate) fn cerca(&mut self, avanti: bool) -> Task<Message> {
        if !self.ricerca.visibile {
            return self.apri_ricerca(false);
        }
        let q = self.ricerca.query.clone();
        if q.is_empty() {
            return Task::none();
        }
        let testo = self.contenuto.text();
        let cursore = self.contenuto.cursor_position();
        let selezione = self.contenuto.selection();
        let linea = testo.split('\n').nth(cursore.0).unwrap_or("");
        let da = r::punto_partenza(linea, selezione.as_deref(), cursore, &q, avanti);
        let trovata = if avanti {
            r::prossima(&testo, &q, da)
        } else {
            r::precedente(&testo, &q, da)
        };
        self.ricerca.totale = r::conta(&testo, &q);
        match trovata {
            Some(m) => {
                self.seleziona_corrispondenza(&testo, &m);
                self.ricerca.messaggio = None;
                self.segui_cursore()
            }
            None => {
                self.ricerca.messaggio = Some("Nessuna corrispondenza".into());
                Task::none()
            }
        }
    }

    /// Sostituisce la corrispondenza selezionata (se la selezione e' proprio la query) e passa
    /// alla successiva; altrimenti si limita a selezionare la prossima.
    pub(crate) fn sostituisci_corrente(&mut self) -> Task<Message> {
        if !self.ricerca.visibile {
            return Task::none();
        }
        let q = self.ricerca.query.clone();
        if q.is_empty() {
            return Task::none();
        }
        if self.contenuto.selection().as_deref() != Some(q.as_str()) {
            return self.cerca(true);
        }
        let rimpiazzo = self.ricerca.rimpiazzo.clone();
        // Con selezione, `Delete` la cancella e `Paste` la sostituisce.
        let azione = if rimpiazzo.is_empty() {
            Action::Edit(Edit::Delete)
        } else {
            Action::Edit(Edit::Paste(Arc::new(rimpiazzo)))
        };
        esegui_azione_con_sintassi(&mut self.syntax, &mut self.contenuto, azione);
        self.modificato = true;
        self.menu_editor = None;
        self.completamento = None;
        let debounce = self.lsp_programma_debounce();
        let successiva = self.cerca(true);
        Task::batch([debounce, successiva])
    }

    /// Sostituisce tutte le occorrenze. Il buffer viene ricostruito (il cursore torna all'inizio).
    pub(crate) fn sostituisci_tutto(&mut self) -> Task<Message> {
        if !self.ricerca.visibile {
            return Task::none();
        }
        let q = self.ricerca.query.clone();
        if q.is_empty() {
            return Task::none();
        }
        let testo = self.contenuto.text();
        let (nuovo, n) = r::sostituisci_tutto(&testo, &q, &self.ricerca.rimpiazzo);
        if n == 0 {
            self.ricerca.messaggio = Some("Nessuna corrispondenza".into());
            return Task::none();
        }
        self.contenuto = Content::with_text(&nuovo);
        aggiorna_albero_intero(&mut self.syntax, &self.contenuto);
        self.modificato = true;
        self.menu_editor = None;
        self.completamento = None;
        self.ricerca.messaggio = Some(if n == 1 {
            "1 sostituzione".to_string()
        } else {
            format!("{n} sostituzioni")
        });
        self.ricerca_aggiorna();
        self.lsp_programma_debounce()
    }

    // ------------------------------------------------------------------ cursore

    /// Porta il cursore all'inizio della riga logica `riga` (0-based). `Down` si muove per riga
    /// *visuale*: si ripete finche' la riga logica e' quella voluta (come in `vai_a_riga`).
    /// Se la riga e' sopra o e' quella corrente si riparte dall'inizio del documento.
    fn posiziona_inizio_riga(&mut self, riga: usize) {
        if riga <= self.contenuto.cursor_position().0 {
            self.contenuto.perform(Action::Move(Motion::DocumentStart));
        }
        let mut guardia = 0;
        while self.contenuto.cursor_position().0 < riga && guardia < MAX_MOVIMENTI {
            self.contenuto.perform(Action::Move(Motion::Down));
            guardia += 1;
        }
        self.contenuto.perform(Action::Move(Motion::Home));
    }

    fn seleziona_corrispondenza(&mut self, testo: &str, m: &Corrispondenza) {
        let linea = testo.split('\n').nth(m.riga).unwrap_or("");
        let da_saltare = linea.get(..m.colonna).map_or(0, |s| s.chars().count());
        let da_selezionare = linea
            .get(m.colonna..m.colonna + m.lunghezza)
            .map_or(0, |s| s.chars().count());
        self.posiziona_inizio_riga(m.riga);
        for _ in 0..da_saltare {
            self.contenuto.perform(Action::Move(Motion::Right));
        }
        for _ in 0..da_selezionare {
            self.contenuto.perform(Action::Select(Motion::Right));
        }
    }
}

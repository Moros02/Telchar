//! Schede (buffer multipli) e progetto. Il buffer attivo vive nei campi di `Telchar`; le altre
//! schede sono parcheggiate in `schede[i]`. Cambiare scheda = scambiare (`mem::swap`) i campi
//! live con quelli della scheda di destinazione: nessun clone del testo.

use super::editor::stesso_file;
use super::io::elenca_sorgenti;
use crate::app::{id_scroll_editor, IoMessage, Message, Scheda, Telchar};
use crate::io::leggi;
use crate::settings_io;
use iced::widget::{scrollable, text_editor};
use iced::Task;
use std::path::{Path, PathBuf};
use telchar_core::{normalize_path, risolvi_radice, BuildArtifacts, Project, SourceLocation};

impl Telchar {
    // ------------------------------------------------------------------ interrogazioni

    /// Percorso della scheda `i` (per la scheda attiva, quello live).
    pub(crate) fn percorso_scheda(&self, i: usize) -> Option<&Path> {
        if i == self.scheda_attiva {
            self.file_corrente.as_deref()
        } else {
            self.schede.get(i)?.path.as_deref()
        }
    }

    pub(crate) fn scheda_modificata(&self, i: usize) -> bool {
        if i == self.scheda_attiva {
            self.modificato
        } else {
            self.schede.get(i).is_some_and(|s| s.modificato)
        }
    }

    /// (nome da mostrare, modificata).
    pub(crate) fn etichetta_scheda(&self, i: usize) -> (String, bool) {
        let nome = self
            .percorso_scheda(i)
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "senza titolo".to_string());
        (nome, self.scheda_modificata(i))
    }

    pub(crate) fn indice_scheda(&self, path: &Path) -> Option<usize> {
        (0..self.schede.len())
            .find(|&i| self.percorso_scheda(i).is_some_and(|p| stesso_file(p, path)))
    }

    /// Testo del buffer aperto in `path` (live o parcheggiato). Il buffer senza nome ha come
    /// percorso quello temporaneo usato presso il server LSP.
    #[allow(dead_code)]
    pub(crate) fn testo_per_percorso(&self, path: &Path) -> Option<String> {
        let senza_titolo = super::lsp::percorso_senza_titolo();
        if self.file_corrente.as_deref() == Some(path)
            || (self.file_corrente.is_none() && path == senza_titolo)
        {
            return Some(self.contenuto.text());
        }
        self.schede
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.scheda_attiva)
            .find(|(_, s)| {
                s.path.as_deref() == Some(path) || (s.path.is_none() && path == senza_titolo)
            })
            .map(|(_, s)| s.contenuto.text())
    }

    /// Schede diverse dall'attiva con modifiche da salvare: `(percorso, testo)`.
    pub(crate) fn altre_schede_modificate(&self) -> Vec<(PathBuf, String)> {
        self.schede
            .iter()
            .enumerate()
            .filter(|(i, s)| *i != self.scheda_attiva && s.modificato)
            .filter_map(|(_, s)| Some((s.path.clone()?, s.contenuto.text())))
            .collect()
    }

    /// Il buffer attivo e' senza nome e ancora il template (o vuoto): si puo' sostituire senza perdere nulla.
    fn attiva_riutilizzabile(&self) -> bool {
        self.file_corrente.is_none()
            && (!self.modificato
                || self.contenuto.text().trim_end() == self.template.trim_end()
                || self.contenuto.text().trim().is_empty())
    }

    pub(crate) fn conflitto_attivo(&self) -> Option<&crate::app::Conflitto> {
        let corrente = self.file_corrente.as_deref()?;
        self.conflitti.iter().find(|c| stesso_file(&c.path, corrente))
    }

    // ------------------------------------------------------------------ cambio scheda

    /// Rende attiva la scheda `i`.
    pub(crate) fn attiva_scheda(&mut self, i: usize) -> Task<Message> {
        if i >= self.schede.len() || i == self.scheda_attiva {
            return Task::none();
        }
        // Le modifiche non ancora inviate appartengono al documento che si lascia.
        self.lsp_flush();
        self.chiusura_pendente = None;
        let a = self.scheda_attiva;

        // Parcheggia il buffer attivo in `schede[a]`...
        std::mem::swap(&mut self.contenuto, &mut self.schede[a].contenuto);
        std::mem::swap(&mut self.syntax, &mut self.schede[a].syntax);
        std::mem::swap(&mut self.undo_history, &mut self.schede[a].undo_history);
        self.schede[a].modificato = self.modificato;
        self.schede[a].path = self.file_corrente.clone();
        self.schede[a].scroll_y = self
            .editor_viewport
            .as_ref()
            .map(|v| v.absolute_offset().y)
            .unwrap_or(0.0);

        // ...e carica quello di destinazione.
        std::mem::swap(&mut self.contenuto, &mut self.schede[i].contenuto);
        std::mem::swap(&mut self.syntax, &mut self.schede[i].syntax);
        std::mem::swap(&mut self.undo_history, &mut self.schede[i].undo_history);
        self.modificato = self.schede[i].modificato;
        self.file_corrente = self.schede[i].path.clone();
        self.scheda_attiva = i;

        self.editor_viewport = None;
        self.chiudi_menu();
        self.outline.clear();
        self.lsp_sincronizza_attiva();
        self.ricerca_aggiorna();
        if let Some(p) = &self.file_corrente {
            self.stato = p.display().to_string();
        }
        scrollable::scroll_to(
            id_scroll_editor(),
            scrollable::AbsoluteOffset {
                x: 0.0,
                y: self.schede[i].scroll_y,
            },
        )
    }

        /// Crea un nuovo documento dal template predefinito in una nuova scheda attiva.
    pub(crate) fn nuovo_file(&mut self) -> Task<Message> {
        self.lsp_flush();

        let scroll_y = self
            .editor_viewport
            .as_ref()
            .map(|vp| vp.absolute_offset().y)
            .unwrap_or(0.0);

        let mut parcheggiata = Scheda::segnaposto();
        parcheggiata.path = self.file_corrente.take();
        std::mem::swap(&mut parcheggiata.contenuto, &mut self.contenuto);
        std::mem::swap(&mut parcheggiata.syntax, &mut self.syntax);
        parcheggiata.modificato = std::mem::replace(&mut self.modificato, false);
        parcheggiata.scroll_y = scroll_y;
        self.schede[self.scheda_attiva] = parcheggiata;

        self.schede.push(Scheda::segnaposto());
        self.scheda_attiva = self.schede.len() - 1;

        self.contenuto = text_editor::Content::with_text(&self.template);
        crate::editor::sintassi::aggiorna_albero_intero(&mut self.syntax, &self.contenuto);

        self.chiusura_pendente = None;
        self.menu_editor = None;
        self.chiudi_completamento();
        self.ricerca_aggiorna();
        self.stato = "Nuovo documento".to_string();

        self.lsp_sincronizza_attiva();

        Task::batch([
            iced::widget::scrollable::scroll_to(
                crate::app::id_scroll_editor(),
                iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
            ),
            iced::widget::focus_next(),
        ])
    }



    /// Chiude la scheda `i`. Con modifiche non salvate serve una seconda richiesta (nessun dialogo
    /// modale): la prima mostra un avviso nella barra di stato.
    pub(crate) fn chiudi_scheda(&mut self, i: usize) -> Task<Message> {
        if i >= self.schede.len() {
            return Task::none();
        }
        if self.scheda_modificata(i) && self.chiusura_pendente != Some(i) {
            self.chiusura_pendente = Some(i);
            let (nome, _) = self.etichetta_scheda(i);
            self.stato = format!("«{nome}» ha modifiche non salvate: chiudi di nuovo per scartarle");
            return Task::none();
        }
        self.chiusura_pendente = None;

        let path_lsp = self
            .percorso_scheda(i)
            .map(Path::to_path_buf)
            .unwrap_or_else(super::lsp::percorso_senza_titolo);
        if let Some(p) = self.percorso_scheda(i).map(Path::to_path_buf) {
            self.conflitti.retain(|c| !stesso_file(&c.path, &p));
            self.registro_fs.dimentica(&p);
        }

        // Ultima scheda: si torna a un documento nuovo (e si chiude il progetto).
        if self.schede.len() == 1 {
            self.lsp_chiudi_path(&path_lsp);
            self.reset_schede();
            self.chiudi_progetto();
            return Task::none();
        }

        if i == self.scheda_attiva {
            let vicino = if i > 0 { i - 1 } else { 1 };
            let task = self.attiva_scheda(vicino);
            self.schede.remove(i);
            if self.scheda_attiva > i {
                self.scheda_attiva -= 1;
            }
            self.lsp_chiudi_path(&path_lsp);
            return task;
        }
        self.schede.remove(i);
        if i < self.scheda_attiva {
            self.scheda_attiva -= 1;
        }
        self.lsp_chiudi_path(&path_lsp);
        Task::none()
    }

    /// Una sola scheda: documento nuovo con il template, tutti i documenti LSP chiusi.
    fn reset_schede(&mut self) {
        let aperti: Vec<PathBuf> = self.lsp_aperti.iter().cloned().collect();
        for p in aperti {
            self.lsp_chiudi_path(&p);
        }
        self.schede = vec![Scheda::segnaposto()];
        self.scheda_attiva = 0;
        self.chiusura_pendente = None;
        self.contenuto = text_editor::Content::with_text(&self.template);
        crate::editor::sintassi::aggiorna_albero_intero(&mut self.syntax, &self.contenuto);
        self.undo_history.clear();
        self.file_corrente = None;
        self.modificato = true;
        self.conflitti.clear();
        self.outline.clear();
        self.editor_viewport = None;
        self.lsp_doc = None;
        self.ricerca_aggiorna();
    }

    /// Nessun progetto: niente PDF, diagnostiche o elenco file.
    fn chiudi_progetto(&mut self) {
        self.progetto = None;
        self.elenco_progetto.clear();
        self.radice_build = None;
        self.build_diagnostics.clear();
        self.lsp_diagnostics.clear();
        self.diagnostics.clear();
        self.ultimo_output = None;
        self.azzera_pdf();
    }

    // ------------------------------------------------------------------ apertura

    /// Imposta la radice del progetto. Se cambia, rilegge `telchar.toml` e l'elenco dei file.
    pub(crate) fn imposta_progetto(&mut self, radice: PathBuf) -> Task<Message> {
        let radice = normalize_path(&radice);
        if self.progetto.as_ref().is_some_and(|p| p.root == radice) {
            return Task::none();
        }
        let progetto = Project::new(radice);
        let dir = progetto.dir().to_path_buf();
        self.progetto = Some(progetto);
        self.fs_debounce.clear();
        Task::batch([
            self.scansiona_progetto(),
            Task::perform(
                settings_io::leggi_se_esiste(dir.join(settings_io::NOME_CONFIG)),
                |t| Message::Io(IoMessage::ConfigProgetto(t)),
            ),
        ])
    }

    /// Apre `path` dal pannello progetto: porta in primo piano la scheda o legge il file.
    pub(crate) fn apri_file_progetto(&mut self, path: PathBuf) -> Task<Message> {
        let path = normalize_path(&path);
        if let Some(i) = self.indice_scheda(&path) {
            return self.attiva_scheda(i);
        }
        Task::perform(
            async move { leggi(&path).await.map(|testo| (path, testo)) },
            |r| Message::Io(IoMessage::FileAperto(r)),
        )
    }

    /// Un file e' stato letto (dialogo, pannello, salto a un sorgente): lo si apre in una scheda.
    /// - gia' aperto: si attiva;
    /// - stessa radice del progetto (o nessun progetto): nuova scheda;
    /// - radice diversa: si passa al nuovo progetto solo se non ci sono modifiche da perdere.
    pub(crate) fn apri_in_scheda(&mut self, path: PathBuf, testo: String) -> Task<Message> {
        let path = normalize_path(&path);
        let riga = self.riga_pendente.take();

        if let Some(i) = self.indice_scheda(&path) {
            let t = self.attiva_scheda(i);
            return match riga {
                Some(r) => Task::batch([t, self.vai_a_riga(r)]),
                None => t,
            };
        }

        let radice_corrente = self.progetto.as_ref().map(|p| p.root.clone());
        let radice = risolvi_radice(&path, &testo, radice_corrente.as_deref());
        let progetto_nuovo = radice_corrente.as_deref() != Some(radice.as_path());
        let mut compiti: Vec<Task<Message>> = Vec::new();

        if progetto_nuovo && radice_corrente.is_some() {
            let da_salvare = (0..self.schede.len()).any(|i| {
                self.scheda_modificata(i)
                    && !(i == self.scheda_attiva && self.attiva_riutilizzabile())
            });
            if da_salvare {
                self.stato =
                    "Salva o chiudi le schede modificate prima di aprire un altro progetto".into();
                return Task::none();
            }
            let aperti: Vec<PathBuf> = self.lsp_aperti.iter().cloned().collect();
            for p in aperti {
                self.lsp_chiudi_path(&p);
            }
            self.reset_schede();
            self.chiudi_progetto();
        }

        if self.attiva_riutilizzabile() {
            // Sostituisce il documento senza nome ancora intatto.
            self.contenuto = text_editor::Content::with_text(&testo);
            crate::editor::sintassi::aggiorna_albero_intero(&mut self.syntax, &self.contenuto);
            self.undo_history.clear();
            self.file_corrente = Some(path.clone());
            self.modificato = false;
            // Il documento senza nome presso il server non serve piu'.
            self.lsp_chiudi_path(&super::lsp::percorso_senza_titolo());
            self.chiudi_menu();
            self.outline.clear();
            self.lsp_sincronizza_attiva();
            self.ricerca_aggiorna();
        } else {
            self.schede.push(Scheda::nuova(Some(path.clone()), &testo));
            let ultimo = self.schede.len() - 1;
            compiti.push(self.attiva_scheda(ultimo));
        }
        self.stato = path.display().to_string();

        if progetto_nuovo {
            // Nuovo progetto: stato di build/PDF azzerato e, se esiste, PDF gia' compilato.
            self.build_diagnostics.clear();
            self.lsp_diagnostics.clear();
            self.diagnostics.clear();
            self.ultimo_output = None;
            self.azzera_pdf();
            compiti.push(self.imposta_progetto(radice.clone()));
            let pdf = radice.with_extension("pdf");
            if pdf.is_file() {
                compiti.push(self.carica_pdf(BuildArtifacts::from_pdf(pdf)));
            }
        }

        match riga {
            Some(r) => compiti.push(self.vai_a_riga(r)),
            None => compiti.push(scrollable::scroll_to(
                id_scroll_editor(),
                scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
            )),
        }
        Task::batch(compiti)
    }

    /// Porta l'editor alla posizione sorgente indicata, aprendo il file in una scheda se serve.
    pub(crate) fn vai_a_sorgente(&mut self, posizione: SourceLocation) -> Task<Message> {
        let file = normalize_path(&posizione.file);
        if let Some(i) = self.indice_scheda(&file) {
            let t = self.attiva_scheda(i);
            return Task::batch([t, self.vai_a_riga(posizione.line)]);
        }
        self.riga_pendente = Some(posizione.line);
        Task::perform(
            async move { leggi(&file).await.map(|testo| (file, testo)) },
            |r| Message::Io(IoMessage::FileAperto(r)),
        )
    }

    pub(crate) fn scansiona_progetto(&self) -> Task<Message> {
        let Some(p) = &self.progetto else {
            return Task::none();
        };
        Task::perform(elenca_sorgenti(p.dir().to_path_buf()), |v| {
            Message::Io(IoMessage::ElencoProgetto(v))
        })
    }
}

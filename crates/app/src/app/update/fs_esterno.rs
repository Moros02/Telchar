//! Modifiche esterne ai file (`notify` -> `FsEvent`), CONTRACTS.md §9:
//! - `.tex`/`.bib` cambiato con buffer pulito -> ricarica silenziosa;
//! - con buffer modificato -> banner "Ricarica / Ignora" (non bloccante);
//! - `.pdf` non prodotto da una nostra build -> `PdfRequest::Load` (via `carica_pdf`);
//! - le nostre scritture e le build interne si filtrano per contenuto (vedi `fs_logic`).

use super::editor::stesso_file;
use crate::app::{Conflitto, IoMessage, Message, Telchar};
use crate::editor::sintassi::aggiorna_albero_intero;
use crate::fs_logic::{
    classifica, decidi, hash_bytes, hash_testo, pdf_da_ricaricare, Azione, FsEvent, TipoFile,
};
use crate::io::{leggi, IoError};
use crate::settings_io;
use iced::widget::text_editor;
use iced::Task;
use std::path::PathBuf;
use std::time::Duration;
use telchar_core::{normalize_path, BuildArtifacts};

/// Gli editor salvano con piu' scritture ravvicinate (temporaneo + rename): si aspetta che si calmi.
const DEBOUNCE_FS_MS: u64 = 250;

impl Telchar {
    pub(crate) fn update_fs(&mut self, messaggio: IoMessage) -> Task<Message> {
        match messaggio {
            IoMessage::Fs(evento) => self.fs_evento(evento),
            IoMessage::FsDebounce(path, token) => self.fs_scaduto(path, token),
            IoMessage::FsSorgenteLetto(path, risultato) => self.fs_sorgente_letto(path, risultato),
            IoMessage::FsPdfLetto(path, hash) => self.fs_pdf_letto(path, hash),
            IoMessage::ElencoProgetto(elenco) => {
                self.elenco_progetto = elenco;
                Task::none()
            }
            IoMessage::ConfigProgetto(testo) => {
                self.config_progetto_letta(testo);
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn fs_evento(&mut self, evento: FsEvent) -> Task<Message> {
        let path = normalize_path(evento.path());
        if classifica(&path).is_none() {
            return Task::none();
        }
        self.fs_token += 1;
        let token = self.fs_token;
        self.fs_debounce.insert(path.clone(), token);
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(DEBOUNCE_FS_MS)).await;
                (path, token)
            },
            |(p, t)| Message::Io(IoMessage::FsDebounce(p, t)),
        )
    }

    fn fs_scaduto(&mut self, path: PathBuf, token: u64) -> Task<Message> {
        // Solo l'ultimo evento per percorso (gli altri sono stati superati dal debounce).
        if self.fs_debounce.get(&path) != Some(&token) {
            return Task::none();
        }
        self.fs_debounce.remove(&path);

        match classifica(&path) {
            Some(TipoFile::Sorgente) => {
                let esiste = path.exists();
                let in_elenco = self.elenco_progetto.iter().any(|p| *p == path);
                let mut compiti: Vec<Task<Message>> = Vec::new();
                // File creato o rimosso: l'elenco del pannello File va rifatto.
                if esiste != in_elenco {
                    compiti.push(self.scansiona_progetto());
                }
                if self.indice_scheda(&path).is_some() {
                    if esiste {
                        compiti.push(Task::perform(
                            async move {
                                let r = leggi(&path).await;
                                (path, r)
                            },
                            |(p, r)| Message::Io(IoMessage::FsSorgenteLetto(p, r)),
                        ));
                    } else {
                        self.stato = format!("File rimosso dal disco: {}", path.display());
                    }
                }
                Task::batch(compiti)
            }
            Some(TipoFile::Pdf) => {
                // Durante una nostra build il PDF lo carica la fine della build.
                if self.in_compilazione() {
                    return Task::none();
                }
                Task::perform(
                    async move {
                        let hash = tokio::fs::read(&path).await.ok().map(|b| hash_bytes(&b));
                        (path, hash)
                    },
                    |(p, h)| Message::Io(IoMessage::FsPdfLetto(p, h)),
                )
            }
            Some(TipoFile::Config) => {
                let config = self
                    .progetto
                    .as_ref()
                    .map(|p| p.dir().join(settings_io::NOME_CONFIG));
                if config.as_deref() != Some(path.as_path()) {
                    return Task::none();
                }
                Task::perform(settings_io::leggi_se_esiste(path), |t| {
                    Message::Io(IoMessage::ConfigProgetto(t))
                })
            }
            None => Task::none(),
        }
    }

    fn fs_sorgente_letto(
        &mut self,
        path: PathBuf,
        risultato: Result<String, IoError>,
    ) -> Task<Message> {
        // Letture fallite: tipicamente un salvataggio atomico a meta'; l'evento successivo riprova.
        let Ok(testo_disco) = risultato else {
            return Task::none();
        };
        let Some(i) = self.indice_scheda(&path) else {
            return Task::none();
        };
        let (buffer, modificato) = if i == self.scheda_attiva {
            (self.contenuto.text(), self.modificato)
        } else {
            (self.schede[i].contenuto.text(), self.schede[i].modificato)
        };
        let azione = decidi(
            &testo_disco,
            &buffer,
            modificato,
            self.registro_fs.ultimo_scritto(&path),
            self.registro_fs.ignorato(&path),
        );
        let (nome, _) = self.etichetta_scheda(i);
        match azione {
            Azione::Ignora => {}
            Azione::RicaricaSilenziosa => {
                self.ricarica_scheda(i, testo_disco);
                self.stato = format!("«{nome}» ricaricato dal disco");
            }
            Azione::MostraBanner => {
                match self.conflitti.iter_mut().find(|c| stesso_file(&c.path, &path)) {
                    Some(c) => c.testo_disco = testo_disco,
                    None => self.conflitti.push(Conflitto { path, testo_disco }),
                }
                self.stato = format!("«{nome}» e' stato modificato su disco");
            }
        }
        Task::none()
    }

    fn fs_pdf_letto(&mut self, path: PathBuf, hash: Option<u64>) -> Task<Message> {
        let Some(hash) = hash else {
            return Task::none();
        };
        let atteso = self
            .pdf_artifacts
            .as_ref()
            .map(|a| normalize_path(&a.pdf))
            .or_else(|| {
                self.progetto
                    .as_ref()
                    .map(|p| normalize_path(&p.root.with_extension("pdf")))
            });
        if !pdf_da_ricaricare(
            &path,
            atteso.as_deref(),
            self.in_compilazione(),
            hash,
            self.pdf_hash,
        ) {
            return Task::none();
        }
        let artefatti = match &self.pdf_artifacts {
            Some(a) if normalize_path(&a.pdf) == path => a.clone(),
            _ => BuildArtifacts::from_pdf(path),
        };
        self.carica_pdf(artefatti)
    }

    /// `telchar.toml` del progetto letto (o scomparso): si rifanno i livelli 4 -> 3 -> 2.
    pub(crate) fn config_progetto_letta(&mut self, testo: Option<String>) {
        let dir = self.progetto.as_ref().map(|p| p.dir().to_path_buf());
        let (nuove, avvisi) = settings_io::costruisci(
            self.config_globale.as_deref(),
            testo.as_deref(),
            dir.as_deref(),
        );
        // I percorsi dei server (texlab, ltex) si applicano al prossimo avvio dell'app.
        self.impostazioni = nuove;
        if self.impostazioni.profile(&self.profilo).is_none() {
            let p = self.impostazioni.default_profile();
            self.profilo = p.name;
            self.motore = p.engine;
        }
        if let Some(a) = avvisi.first() {
            self.stato = format!("Configurazione: {a}");
        }
    }

    // ------------------------------------------------------------------ ricarica / banner

    /// Sostituisce il contenuto della scheda `i` con `testo` (buffer pulito) e informa i server.
    pub(crate) fn ricarica_scheda(&mut self, i: usize, testo: String) {
        if i >= self.schede.len() {
            return;
        }
        if let Some(p) = self.percorso_scheda(i).map(std::path::Path::to_path_buf) {
            self.conflitti.retain(|c| !stesso_file(&c.path, &p));
        }
        if i == self.scheda_attiva {
            self.contenuto = text_editor::Content::with_text(&testo);
            aggiorna_albero_intero(&mut self.syntax, &self.contenuto);
            self.undo_history.clear();
            self.modificato = false;
            self.completamento = None;
            self.lsp_sporco = true;
            self.lsp_flush();
            self.ricerca_aggiorna();
        } else {
            let path = self.schede[i].path.clone();
            let scheda = &mut self.schede[i];
            scheda.contenuto = text_editor::Content::with_text(&testo);
            aggiorna_albero_intero(&mut scheda.syntax, &scheda.contenuto);
            scheda.undo_history.clear();
            scheda.modificato = false;
            if let Some(p) = path {
                self.lsp_invia_testo(&p, testo);
            }
        }
    }

    /// Banner "Ricarica": rilegge dal disco il file della scheda attiva scartando le modifiche.
    pub(crate) fn conflitto_ricarica(&mut self) -> Task<Message> {
        let Some(c) = self.conflitto_attivo().cloned() else {
            return Task::none();
        };
        self.conflitti.retain(|x| !stesso_file(&x.path, &c.path));
        self.registro_fs.dimentica(&c.path);
        self.ricarica_scheda(self.scheda_attiva, c.testo_disco);
        self.stato = format!("{} ricaricato dal disco", c.path.display());
        Task::none()
    }

    /// Banner "Ignora": si tiene il buffer; la stessa versione su disco non riproporra' il banner.
    pub(crate) fn conflitto_ignora(&mut self) -> Task<Message> {
        let Some(c) = self.conflitto_attivo().cloned() else {
            return Task::none();
        };
        self.conflitti.retain(|x| !stesso_file(&x.path, &c.path));
        self.registro_fs.ignora(&c.path, hash_testo(&c.testo_disco));
        Task::none()
    }
}

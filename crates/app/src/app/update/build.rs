use super::editor::stesso_file;
use super::io::salva_progetto;
use crate::app::scheduler::{Richiesta, Termine};
use crate::app::{BuildEventMsg, IoMessage, Message, SalvatiProgetto, Telchar};
use crate::io::IoError;
use iced::futures::stream::{self, Stream};
use iced::Task;
use std::path::PathBuf;
use telchar_build::{
    start, BuildEvent, BuildHandle, BuildId, BuildRequest, CompileError, CompileOutput,
    EventReceiver,
};
use telchar_core::{
    parse_magic_comments, resolve_files, risolvi_motore, risolvi_radice, BuildProfile,
};
use telchar_lsp::LspRequest;

fn flusso_eventi(rx: EventReceiver) -> impl Stream<Item = BuildEvent> {
    stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|e| (e, rx)) })
}

impl Telchar {
    pub(crate) fn in_compilazione(&self) -> bool {
        self.scheduler.in_corso().is_some()
    }

    /// Scheduler: con una build in corso la richiesta si accoda (coalescenza), altrimenti
    /// si salva e si parte.
    pub(crate) fn avvia_build(&mut self) -> Task<Message> {
        match self.scheduler.richiedi() {
            Richiesta::InCoda => {
                self.stato = "Compilazione in coda...".into();
                Task::none()
            }
            Richiesta::Avvia(id) => {
                self.stato = "Salvataggio...".into();
                // Prima di compilare `Project::root` si salvano TUTTI i buffer modificati del
                // progetto (un `\include` legge i file da disco), non solo quello attivo.
                let altri = self.altre_schede_modificate();
                for (p, t) in &altri {
                    self.registro_fs.registra_scrittura(p, t);
                }
                let testo = self.contenuto.text();
                if let Some(p) = &self.file_corrente {
                    self.registro_fs.registra_scrittura(p, &testo);
                }
                Task::perform(
                    salva_progetto(self.file_corrente.clone(), testo, altri),
                    move |r| Message::Io(IoMessage::SalvatoPerCompilare(id, r)),
                )
            }
        }
    }

    pub(crate) fn annulla_build(&mut self) -> Task<Message> {
        let Some(id) = self.scheduler.annulla() else {
            return Task::none();
        };
        match self.canceller.take() {
            Some(canceller) => {
                canceller.cancel();
                self.stato = "Annullamento...".into();
            }
            None => {
                // Ancora in fase di salvataggio: non c'e' nessun processo da terminare.
                self.scheduler.termina(id);
                self.stato = "Compilazione annullata".into();
            }
        }
        Task::none()
    }

    pub(crate) fn salvato_per_compilare(
        &mut self,
        id: BuildId,
        risultato: Result<SalvatiProgetto, IoError>,
    ) -> Task<Message> {
        // Build annullata o superata durante il salvataggio.
        if !self.scheduler.e_corrente(id) {
            return Task::none();
        }
        match risultato {
            Ok(salvati) => {
                // `modificato` si azzera qui (al salvataggio), non a fine compilazione:
                // cosi' le modifiche fatte mentre il motore gira non vengono "perse".
                for p in &salvati.altri {
                    if let Some(i) = self.indice_scheda(p) {
                        if i != self.scheda_attiva {
                            self.schede[i].modificato = false;
                        }
                    }
                    self.conflitti.retain(|c| !stesso_file(&c.path, p));
                    // I server hanno gia' il testo (sincronizzato al cambio scheda): basta didSave.
                    self.lsp_invia(LspRequest::DidSave { path: p.to_path_buf() });
                }
                let path = salvati.attivo;
                self.modificato = false;
                self.file_corrente = Some(path.clone());
                self.conflitti.retain(|c| !stesso_file(&c.path, &path));
                // Il salvataggio vale anche per i server LSP (didSave, o didOpen al primo salvataggio).
                self.lsp_dopo_salvataggio(&path);
                self.avvia_esecuzione(id, path)
            }
            Err(e) => {
                self.scheduler.annulla();
                self.scheduler.termina(id);
                // Se l'utente annulla il dialogo di salvataggio non e' un errore.
                self.stato = match e {
                    IoError::Annullato => "Compilazione annullata".into(),
                    altro => altro.to_string(),
                };
                Task::none()
            }
        }
    }

    fn avvia_esecuzione(&mut self, id: BuildId, path: PathBuf) -> Task<Message> {
        let testo = self.contenuto.text();
        let magic = parse_magic_comments(&testo);
        // Un file incluso (magic root, oppure senza `\documentclass` con un progetto aperto) si
        // compila sempre dalla radice del progetto. Percorso assoluto e normalizzato.
        let root = risolvi_radice(
            &path,
            &testo,
            self.progetto.as_ref().map(|p| p.root.as_path()),
        );
        // Precedenza: magic comment > motore scelto (profilo o toolbar).
        let motore = risolvi_motore(&magic, self.motore);
        let profile = self
            .impostazioni
            .profile(&self.profilo)
            .cloned()
            .unwrap_or_else(BuildProfile::builtin_final)
            .with_engine(motore);
        // Primo progetto (buffer senza nome appena salvato): la radice diventa il progetto.
        let task_progetto = if self.progetto.is_none() {
            self.imposta_progetto(root.clone())
        } else {
            Task::none()
        };
        let impronta_precedente = self
            .impronta_bib
            .as_ref()
            .filter(|(r, _)| *r == root)
            .map(|(_, i)| i.clone());

        self.radice_build = Some(root.clone());
        self.stato = "Compilazione in corso...".into();
        self.imposta_log("Esecuzione build...");

        let BuildHandle {
            events, canceller, ..
        } = start(BuildRequest {
            id,
            root,
            profile,
            impronta_precedente,
        });
        self.canceller = Some(canceller);

        Task::batch([
            task_progetto,
            Task::run(flusso_eventi(events), |evento| {
                Message::Build(BuildEventMsg::Evento(evento))
            }),
        ])
    }

    pub(crate) fn update_build(&mut self, messaggio: BuildEventMsg) -> Task<Message> {
        match messaggio {
            BuildEventMsg::Evento(evento) => match evento {
                BuildEvent::StepStarted {
                    id, description, ..
                } => {
                    if self.scheduler.e_corrente(id) {
                        self.stato = format!("{description}...");
                    }
                    Task::none()
                }
                BuildEvent::Finished { id, result } => self.build_finita(id, result),
                BuildEvent::Cancelled { id } => self.build_annullata(id),
                _ => Task::none(),
            },
        }
    }

    fn build_finita(
        &mut self,
        id: BuildId,
        risultato: Result<CompileOutput, CompileError>,
    ) -> Task<Message> {
        let termine = self.scheduler.termina(id);
        if termine == Termine::Scartato {
            return Task::none();
        }
        self.canceller = None;

        let task = match risultato {
            Ok(out) => {
                self.stato = format!(
                    "OK -> {} ({} passate)",
                    out.artifacts.pdf.display(),
                    out.passate
                );
                self.imposta_log(&out.log_output);
                // Gli errori della build sono autorevoli: restano separati dagli avvisi live
                // dell'LSP e la vista unificata li mostra per primi.
                self.build_diagnostics = self.diagnostiche_assolute(out.diagnostics.clone());
                self.ricalcola_diagnostiche();
                self.impronta_bib = match (&self.radice_build, &out.impronta) {
                    (Some(radice), Some(impronta)) => Some((radice.clone(), impronta.clone())),
                    _ => None,
                };

                // Nuova generazione: il PDF e' letto in RAM e inviato al worker; pagina,
                // zoom e posizione di scorrimento correnti si mantengono.
                let carica_pdf = self.carica_pdf(out.artifacts.clone());
                self.ultimo_output = Some(out);
                carica_pdf
            }
            Err(err) => {
                self.stato = format!("Errore di compilazione (codice: {:?})", err.exit_code);
                self.imposta_log(&err.log_output);
                self.build_diagnostics = self.diagnostiche_assolute(err.diagnostics);
                self.ricalcola_diagnostiche();
                Task::none()
            }
        };
        self.dopo_build(termine, task)
    }

    fn build_annullata(&mut self, id: BuildId) -> Task<Message> {
        let termine = self.scheduler.termina(id);
        if termine == Termine::Scartato {
            return Task::none();
        }
        self.canceller = None;
        self.stato = "Compilazione annullata".into();
        self.imposta_log("Compilazione annullata.");
        self.dopo_build(termine, Task::none())
    }

    /// I percorsi del log sono relativi alla cartella da cui e' partito TeX (la radice della
    /// build): li si rende assoluti e normalizzati, cosi' coincidono con i percorsi delle schede
    /// e con le chiavi delle diagnostiche LSP.
    fn diagnostiche_assolute(
        &self,
        mut diagnostiche: Vec<telchar_core::Diagnostic>,
    ) -> Vec<telchar_core::Diagnostic> {
        let base = self.cartella_base().unwrap_or_default();
        resolve_files(&mut diagnostiche, &base);
        diagnostiche
    }

    /// Una richiesta arrivata durante la build produce una sola nuova build.
    fn dopo_build(&mut self, termine: Termine, task: Task<Message>) -> Task<Message> {
        if termine == Termine::Riparti {
            Task::batch([task, self.avvia_build()])
        } else {
            task
        }
    }
}

use super::io::salva;
use crate::app::scheduler::{Richiesta, Termine};
use crate::app::{BuildEventMsg, IoMessage, Message, Telchar};
use crate::io::IoError;
use iced::futures::stream::{self, Stream};
use iced::Task;
use std::path::PathBuf;
use telchar_build::{
    start, BuildEvent, BuildHandle, BuildId, BuildRequest, CompileError, CompileOutput,
    EventReceiver,
};
use telchar_core::{parse_magic_comments, BuildProfile};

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
                Task::perform(
                    salva(self.file_corrente.clone(), self.contenuto.text()),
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
        risultato: Result<PathBuf, IoError>,
    ) -> Task<Message> {
        // Build annullata o superata durante il salvataggio.
        if !self.scheduler.e_corrente(id) {
            return Task::none();
        }
        match risultato {
            Ok(path) => {
                // `modificato` si azzera qui (al salvataggio), non a fine compilazione:
                // cosi' le modifiche fatte mentre il motore gira non vengono "perse".
                self.modificato = false;
                self.file_corrente = Some(path.clone());
                // Il salvataggio vale anche per il server LSP (didSave, o didOpen al primo salvataggio).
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
        let magic = parse_magic_comments(&self.contenuto.text());
        let root = match (&magic.root, path.parent()) {
            (Some(r), Some(cartella)) => cartella.join(r),
            (Some(r), None) => r.clone(),
            (None, _) => path.clone(),
        };
        let motore = magic.program.unwrap_or(self.motore);
        let profile = BuildProfile::from_preset(self.profilo).with_engine(motore);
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

        Task::run(flusso_eventi(events), |evento| {
            Message::Build(BuildEventMsg::Evento(evento))
        })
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
                self.build_diagnostics = out.diagnostics.clone();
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
                self.build_diagnostics = err.diagnostics;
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

    /// Una richiesta arrivata durante la build produce una sola nuova build.
    fn dopo_build(&mut self, termine: Termine, task: Task<Message>) -> Task<Message> {
        if termine == Termine::Riparti {
            Task::batch([task, self.avvia_build()])
        } else {
            task
        }
    }
}

use super::editor::stesso_file;
use super::io::salva_progetto;
use crate::app::scheduler::{Richiesta, Termine};
use crate::app::{
    tronca_log_se_necessario, BuildEventMsg, IoMessage, Message, SalvatiProgetto, SchedaInferiore,
    Telchar, MAX_CARATTERI_LOG_BUILD,
};
use crate::io::IoError;
use iced::futures::stream::{self, Stream};
use iced::widget::text_editor::{self, Action, Edit, Motion};
use iced::Task;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use telchar_build::{BuildCanceller, BuildEvent, BuildId, CompileError, CompileOutput};
use telchar_core::{
    parse_magic_comments, resolve_files, risolvi_catena, risolvi_radice, CommandContext,
    ResolvedStep,
};
use telchar_lsp::LspRequest;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{interval, MissedTickBehavior};

fn flusso_eventi(rx: mpsc::UnboundedReceiver<BuildEvent>) -> impl Stream<Item = BuildEvent> {
    stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|e| (e, rx)) })
}

fn normalizza_fine_riga(testo: &str) -> String {
    testo.replace("\r\n", "\n")
}

fn accoda_in_editor<Renderer: iced::advanced::text::Renderer>(
    content: &mut text_editor::Content<Renderer>,
    buffer_accumulato: &str,
    frammento: &str,
) {
    let normalizzato = normalizza_fine_riga(frammento);
    if normalizzato.is_empty() {
        return;
    }

    if content.text().is_empty() && !buffer_accumulato.is_empty() {
        *content = text_editor::Content::with_text(buffer_accumulato);
        content.perform(Action::Move(Motion::DocumentEnd));
        return;
    }

    // Dopo `Content::with_text` (es. `imposta_log_in_editor` dopo un troncamento) un testo che
    // termina con '\n' NON produce una riga finale vuota: il cursore a fine documento resta in
    // fondo all'ultima riga piena. `Content::text()` non aiuta, perche' aggiunge sempre un '\n'
    // finale. Si guarda quindi l'ultima riga reale dell'editor: se e' piena ma il buffer
    // accumulato indica che il frammento inizia su una nuova riga, va inserito il '\n'
    // mancante, cosi' il risultato coincide con `Content::with_text`.
    let ultima_riga_piena = content
        .line(content.line_count().saturating_sub(1))
        .is_some_and(|riga| !riga.is_empty());
    let needs_leading_newline = ultima_riga_piena
        && buffer_accumulato
            .strip_suffix(&normalizzato)
            .is_some_and(|prefix| prefix.ends_with('\n'));

    content.perform(Action::Move(Motion::DocumentEnd));
    if needs_leading_newline {
        content.perform(Action::Edit(Edit::Paste(Arc::new("\n".to_string()))));
        content.perform(Action::Move(Motion::DocumentEnd));
    }
    content.perform(Action::Edit(Edit::Paste(Arc::new(normalizzato))));
    content.perform(Action::Move(Motion::DocumentEnd));
}

fn imposta_log_in_editor<Renderer: iced::advanced::text::Renderer>(
    content: &mut text_editor::Content<Renderer>,
    testo: &str,
) {
    let normalizzato = normalizza_fine_riga(testo);
    *content = text_editor::Content::with_text(&normalizzato);
    content.perform(Action::Move(Motion::DocumentEnd));
}

/// Adatta gli argomenti di un comando di compilazione per la modalita' interattiva,
/// sostituendo `-interaction=nonstopmode` / `batchmode` con `-interaction=errorstopmode`.
fn adatta_argomenti_interattivi(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut sostituisci_prossimo = false;

    for arg in args {
        if sostituisci_prossimo {
            sostituisci_prossimo = false;
            if arg.eq_ignore_ascii_case("nonstopmode") || arg.eq_ignore_ascii_case("batchmode") {
                out.push("errorstopmode".to_string());
            } else {
                out.push(arg.clone());
            }
            continue;
        }

        if arg == "-interaction" || arg == "--interaction" {
            out.push(arg.clone());
            sostituisci_prossimo = true;
            continue;
        }

        if let Some(val) = arg.strip_prefix("-interaction=") {
            if val.eq_ignore_ascii_case("nonstopmode") || val.eq_ignore_ascii_case("batchmode") {
                out.push("-interaction=errorstopmode".to_string());
                continue;
            }
        }

        if let Some(val) = arg.strip_prefix("--interaction=") {
            if val.eq_ignore_ascii_case("nonstopmode") || val.eq_ignore_ascii_case("batchmode") {
                out.push("--interaction=errorstopmode".to_string());
                continue;
            }
        }

        out.push(arg.clone());
    }

    out
}

impl Telchar {
    pub(crate) fn in_compilazione(&self) -> bool {
        self.scheduler.in_corso().is_some()
    }

    fn appendi_output_build(&mut self, chunk: &str) {
        if !self.pannello_inferiore_aperto || self.scheda_inferiore != SchedaInferiore::Output {
            return;
        }
        let pulito = normalizza_fine_riga(&super::terminale::pulisci_ansi(chunk));
        if pulito.is_empty() {
            return;
        }
        let era_vuoto = self.build_log_buffer.is_empty();
        self.build_log_buffer.push_str(&pulito);
        if self.build_log_buffer.len() <= MAX_CARATTERI_LOG_BUILD {
            if era_vuoto {
                self.log_content = text_editor::Content::new();
            }
            accoda_in_editor(&mut self.log_content, &self.build_log_buffer, &pulito);
        } else {
            tronca_log_se_necessario(&mut self.build_log_buffer);
            imposta_log_in_editor(&mut self.log_content, &self.build_log_buffer);
        }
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
        self.build_stdin_tx = None;
        self.build_stdin_input.clear();
        self.build_log_condiviso = None;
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
                    self.lsp_invia(LspRequest::DidSave {
                        path: p.to_path_buf(),
                    });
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
                self.build_stdin_tx = None;
                self.build_stdin_input.clear();
                self.build_log_condiviso = None;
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
        let _magic = parse_magic_comments(&testo);
        // Un file incluso (magic root, oppure senza `\documentclass` con un progetto aperto) si
        // compila sempre dalla radice del progetto. Percorso assoluto e normalizzato.
        let root = risolvi_radice(
            &path,
            &testo,
            self.progetto.as_ref().map(|p| p.root.as_path()),
        );

        // Primo progetto (buffer senza nome appena salvato): la radice diventa il progetto.
        let task_progetto = if self.progetto.is_none() {
            self.imposta_progetto(root.clone())
        } else {
            Task::none()
        };

        let ctx = CommandContext::new(&root);
        let passi = match risolvi_catena(
            &self.impostazioni.build_options.meta.compila_e_visualizza,
            &self.impostazioni.build_options,
            &ctx,
        ) {
            Ok(passi) => passi,
            Err(e) => {
                self.scheduler.termina(id);
                self.build_stdin_tx = None;
                self.build_stdin_input.clear();
                self.build_log_condiviso = None;
                self.stato = format!("Errore catena di compilazione: {e:?}");
                self.imposta_log(&format!("Errore risoluzione catena: {e:?}"));
                if self.impostazioni.build_options.opzioni.mostra_log_su_errore {
                    self.pannello_inferiore_aperto = true;
                    self.scheda_inferiore = SchedaInferiore::Output;
                    self.aggiorna_stato_streaming_build();
                }
                return task_progetto;
            }
        };

        let dir_lavoro = root
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        let pdf_atteso = root.with_extension("pdf");

        let modalita_interattiva = self
            .impostazioni
            .build_options
            .opzioni
            .modalita_interattiva_build;

        self.radice_build = Some(root);
        self.build_log_buffer.clear();
        self.build_stdin_input.clear();

        let stdin_rx = if modalita_interattiva {
            let (stdin_tx, stdin_rx) = mpsc::unbounded_channel();
            self.build_stdin_tx = Some(stdin_tx);
            self.pannello_inferiore_aperto = true;
            self.scheda_inferiore = SchedaInferiore::Output;
            self.aggiorna_stato_streaming_build();
            Some(stdin_rx)
        } else {
            self.build_stdin_tx = None;
            None
        };

        let (canceller, cancel_rx) = BuildCanceller::nuova_coppia();
        self.canceller = Some(canceller);

        let (evt_tx, evt_rx) = mpsc::unbounded_channel();
        let log_condiviso = Arc::new(Mutex::new(String::new()));
        self.build_log_condiviso = Some(Arc::clone(&log_condiviso));
        let streaming_attivo = Arc::clone(&self.build_streaming_attivo);

        self.stato = if modalita_interattiva {
            "Compilazione interattiva in corso...".into()
        } else {
            "Compilazione in corso...".into()
        };
        self.imposta_log("Esecuzione build...");

        tokio::spawn(async move {
            esegui_catena(
                id,
                passi,
                dir_lavoro,
                pdf_atteso,
                modalita_interattiva,
                stdin_rx,
                cancel_rx,
                evt_tx,
                log_condiviso,
                streaming_attivo,
            )
            .await;
        });

        Task::batch([
            task_progetto,
            Task::run(flusso_eventi(evt_rx), |evento| {
                Message::Build(BuildEventMsg::Evento(evento))
            }),
        ])
    }

    pub(crate) fn update_build(&mut self, messaggio: BuildEventMsg) -> Task<Message> {
        match messaggio {
            BuildEventMsg::Evento(evento) => match evento {
                BuildEvent::StepStarted {
                    id,
                    index,
                    total,
                    description,
                } => {
                    if self.scheduler.e_corrente(id) {
                        if total > 1 {
                            self.stato =
                                format!("Passo {}/{}: {description}...", index + 1, total);
                        } else {
                            self.stato = format!("{description}...");
                        }
                        if index > 0 {
                            self.appendi_output_build(&format!(
                                "\n=== Passo {}/{}: {description} ===\n",
                                index + 1,
                                total
                            ));
                        }
                    }
                    Task::none()
                }
                BuildEvent::Output { id, text } => {
                    if self.scheduler.e_corrente(id) {
                        self.appendi_output_build(&text);
                    }
                    Task::none()
                }
                BuildEvent::Finished { id, result } => self.build_finita(id, result),
                BuildEvent::Cancelled { id } => self.build_annullata(id),
                _ => Task::none(),
            },
            BuildEventMsg::StdinInput(testo) => {
                self.build_stdin_input = testo;
                Task::none()
            }
            BuildEventMsg::InviaStdin => {
                let riga = std::mem::take(&mut self.build_stdin_input);
                if let Some(tx) = self.build_stdin_tx.clone() {
                    self.appendi_output_build(&format!("> {riga}\n"));
                    if tx.send(riga).is_err() {
                        self.build_stdin_tx = None;
                        self.appendi_output_build(
                            "\n[Impossibile inviare su stdin: processo chiuso]\n",
                        );
                    }
                }
                Task::none()
            }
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
        self.build_stdin_tx = None;
        self.build_stdin_input.clear();
        self.build_log_condiviso = None;

        let era_visibile =
            self.pannello_inferiore_aperto && self.scheda_inferiore == SchedaInferiore::Output;

        let task = match risultato {
            Ok(out) => {
                self.stato = format!(
                    "OK -> {} ({} passate)",
                    out.artifacts.pdf.display(),
                    out.passate
                );
                if (!era_visibile || self.build_log_buffer.trim().is_empty())
                    && !out.log_output.is_empty()
                {
                    let mut pulito = super::terminale::pulisci_ansi(&out.log_output);
                    tronca_log_se_necessario(&mut pulito);
                    self.build_log_buffer = pulito;
                    imposta_log_in_editor(&mut self.log_content, &self.build_log_buffer);
                }
                self.build_diagnostics = self.diagnostiche_assolute(out.diagnostics.clone());
                self.ricalcola_diagnostiche();
                self.impronta_bib = match (&self.radice_build, &out.impronta) {
                    (Some(radice), Some(impronta)) => Some((radice.clone(), impronta.clone())),
                    _ => None,
                };

                let carica_pdf = self.carica_pdf(out.artifacts.clone());
                self.ultimo_output = Some(out);
                carica_pdf
            }
            Err(err) => {
                self.stato = format!("Errore di compilazione (codice: {:?})", err.exit_code);
                if (!era_visibile || self.build_log_buffer.trim().is_empty())
                    && !err.log_output.is_empty()
                {
                    let mut pulito = super::terminale::pulisci_ansi(&err.log_output);
                    tronca_log_se_necessario(&mut pulito);
                    self.build_log_buffer = pulito;
                    imposta_log_in_editor(&mut self.log_content, &self.build_log_buffer);
                }
                if self.impostazioni.build_options.opzioni.mostra_log_su_errore {
                    self.pannello_inferiore_aperto = true;
                    self.scheda_inferiore = SchedaInferiore::Output;
                    self.aggiorna_stato_streaming_build();
                }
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
        self.build_stdin_tx = None;
        self.build_stdin_input.clear();

        let log_parziale = self
            .build_log_condiviso
            .take()
            .and_then(|c| c.lock().ok().map(|g| g.clone()))
            .unwrap_or_default();
        let visibile =
            self.pannello_inferiore_aperto && self.scheda_inferiore == SchedaInferiore::Output;

        self.stato = "Compilazione annullata".into();
        if !visibile && !log_parziale.is_empty() {
            let mut pulito = super::terminale::pulisci_ansi(&log_parziale);
            pulito.push_str("\n[Compilazione annullata]\n");
            tronca_log_se_necessario(&mut pulito);
            self.build_log_buffer = pulito;
            imposta_log_in_editor(&mut self.log_content, &self.build_log_buffer);
        } else if self.build_log_buffer.trim().is_empty() {
            self.imposta_log("Compilazione annullata.");
        } else {
            self.appendi_output_build("\n[Compilazione annullata]\n");
        }
        self.dopo_build(termine, Task::none())
    }

    fn diagnostiche_assolute(
        &self,
        mut diagnostiche: Vec<telchar_core::Diagnostic>,
    ) -> Vec<telchar_core::Diagnostic> {
        let base = self.cartella_base().unwrap_or_default();
        resolve_files(&mut diagnostiche, &base);
        diagnostiche
    }

    fn dopo_build(&mut self, termine: Termine, task: Task<Message>) -> Task<Message> {
        if termine == Termine::Riparti {
            Task::batch([task, self.avvia_build()])
        } else {
            task
        }
    }
}

const ESTENSIONI_AUX: &[&str] = &[
    "aux", "toc", "lof", "lot", "out", "bbl", "bcf", "nav", "snm", "vrb",
];

async fn salva_snapshot_aux(
    pdf_atteso: &std::path::Path,
    dir_lavoro: &std::path::Path,
) -> Vec<(PathBuf, Vec<u8>)> {
    let mut snapshot = Vec::new();
    for ext in ESTENSIONI_AUX {
        let p = pdf_atteso.with_extension(ext);
        if let Ok(dati) = tokio::fs::read(&p).await {
            snapshot.push((p, dati));
        }
    }
    if let Ok(mut entries) = tokio::fs::read_dir(dir_lavoro).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("aux")
                && !snapshot.iter().any(|(esistente, _)| esistente == &p)
            {
                if let Ok(dati) = tokio::fs::read(&p).await {
                    snapshot.push((p, dati));
                }
            }
        }
    }
    snapshot
}

async fn ripristina_snapshot_aux(snapshot: Vec<(PathBuf, Vec<u8>)>) {
    for (path, dati) in snapshot {
        let _ = tokio::fs::write(path, dati).await;
    }
}

async fn termina_albero_processo(child: &mut Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    let _ = child.kill().await;
}

async fn inoltra_output_build<R: AsyncRead + Unpin>(
    mut reader: R,
    id: BuildId,
    evt_tx: mpsc::UnboundedSender<BuildEvent>,
    log_condiviso: Arc<Mutex<String>>,
    streaming_attivo: Arc<AtomicBool>,
) {
    fn registra_testo(
        testo: &str,
        log_condiviso: &Mutex<String>,
        streaming_attivo: &AtomicBool,
        buffer_coalescenza: &mut String,
    ) {
        {
            let mut guard = log_condiviso.lock().unwrap_or_else(|e| e.into_inner());
            guard.push_str(testo);
        }
        if streaming_attivo.load(Ordering::Acquire) {
            buffer_coalescenza.push_str(testo);
        } else if !buffer_coalescenza.is_empty() {
            buffer_coalescenza.clear();
        }
    }

    let mut buf = [0u8; 4096];
    let mut pendenti: Vec<u8> = Vec::new();
    let mut buffer_coalescenza = String::new();
    let mut intervallo = interval(Duration::from_millis(60));
    intervallo.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            res = reader.read(&mut buf) => {
                match res {
                    Ok(0) => break,
                    Ok(n) => {
                        pendenti.extend_from_slice(&buf[..n]);
                        let mut valid_up_to = 0;
                        loop {
                            match std::str::from_utf8(&pendenti[valid_up_to..]) {
                                Ok(s) => {
                                    valid_up_to += s.len();
                                    break;
                                }
                                Err(e) => {
                                    valid_up_to += e.valid_up_to();
                                    match e.error_len() {
                                        Some(len) => {
                                            let testo = String::from_utf8_lossy(
                                                &pendenti[..valid_up_to + len],
                                            );
                                            registra_testo(
                                                &testo,
                                                &log_condiviso,
                                                &streaming_attivo,
                                                &mut buffer_coalescenza,
                                            );
                                            pendenti.drain(..valid_up_to + len);
                                            valid_up_to = 0;
                                        }
                                        None => break,
                                    }
                                }
                            }
                        }
                        if valid_up_to > 0 {
                            let testo = String::from_utf8_lossy(&pendenti[..valid_up_to]);
                            registra_testo(
                                &testo,
                                &log_condiviso,
                                &streaming_attivo,
                                &mut buffer_coalescenza,
                            );
                            pendenti.drain(..valid_up_to);
                        }
                    }
                    Err(err) => {
                        let msg = format!("\n[Errore lettura output build: {err}]\n");
                        registra_testo(
                            &msg,
                            &log_condiviso,
                            &streaming_attivo,
                            &mut buffer_coalescenza,
                        );
                        break;
                    }
                }
            }
            _ = intervallo.tick() => {
                if !buffer_coalescenza.is_empty() {
                    if streaming_attivo.load(Ordering::Acquire) {
                        let testo = std::mem::take(&mut buffer_coalescenza);
                        let _ = evt_tx.send(BuildEvent::Output { id, text: testo });
                    } else {
                        buffer_coalescenza.clear();
                    }
                }
            }
        }
    }

    if !pendenti.is_empty() {
        let testo = String::from_utf8_lossy(&pendenti);
        registra_testo(
            &testo,
            &log_condiviso,
            &streaming_attivo,
            &mut buffer_coalescenza,
        );
    }

    if !buffer_coalescenza.is_empty() && streaming_attivo.load(Ordering::Acquire) {
        let testo = std::mem::take(&mut buffer_coalescenza);
        let _ = evt_tx.send(BuildEvent::Output { id, text: testo });
    }
}

#[allow(clippy::too_many_arguments)]
async fn esegui_catena(
    id: BuildId,
    passi: Vec<ResolvedStep>,
    dir_lavoro: PathBuf,
    pdf_atteso: PathBuf,
    modalita_interattiva: bool,
    mut stdin_rx: Option<mpsc::UnboundedReceiver<String>>,
    mut cancel_rx: oneshot::Receiver<()>,
    evt_tx: mpsc::UnboundedSender<BuildEvent>,
    log_condiviso: Arc<Mutex<String>>,
    streaming_attivo: Arc<AtomicBool>,
) {
    let snapshot_aux = salva_snapshot_aux(&pdf_atteso, &dir_lavoro).await;
    let mut passate = 0usize;

    let passi_esterni: Vec<(String, Vec<String>)> = passi
        .into_iter()
        .filter_map(|passo| match passo {
            ResolvedStep::External { program, args, .. } => Some((program, args)),
            ResolvedStep::InternalPdfView { .. } => None,
        })
        .collect();
    let total = passi_esterni.len();

    for (index, (program, raw_args)) in passi_esterni.into_iter().enumerate() {
        passate += 1;
        let args = if modalita_interattiva {
            adatta_argomenti_interattivi(&raw_args)
        } else {
            raw_args
        };

        let _ = evt_tx.send(BuildEvent::StepStarted {
            id,
            index,
            total,
            description: format!("Esecuzione {program}"),
        });

        let mut cmd = Command::new(&program);
        cmd.args(&args)
            .current_dir(&dir_lavoro)
            .env("max_print_line", "1000")
            .stdin(if modalita_interattiva {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("\nImpossibile avviare `{program}`: {e}\n");
                if streaming_attivo.load(Ordering::Acquire) {
                    let _ = evt_tx.send(BuildEvent::Output {
                        id,
                        text: msg.clone(),
                    });
                }
                let log_totale = {
                    let mut guard = log_condiviso.lock().unwrap_or_else(|e| e.into_inner());
                    guard.push_str(&msg);
                    guard.clone()
                };
                ripristina_snapshot_aux(snapshot_aux).await;
                let _ = evt_tx.send(BuildEvent::Finished {
                    id,
                    result: Err(CompileError {
                        exit_code: None,
                        log_output: log_totale,
                        diagnostics: Vec::new(),
                    }),
                });
                return;
            }
        };

        let mut child_stdin = child.stdin.take();

        let out_task = child.stdout.take().map(|stdout| {
            let tx = evt_tx.clone();
            let log = Arc::clone(&log_condiviso);
            let attivo = Arc::clone(&streaming_attivo);
            tokio::spawn(async move {
                inoltra_output_build(stdout, id, tx, log, attivo).await;
            })
        });

        let err_task = child.stderr.take().map(|stderr| {
            let tx = evt_tx.clone();
            let log = Arc::clone(&log_condiviso);
            let attivo = Arc::clone(&streaming_attivo);
            tokio::spawn(async move {
                inoltra_output_build(stderr, id, tx, log, attivo).await;
            })
        });

        let status_res = loop {
            tokio::select! {
                stato = child.wait() => {
                    break stato;
                }
                riga = async {
                    match stdin_rx.as_mut() {
                        Some(rx) => rx.recv().await,
                        None => std::future::pending().await,
                    }
                } => {
                    match riga {
                        Some(line) => {
                            if let Some(ref mut stdin) = child_stdin {
                                let payload = format!("{line}\n");
                                if stdin.write_all(payload.as_bytes()).await.is_err() {
                                    child_stdin = None;
                                } else {
                                    let _ = stdin.flush().await;
                                }
                            }
                        }
                        None => {
                            stdin_rx = None;
                            child_stdin = None;
                        }
                    }
                }
                _ = &mut cancel_rx => {
                    termina_albero_processo(&mut child).await;
                    if let Some(t) = out_task {
                        let _ = t.await;
                    }
                    if let Some(t) = err_task {
                        let _ = t.await;
                    }
                    ripristina_snapshot_aux(snapshot_aux).await;
                    let _ = evt_tx.send(BuildEvent::Cancelled { id });
                    return;
                }
            }
        };

        drop(child_stdin);
        if let Some(t) = out_task {
            let _ = t.await;
        }
        if let Some(t) = err_task {
            let _ = t.await;
        }

        let log_totale = log_condiviso
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();

        match status_res {
            Ok(status) if status.success() => {}
            Ok(status) => {
                ripristina_snapshot_aux(snapshot_aux).await;
                let _ = evt_tx.send(BuildEvent::Finished {
                    id,
                    result: Err(CompileError {
                        exit_code: status.code(),
                        log_output: log_totale,
                        diagnostics: Vec::new(),
                    }),
                });
                return;
            }
            Err(e) => {
                let msg = format!("\nErrore attesa processo `{program}`: {e}\n");
                if streaming_attivo.load(Ordering::Acquire) {
                    let _ = evt_tx.send(BuildEvent::Output {
                        id,
                        text: msg.clone(),
                    });
                }
                let log_totale = {
                    let mut guard = log_condiviso.lock().unwrap_or_else(|e| e.into_inner());
                    guard.push_str(&msg);
                    guard.clone()
                };
                ripristina_snapshot_aux(snapshot_aux).await;
                let _ = evt_tx.send(BuildEvent::Finished {
                    id,
                    result: Err(CompileError {
                        exit_code: None,
                        log_output: log_totale,
                        diagnostics: Vec::new(),
                    }),
                });
                return;
            }
        }
    }

    let log_totale = log_condiviso
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();

    let synctex_atteso = pdf_atteso.with_extension("synctex.gz");
    let log_atteso = pdf_atteso.with_extension("log");
    let aux_atteso = pdf_atteso.with_extension("aux");
    let bbl_atteso = pdf_atteso.with_extension("bbl");
    let bcf_atteso = pdf_atteso.with_extension("bcf");

    let _ = evt_tx.send(BuildEvent::Finished {
        id,
        result: Ok(CompileOutput {
            artifacts: telchar_build::BuildArtifacts {
                pdf: pdf_atteso,
                synctex: synctex_atteso,
                log: log_atteso,
                aux: aux_atteso,
                bbl: bbl_atteso,
                bcf: bcf_atteso,
            },
            passate,
            log_output: log_totale,
            diagnostics: Vec::new(),
            impronta: None,
        }),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;

    #[test]
    fn sostituisce_interaction_nonstopmode_e_batchmode() {
        let args = vec![
            "-synctex=1".to_string(),
            "-interaction=nonstopmode".to_string(),
            "-file-line-error".to_string(),
            "main.tex".to_string(),
        ];
        assert_eq!(
            adatta_argomenti_interattivi(&args),
            vec![
                "-synctex=1",
                "-interaction=errorstopmode",
                "-file-line-error",
                "main.tex",
            ]
        );

        let batch = vec![
            "--interaction=batchmode".to_string(),
            "-interaction".to_string(),
            "nonstopmode".to_string(),
        ];
        assert_eq!(
            adatta_argomenti_interattivi(&batch),
            vec![
                "--interaction=errorstopmode",
                "-interaction",
                "errorstopmode",
            ]
        );
    }

    #[test]
    fn preserva_altri_argomenti_in_modalita_interattiva() {
        let args = vec!["-output-directory=build".to_string(), "main.tex".to_string()];
        assert_eq!(adatta_argomenti_interattivi(&args), args);
    }

    #[tokio::test]
    async fn nessun_evento_output_quando_streaming_disattivo() {
        let (mut writer, reader) = tokio::io::duplex(1024);
        let (evt_tx, mut evt_rx) = mpsc::unbounded_channel();
        let log_condiviso = Arc::new(Mutex::new(String::new()));
        let streaming_attivo = Arc::new(AtomicBool::new(false));

        let task = tokio::spawn(inoltra_output_build(
            reader,
            BuildId(1),
            evt_tx,
            Arc::clone(&log_condiviso),
            Arc::clone(&streaming_attivo),
        ));

        writer
            .write_all(b"Riga 1 compilazione\n")
            .await
            .unwrap();
        writer.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(80)).await;
        writer
            .write_all(b"Riga 2 compilazione\n")
            .await
            .unwrap();
        drop(writer);

        task.await.unwrap();

        assert!(
            evt_rx.try_recv().is_err(),
            "evt_rx non deve ricevere BuildEvent::Output con streaming_attivo == false"
        );
        let contenuto = log_condiviso.lock().unwrap().clone();
        assert_eq!(contenuto, "Riga 1 compilazione\nRiga 2 compilazione\n");
    }

    #[tokio::test]
    async fn attivazione_dinamica_streaming_a_meta_flusso() {
        let (mut writer, reader) = tokio::io::duplex(1024);
        let (evt_tx, mut evt_rx) = mpsc::unbounded_channel();
        let log_condiviso = Arc::new(Mutex::new(String::new()));
        let streaming_attivo = Arc::new(AtomicBool::new(false));

        let task = tokio::spawn(inoltra_output_build(
            reader,
            BuildId(1),
            evt_tx,
            Arc::clone(&log_condiviso),
            Arc::clone(&streaming_attivo),
        ));

        writer.write_all(b"Parte silenziosa\n").await.unwrap();
        writer.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(80)).await;

        assert!(evt_rx.try_recv().is_err());
        assert_eq!(*log_condiviso.lock().unwrap(), "Parte silenziosa\n");

        streaming_attivo.store(true, Ordering::Release);
        writer.write_all(b"Parte visibile 1\n").await.unwrap();
        writer.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(80)).await;
        writer.write_all(b"Parte visibile 2\n").await.unwrap();
        drop(writer);

        task.await.unwrap();

        let mut emesso = String::new();
        while let Ok(BuildEvent::Output { text, .. }) = evt_rx.try_recv() {
            emesso.push_str(&text);
        }

        assert_eq!(emesso, "Parte visibile 1\nParte visibile 2\n");
        let completo = log_condiviso.lock().unwrap().clone();
        assert_eq!(
            completo,
            "Parte silenziosa\nParte visibile 1\nParte visibile 2\n"
        );
    }

    #[test]
    fn accodamento_incrementale_content_coerente_con_with_text() {
        let mut content_incrementale: text_editor::Content<iced::Renderer> =
            text_editor::Content::new();
        let mut buffer_atteso = String::new();

        let frammenti = [
            "Riga iniziale\n",
            "This is pdfTeX, Version 3.141592653\n",
            "entering extended mode\n(./main.tex\n",
            "Caratteri accentati: àèìòù — sezione §1\n",
            "Output written on main.pdf (12 pages).\n",
        ];

        for frag in frammenti {
            buffer_atteso.push_str(frag);
            accoda_in_editor(&mut content_incrementale, &buffer_atteso, frag);
            assert_eq!(content_incrementale.text(), buffer_atteso);
        }

        let blocco_riempimento = "Riga di log LaTeX con contenuto ripetuto.\n".repeat(256);
        while buffer_atteso.len() + blocco_riempimento.len() <= MAX_CARATTERI_LOG_BUILD {
            buffer_atteso.push_str(&blocco_riempimento);
            accoda_in_editor(
                &mut content_incrementale,
                &buffer_atteso,
                &blocco_riempimento,
            );
        }
        assert_eq!(content_incrementale.text(), buffer_atteso);

        buffer_atteso.push_str(&blocco_riempimento);
        assert!(buffer_atteso.len() > MAX_CARATTERI_LOG_BUILD);
        tronca_log_se_necessario(&mut buffer_atteso);
        assert!(buffer_atteso.len() <= MAX_CARATTERI_LOG_BUILD);

        imposta_log_in_editor(&mut content_incrementale, &buffer_atteso);

        let coda_finale = "Transcript written on main.log.";
        buffer_atteso.push_str(coda_finale);
        accoda_in_editor(&mut content_incrementale, &buffer_atteso, coda_finale);

        let atteso_finale: text_editor::Content<iced::Renderer> =
            text_editor::Content::with_text(&buffer_atteso);
        assert_eq!(content_incrementale.text(), atteso_finale.text());
    }
}

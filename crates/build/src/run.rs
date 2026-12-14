use crate::bib::{
    bbl_valido, costruisci_impronta, deve_eseguire_bib, nomi_bib, rileva_post_step,
    AuxFingerprint, BibStamp,
};
use crate::log::{log_richiede_biber, needs_rerun, parse_diagnostics, tail};
use crate::plan::{comando_post, expected_artifacts, plan, CommandSpec};
use crate::process;
use std::future::pending;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::OnceLock;
use std::time::Duration;
use telchar_core::{BuildArtifacts, BuildProfile, Diagnostic, PostStep};
use tokio::sync::{mpsc, oneshot};

/// Tetto alle passate TeX di una build adattiva (prima passata inclusa).
pub const MAX_PASSATE_TEX: usize = 4;
const RIGHE_LOG_VISIBILI: usize = 300;
const CAPIENZA_EVENTI: usize = 64;

pub type EventReceiver = mpsc::Receiver<BuildEvent>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BuildId(pub u64);

#[derive(Debug, Clone)]
pub struct BuildRequest {
    pub id: BuildId,
    pub root: PathBuf,
    pub profile: BuildProfile,
    /// Impronta della build precedente della stessa radice (cache bibliografia).
    pub impronta_precedente: Option<AuxFingerprint>,
}

#[derive(Debug, Clone)]
pub struct CompileOutput {
    pub artifacts: BuildArtifacts,
    /// Ultime N righe del log (N = `RIGHE_LOG_VISIBILI`).
    pub log_output: String,
    pub diagnostics: Vec<Diagnostic>,
    /// Impronta bibliografica da riportare nella prossima `BuildRequest`.
    pub impronta: Option<AuxFingerprint>,
    /// Passate TeX eseguite.
    pub passate: usize,
}

#[derive(Debug, Clone)]
pub struct CompileError {
    pub exit_code: Option<i32>, // None = errore interno (processo non avviato, timeout)
    pub log_output: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl CompileError {
    fn interno(msg: impl Into<String>) -> Self {
        Self {
            exit_code: None,
            log_output: msg.into(),
            diagnostics: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum BuildEvent {
    /// `total` = 0: il numero di passi non e' noto a priori (build adattiva).
    StepStarted {
        id: BuildId,
        index: usize,
        total: usize,
        description: String,
    },
    Output {
        id: BuildId,
        text: String,
    },
    Finished {
        id: BuildId,
        result: Result<CompileOutput, CompileError>,
    },
    Cancelled {
        id: BuildId,
    },
}

#[derive(Debug)]
pub struct BuildCanceller(oneshot::Sender<()>);

impl BuildCanceller {
    /// Crea una coppia `(BuildCanceller, Receiver<()>)` per collegare la cancellazione
    /// anche a esecutori di build esterni o interattivi gestiti da `app`.
    pub fn nuova_coppia() -> (Self, oneshot::Receiver<()>) {
        let (tx, rx) = oneshot::channel();
        (Self(tx), rx)
    }

    /// Termina l'intero albero di processi; l'evento finale sara' `BuildEvent::Cancelled`.
    pub fn cancel(self) {
        let _ = self.0.send(());
    }
}

#[derive(Debug)]
pub struct BuildHandle {
    pub id: BuildId,
    pub events: EventReceiver,
    pub canceller: BuildCanceller,
}

/// Runtime dedicato alle build: `start` si puo' chiamare da qualsiasi thread.
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("telchar-build")
            .enable_all()
            .build()
            .expect("impossibile creare il runtime di build")
    })
}

/// Avvia la build. Esattamente uno tra `Finished` e `Cancelled` chiude il flusso di eventi.
pub fn start(req: BuildRequest) -> BuildHandle {
    let id = req.id;
    let (tx, events) = mpsc::channel(CAPIENZA_EVENTI);
    let (canceller, cancel_rx) = BuildCanceller::nuova_coppia();
    runtime().spawn(esegui(req, tx, Annulla(cancel_rx)));
    BuildHandle {
        id,
        events,
        canceller,
    }
}

struct Annulla(oneshot::Receiver<()>);

impl Annulla {
    fn annullato(&mut self) -> bool {
        matches!(self.0.try_recv(), Ok(()))
    }

    /// Completa alla richiesta di cancellazione; se il canceller viene rilasciato non scatta mai.
    async fn richiesta(&mut self) {
        match (&mut self.0).await {
            Ok(()) => {}
            Err(_) => pending::<()>().await,
        }
    }
}

enum Stop {
    Annullato,
    Errore(CompileError),
}

enum Fine {
    Output(Output),
    Annullato,
    Timeout,
    Avvio(std::io::Error),
}

async fn termina(pid: Option<u32>) {
    if let Some(pid) = pid {
        process::termina_albero(pid).await;
    }
}

async fn esegui_comando(spec: &CommandSpec, timeout: Duration, annulla: &mut Annulla) -> Fine {
    let mut cmd = process::comando(&spec.program);
    cmd.args(&spec.args).current_dir(&spec.cwd);
    for (chiave, valore) in &spec.env {
        cmd.env(chiave, valore);
    }

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Fine::Avvio(e),
    };
    let pid = child.id();
    let attesa = child.wait_with_output();
    tokio::pin!(attesa);

    tokio::select! {
        risultato = &mut attesa => match risultato {
            Ok(o) => Fine::Output(o),
            Err(e) => Fine::Avvio(e),
        },
        _ = tokio::time::sleep(timeout) => {
            termina(pid).await;
            Fine::Timeout
        }
        _ = annulla.richiesta() => {
            termina(pid).await;
            Fine::Annullato
        }
    }
}

struct Corsa<'a> {
    id: BuildId,
    tx: &'a mpsc::Sender<BuildEvent>,
    annulla: &'a mut Annulla,
    timeout: Duration,
    indice: usize,
}

impl Corsa<'_> {
    async fn esegui(&mut self, spec: &CommandSpec, descrizione: String) -> Result<Output, Stop> {
        if self.annulla.annullato() {
            return Err(Stop::Annullato);
        }
        self.indice += 1;
        let _ = self
            .tx
            .send(BuildEvent::StepStarted {
                id: self.id,
                index: self.indice,
                total: 0,
                description: descrizione,
            })
            .await;

        match esegui_comando(spec, self.timeout, self.annulla).await {
            Fine::Output(o) => Ok(o),
            Fine::Annullato => Err(Stop::Annullato),
            Fine::Timeout => Err(Stop::Errore(CompileError::interno(format!(
                "Timeout: {} ha superato {} secondi",
                spec.program,
                self.timeout.as_secs()
            )))),
            Fine::Avvio(e) => Err(Stop::Errore(CompileError::interno(format!(
                "Impossibile avviare {}: {e}\nVerifica che TeX Live / MiKTeX sia installato e nel PATH.",
                spec.program
            )))),
        }
    }
}

async fn esegui(req: BuildRequest, tx: mpsc::Sender<BuildEvent>, mut annulla: Annulla) {
    let id = req.id;
    let esito = {
        let mut corsa = Corsa {
            id,
            tx: &tx,
            annulla: &mut annulla,
            timeout: Duration::from_secs(req.profile.timeout_secs),
            indice: 0,
        };
        pipeline(&req, &mut corsa).await
    };
    let evento = match esito {
        Ok(out) => BuildEvent::Finished {
            id,
            result: Ok(out),
        },
        Err(Stop::Errore(e)) => BuildEvent::Finished {
            id,
            result: Err(e),
        },
        Err(Stop::Annullato) => BuildEvent::Cancelled { id },
    };
    let _ = tx.send(evento).await;
}

async fn leggi_opzionale(path: &Path) -> Option<String> {
    tokio::fs::read(path)
        .await
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Il file .log e' completo; lo stdout e' solo un ripiego.
async fn leggi_log(path: &Path, stdout: &[u8]) -> String {
    match leggi_opzionale(path).await {
        Some(log) => log,
        None => String::from_utf8_lossy(stdout).into_owned(),
    }
}

fn errore_da_log(exit_code: Option<i32>, log: &str) -> CompileError {
    CompileError {
        exit_code,
        log_output: tail(log, RIGHE_LOG_VISIBILI),
        diagnostics: parse_diagnostics(log),
    }
}

fn errore_post(programma: &str, uscita: &Output, log: &str) -> CompileError {
    let stdout = String::from_utf8_lossy(&uscita.stdout);
    CompileError {
        exit_code: uscita.status.code(),
        log_output: format!(
            "{}\n\n--- {programma} ---\n{}",
            tail(log, RIGHE_LOG_VISIBILI / 2),
            tail(&stdout, RIGHE_LOG_VISIBILI / 2)
        ),
        diagnostics: parse_diagnostics(log),
    }
}

fn descrizione_passata(motore: &str, n: usize) -> String {
    format!("Passata {n}: {motore}")
}

fn descrizione_post(post: &PostStep) -> String {
    match post {
        PostStep::Bibtex => "bibtex".to_string(),
        PostStep::Biber => "biber".to_string(),
        PostStep::Makeindex => "makeindex".to_string(),
        PostStep::Custom { program, .. } => program.clone(),
    }
}

async fn impronta_corrente(aux: Option<&str>, bcf: Option<&str>, cartella: &Path) -> AuxFingerprint {
    let mut bib = Vec::new();
    for nome in nomi_bib(aux, bcf) {
        let path = cartella.join(&nome);
        let meta = tokio::fs::metadata(&path).await.ok();
        bib.push(BibStamp {
            modificato: meta.as_ref().and_then(|m| m.modified().ok()),
            dimensione: meta.as_ref().map(|m| m.len()),
            path,
        });
    }
    costruisci_impronta(aux, bcf, bib)
}

/// Pipeline adattiva:
/// 1. passata singola per profili `Fast`/`Draft` e motori atomici (`Tectonic`, `Latexmk`);
/// 2. per `Final`: dopo la prima passata si rileva biber/bibtex da `.bcf`/`.aux`/log e lo si
///    esegue se manca un `.bbl` valido (`\entry`/`\bibitem`), se l'impronta delle citazioni
///    e' cambiata o se il log chiede `Please (re)run Biber`;
/// 3. dopo biber/bibtex la passata successiva e' sempre eseguita; poi si continua finche'
///    `needs_rerun` e' vero, fino a `MAX_PASSATE_TEX` passate in totale.
async fn pipeline(req: &BuildRequest, corsa: &mut Corsa<'_>) -> Result<CompileOutput, Stop> {
    let profile = &req.profile;
    let artifacts = expected_artifacts(&req.root, profile);
    let specs = plan(&req.root, profile);
    let Some(passata) = specs.first() else {
        return Err(Stop::Errore(CompileError::interno("Nome file mancante")));
    };
    let motore = profile.engine.program();

    let mut passate = 1;
    let uscita = corsa
        .esegui(passata, descrizione_passata(motore, passate))
        .await?;
    let mut log = leggi_log(&artifacts.log, &uscita.stdout).await;
    if !uscita.status.success() {
        return Err(Stop::Errore(errore_da_log(uscita.status.code(), &log)));
    }

    let mut impronta = None;
    if profile.is_adaptive() {
        let mut bib_eseguito = false;
        let aux = leggi_opzionale(&artifacts.aux).await;
        let bcf = leggi_opzionale(&artifacts.bcf).await;

        if let Some(post) = rileva_post_step(aux.as_deref(), bcf.as_deref(), &log) {
            let nuova = impronta_corrente(aux.as_deref(), bcf.as_deref(), &passata.cwd).await;
            let bbl = leggi_opzionale(&artifacts.bbl).await;
            let valido = bbl_valido(&post, bbl.as_deref());
            let forzato = matches!(post, PostStep::Biber) && log_richiede_biber(&log);

            if deve_eseguire_bib(forzato, valido, &nuova, req.impronta_precedente.as_ref()) {
                if let Some(cmd) = comando_post(&req.root, profile, &post) {
                    let o = corsa.esegui(&cmd, descrizione_post(&post)).await?;
                    if !o.status.success() {
                        return Err(Stop::Errore(errore_post(&cmd.program, &o, &log)));
                    }
                    bib_eseguito = true;
                }
            }
            impronta = Some(nuova);
        }

        // Dopo bibtex/biber serve almeno una nuova passata per includere il `.bbl`.
        let mut rerun = bib_eseguito || needs_rerun(&log);
        while rerun && passate < MAX_PASSATE_TEX {
            passate += 1;
            let o = corsa
                .esegui(passata, descrizione_passata(motore, passate))
                .await?;
            log = leggi_log(&artifacts.log, &o.stdout).await;
            if !o.status.success() {
                return Err(Stop::Errore(errore_da_log(o.status.code(), &log)));
            }
            rerun = needs_rerun(&log);
        }
    }

    Ok(CompileOutput {
        artifacts,
        log_output: tail(&log, RIGHE_LOG_VISIBILI),
        diagnostics: parse_diagnostics(&log),
        impronta,
        passate,
    })
}

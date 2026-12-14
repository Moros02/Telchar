La cartella `crates/build` incapsula l'intera orchestrazione della compilazione LaTeX senza alcuna dipendenza dalla GUI (`iced`). Il flusso parte da `run::start`, che avvia su un runtime Tokio dedicato una pipeline asincrona basata sulle specifiche di comando generate da `plan` e sui processi isolati creati da `process`; al termine della prima passata, `bib` ispeziona `.aux`/`.bcf` per decidere l'esecuzione di `bibtex`/`biber` con cache d'impronta, mentre `log` estrae le diagnostiche strutturate e determina eventuali passate TeX successive fino alla convergenza.

*(Nota strutturale: `Cargo.toml` risiede nella root `crates/build/`, mentre tutti i moduli sorgente `.rs` documentati di seguito risiedono nella sottocartella `crates/build/src/`.)*

## `Cargo.toml`
- **Contenuto e dati:**
  - `[package]`: `name = "telchar-build"`, `version.workspace = true`, `edition.workspace = true`.
  - `[dependencies]`: `telchar-core = { path = "../core" }`, `tokio = { workspace = true, features = ["process", "io-util", "time", "sync", "fs", "rt-multi-thread"] }`.
  - `[target.'cfg(unix)'.dependencies]`: `libc = "0.2"`.
- **Responsabilità e invarianti:** definisce il crate di dominio `telchar-build` isolandolo completamente dai crate di interfaccia (`iced`, `rfd`). Invariante: su sistemi Unix importa `libc` per la terminazione via `kill` dei gruppi di processi figli.
- **Funzioni chiave:** manifesto dichiarativo Cargo (nessuna funzione Rust).
- **Input / Output e impatto:** espone `telchar-build` a `crates/app`; eventuali nuove dipendenze di sistema o feature asincrone vanno aggiunte qui.

## `lib.rs`
- **Contenuto e dati:**
  - Moduli pubblici: `pub mod bib`, `pub mod log`, `pub mod plan`, `pub mod process`, `pub mod run`.
  - Re-export pubblici: `AuxFingerprint`, `BibStamp`, `comando_post`, `expected_artifacts`, `plan`, `CommandSpec`, `start`, `BuildCanceller`, `BuildEvent`, `BuildHandle`, `BuildId`, `BuildRequest`, `CompileError`, `CompileOutput`, `EventReceiver`, `MAX_PASSATE_TEX`, `BuildArtifacts`.
- **Responsabilità e invarianti:** punto di ingresso pubblico della libreria `telchar-build`; aggrega e riesporta i tipi di contratto verso `crates/app` senza esporre dettagli interni di esecuzione.
- **Funzioni chiave:** solo dichiarazioni `pub mod` e `pub use`.
- **Input / Output e impatto:** interfaccia pubblica consumata da `crates/app`; modifiche alle firme dei tipi riesportati impattano direttamente il loop eventi di `crates/app/src/app`.

## `plan.rs`
- **Contenuto e dati:**
  - `pub struct CommandSpec`: `pub program: String`, `pub args: Vec<String>`, `pub env: Vec<(String, String)>`, `pub cwd: PathBuf`.
- **Responsabilità e invarianti:** traduce un file sorgente `root` e un `BuildProfile` in comandi eseguibili deterministi e calcola i percorsi degli artefatti attesi. Invarianti:
  - imposta sempre `max_print_line=1000` nell'ambiente per impedire il wrapping a 79 colonne nei log TeX (invariante I3);
  - passa `-interaction=nonstopmode` e `-file-line-error` ai motori TeX e `latexmk`;
  - per `Engine::Tectonic` ignora `profile.jobname` (non supportato) e non applica `inject_before_input` ai motori atomici (`Latexmk`, `Tectonic`).
- **Funzioni chiave:**
  - `pub fn plan(root: &Path, profile: &BuildProfile) -> Vec<CommandSpec>`: costruisce il comando della passata primaria (o unica per profili non adattivi / motori atomici).
  - `pub fn comando_post(root: &Path, profile: &BuildProfile, post: &PostStep) -> Option<CommandSpec>`: genera la specifica per `bibtex`, `biber` (propagando `--input-directory` e `--output-directory`), `makeindex` o `PostStep::Custom`.
  - `pub fn expected_artifacts(root: &Path, profile: &BuildProfile) -> BuildArtifacts`: risolve i percorsi assoluti/relativi di `.pdf`, `.log`, `.synctex.gz`, `.aux`, `.bcf`, `.bbl` tenendo conto di `output_dir` e `jobname`.
- **Input / Output e impatto:** riceve `&Path` e `&BuildProfile` da `run.rs` (e da `crates/app` per la risoluzione artefatti); produce `CommandSpec` e `BuildArtifacts`.

## `process.rs`
- **Contenuto e dati:**
  - Costante Windows: `0x0800_0000` (`CREATE_NO_WINDOW`).
- **Responsabilità e invarianti:** unico punto di creazione e terminazione dei sottoprocessi (`pdflatex`, `biber`, `bibtex`, `latexmk`, `taskkill`). Invarianti:
  - chiude `stdin` (`Stdio::null()`), cattura `stdout`/`stderr` in pipe e imposta `kill_on_drop(true)`;
  - su Windows sopprime la finestra console (`CREATE_NO_WINDOW`) e uccide l'intero albero tramite `taskkill /PID <pid> /T /F`;
  - su Unix isola il figlio in un nuovo process group (`process_group(0)`) e termina l'intero gruppo con `libc::kill(-(pid as i32), libc::SIGKILL)`.
- **Funzioni chiave:**
  - `pub fn comando(programma: &str) -> tokio::process::Command`: istanzia un comando configurato con isolamento cross-platform.
  - `pub async fn termina_albero(pid: u32)`: uccide forzatamente il processo e tutti i suoi figli su timeout o cancellazione utente.
- **Input / Output e impatto:** invocato esclusivamente da `run.rs`; garantisce assenza di processi orfani e flash di console in ambiente desktop.

## `bib.rs`
- **Contenuto e dati:**
  - `pub struct BibStamp`: `pub path: PathBuf`, `pub modificato: Option<SystemTime>`, `pub dimensione: Option<u64>`.
  - `pub struct AuxFingerprint`: `pub citazioni: u64`, `pub bib: Vec<BibStamp>`.
- **Responsabilità e invarianti:** logica pura di rilevamento del tool bibliografico e caching incrementale basata sull'impronta delle citazioni e dei metadati dei file `.bib`. Invarianti:
  - `Biber` ha precedenza su `Bibtex` se `.bcf` contiene `<bcf:citekey` o se il log richiede esplicitamente `Please (re)run Biber`;
  - `Bibtex` viene scelto solo se `.aux` contiene sia `\bibdata{` sia `\bibstyle{`;
  - un `.bbl` è valido solo se contiene `\entry` (per `Biber`) o `\bibitem` (per `Bibtex`).
- **Funzioni chiave:**
  - `pub fn bcf_usa_biber(bcf: &str) -> bool` e `pub fn aux_usa_bibtex(aux: &str) -> bool`: verificano i marcatori nei file ausiliari.
  - `pub fn rileva_post_step(aux: Option<&str>, bcf: Option<&str>, log: &str) -> Option<PostStep>`: determina l'eventuale tool bibliografico richiesto.
  - `pub fn bbl_valido(post: &PostStep, bbl: Option<&str>) -> bool`: verifica che il `.bbl` esistente sia non vuoto e coerente con il backend.
  - `pub fn nomi_bib(aux: Option<&str>, bcf: Option<&str>) -> Vec<String>`: estrae senza duplicati i nomi dei file `.bib` referenziati.
  - `pub fn hash_citazioni(aux: Option<&str>, bcf: Option<&str>) -> u64`: calcola l'hash deterministico delle sole righe rilevanti (`<bcf:citekey`, `\citation{`, `\bibdata{`, `\bibstyle{`).
  - `pub fn costruisci_impronta(aux: Option<&str>, bcf: Option<&str>, bib: Vec<BibStamp>) -> AuxFingerprint`: assembla l'impronta completa.
  - `pub fn deve_eseguire_bib(forzato: bool, bbl_valido: bool, nuova: &AuxFingerprint, precedente: Option<&AuxFingerprint>) -> bool`: decide se eseguire o saltare `bibtex`/`biber`.
- **Input / Output e impatto:** funzioni pure senza I/O chiamate da `run.rs`; `AuxFingerprint` viene conservato in `crates/app` tra build successive della stessa radice per evitare riesecuzioni inutili di `biber`/`bibtex`.

## `log.rs`
- **Contenuto e dati:**
  - Costanti: `pub const RICHIEDE_BIBER: &str = "Please (re)run Biber"`, `RIGHE_ATTESA: usize = 12` (finestra di ricerca per `l.N`), `RIGHE_BOX: usize = 4` (righe di contesto saltate dopo `Overfull/Underfull \hbox`).
- **Responsabilità e invarianti:** parser puro e stateful dei file `.log` TeX. Traccia lo stack delle parentesi `(file ...)` per attribuire gli avvisi multi-riga e i warning di box al file sorgente attivo, ignorando righe di sistema (`Package`, `Class`, `LaTeX Info`, ecc.) e parentesi nel contesto di errore.
- **Funzioni chiave:**
  - `pub fn tail(log: &str, n: usize) -> String`: estrae le ultime `n` righe del log.
  - `pub fn log_richiede_biber(log: &str) -> bool`: rileva la richiesta esplicita di `biblatex` di rilanciare Biber.
  - `pub fn needs_rerun(log: &str) -> bool`: verifica se servono ulteriori passate TeX (riferimenti incrociati, citazioni, `Please rerun LaTeX`, `Please (re)run Biber`).
  - `pub fn parse_diagnostics(log: &str) -> Vec<Diagnostic>`: estrae errori in formato `-file-line-error` (`file:riga: msg`) e classico (`! msg` + `l.riga`), warning multi-riga (`on input line N`) e `Overfull/Underfull \hbox` con percorsi relativi normalizzati.
  - `pub fn parse_diagnostics_in(log: &str, base: &Path) -> Vec<Diagnostic>`: esegue `parse_diagnostics` e risolve i percorsi rispetto a `base` tramite `telchar_core::resolve_files`.
- **Input / Output e impatto:** usato da `run.rs` (e potenzialmente da `crates/app` per parsing log esterni); produce `Vec<Diagnostic>` e segnali booleani per la pipeline adattiva.

## `run.rs`
- **Contenuto e dati:**
  - Costanti: `pub const MAX_PASSATE_TEX: usize = 4`, `RIGHE_LOG_VISIBILI: usize = 300`, `CAPIENZA_EVENTI: usize = 64`.
  - Tipi principali:
    - `pub type EventReceiver = mpsc::Receiver<BuildEvent>`
    - `pub struct BuildId(pub u64)`
    - `pub struct BuildRequest`: `pub id: BuildId`, `pub root: PathBuf`, `pub profile: BuildProfile`, `pub impronta_precedente: Option<AuxFingerprint>`
    - `pub struct CompileOutput`: `pub artifacts: BuildArtifacts`, `pub log_output: String`, `pub diagnostics: Vec<Diagnostic>`, `pub impronta: Option<AuxFingerprint>`, `pub passate: usize`
    - `pub struct CompileError`: `pub exit_code: Option<i32>`, `pub log_output: String`, `pub diagnostics: Vec<Diagnostic>`
    - `pub enum BuildEvent` (`#[non_exhaustive]`): `StepStarted { id, index, total, description }`, `Output { id, text }`, `Finished { id, result: Result<CompileOutput, CompileError> }`, `Cancelled { id }`
    - `pub struct BuildCanceller(oneshot::Sender<()>)`
    - `pub struct BuildHandle`: `pub id: BuildId`, `pub events: EventReceiver`, `pub canceller: BuildCanceller`
- **Responsabilità e invarianti:** gestisce il ciclo di vita asincrono della build su un runtime Tokio dedicato (`OnceLock`, 2 worker thread `"telchar-build"`). Invarianti:
  - ogni build avviata con `start` emette zero o più `StepStarted`/`Output` e si chiude con **esattamente uno** tra `BuildEvent::Finished` e `BuildEvent::Cancelled`;
  - in modalità adattiva (`profile.is_adaptive()`), esegue la prima passata TeX, valuta ed eventualmente lancia `biber`/`bibtex` (forzando una passata TeX successiva se eseguito), e ripete le passate TeX finché `needs_rerun` è vero fino al tetto `MAX_PASSATE_TEX`;
  - timeout di profilo o invocazione di `BuildCanceller::cancel` invocano `process::termina_albero(pid)` interrompendo immediatamente la pipeline.
- **Funzioni chiave:**
  - `pub fn start(req: BuildRequest) -> BuildHandle`: avvia in background la pipeline di compilazione e restituisce il canale eventi e il canceller.
  - `impl BuildCanceller { pub fn nuova_coppia() -> (Self, oneshot::Receiver<()>); pub fn cancel(self); }`: gestisce la cancellazione cooperativo-forzata anche per runner esterni.
- **Input / Output e impatto:** riceve `BuildRequest` da `crates/app`, coordina `plan`, `process`, `bib` e `log`, e trasmette `BuildEvent` al loop Elm tramite `EventReceiver`.
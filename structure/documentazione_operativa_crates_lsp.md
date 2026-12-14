La cartella `crates/lsp` implementa il client Language Server Protocol generico (utilizzato per `texlab` e `ltex-ls`) isolato dalla GUI e basato esclusivamente su `telchar-core`, `tokio` e `serde_json`. Il file `Cargo.toml` risiede nella radice `crates/lsp`, mentre tutti i sorgenti Rust si trovano nella sottocartella `crates/lsp/src/`. Il flusso interno parte dall'API pubblica in `lib.rs` (che istanzia un runtime Tokio dedicato e restituisce canali `LspRequest`/`LspEvent`), passa per `session.rs` che orchestra il ciclo di vita del processo (`process.rs`) e la sincronizzazione dei documenti tramite `uri.rs` ed `encoding.rs`, fino al trasporto JSON-RPC su stdio gestito da `client.rs` e `transport.rs`, con conversione delle risposte in tipi di dominio tramite `parse.rs`.

## `Cargo.toml`
*(posizionato nella radice `crates/lsp/Cargo.toml`; tutti i file successivi risiedono in `crates/lsp/src/`)*
- **Contenuto e dati:**
  - `[package]`: `name = "telchar-lsp"`, `version.workspace = true`, `edition.workspace = true`.
  - `[dependencies]`: `telchar-core = { path = "../core" }`, `tokio = { workspace = true, features = ["process", "io-util", "sync", "time", "rt", "rt-multi-thread", "macros"] }`, `serde_json = { workspace = true }`.
- **Responsabilità e invarianti:** definisce il manifesto del crate `telchar-lsp` imponendo l'isolamento dalla GUI (`iced`) e dagli altri backend (`telchar-build`, `telchar-syntax`); può dipendere solo da `telchar-core`, `tokio` e `serde_json`.
- **Funzioni chiave:** manifesto dichiarativo Cargo (nessuna funzione Rust).
- **Input / Output e impatto:** governa la compilazione della libreria `telchar-lsp` consumata dal crate principale `telchar`; ogni modifica alle feature di `tokio` impatta direttamente i moduli asincroni `client.rs`, `process.rs` e `session.rs`.

## `lib.rs`
*(allegato come `lib_3.rs`)*
- **Contenuto e dati:**
  - `const CAPIENZA_EVENTI: usize = 64;`, `pub const LTEX_LINGUA_PREDEFINITA: &str = "auto";`, `pub type EventReceiver = mpsc::Receiver<LspEvent>;`.
  - `pub struct LspServerSpec { pub name: String, pub program: String, pub args: Vec<String>, pub config: Value }`.
  - `pub struct Position { pub line: usize, pub column: usize }` (righe 0-based, colonne in byte UTF-8).
  - `pub struct Range { pub start: Position, pub end: Position }`.
  - `pub struct TextChange { pub range: Option<Range>, pub text: String }`.
  - `#[non_exhaustive] pub enum LspRequest`: `DidOpen { path: PathBuf, text: String, version: i32 }`, `DidChange { path: PathBuf, version: i32, changes: Vec<TextChange> }`, `DidSave { path: PathBuf }`, `DidClose { path: PathBuf }`, `Completion { req_id: u64, path: PathBuf, at: Position, trigger_char: Option<char> }`, `Definition { req_id: u64, path: PathBuf, at: Position }`, `DocumentSymbols { req_id: u64, path: PathBuf }`, `Shutdown`.
  - `#[non_exhaustive] pub enum LspEvent`: `Ready { server: String }`, `Unavailable { reason: String }`, `Diagnostics { path: PathBuf, diagnostics: Vec<Diagnostic> }`, `Symbols { req_id: u64, items: Vec<OutlineSymbol> }`, `Completion { req_id: u64, items: Vec<CompletionCandidate> }`, `Definition { req_id: u64, targets: Vec<SourceLocation> }`, `ServerExited { server: String, restart: bool }`.
  - `pub struct LspClient { tx: mpsc::UnboundedSender<LspRequest> }`.
- **Responsabilità e invarianti:** espone l'API pubblica sincrono/non-bloccante verso l'applicazione e mantiene un runtime Tokio multi-thread dedicato (`OnceLock<tokio::runtime::Runtime>` con 2 worker thread `"telchar-lsp"`), consentendo `LspClient::spawn` da qualsiasi thread prima dell'avvio della GUI. Invariante: le posizioni in ingresso usano righe 0-based e colonne in byte, mentre gli eventi in uscita producono tipi `telchar-core` con righe 1-based; il drop di `LspClient` chiude il canale `tx` terminando la sessione.
- **Funzioni chiave:**
  - `pub fn texlab_spec(percorso: Option<&Path>) -> LspServerSpec` e `pub fn ltex_spec(percorso: Option<&Path>, lingua: &str) -> LspServerSpec`: costruiscono le specifiche dei server con le configurazioni JSON iniziali.
  - `impl LspClient { pub fn spawn(spec: LspServerSpec, workspace: Option<PathBuf>) -> (LspClient, EventReceiver); pub fn send(&self, req: LspRequest); }`: avvia `session::run` sul runtime dedicato e inoltra richieste in modo non bloccante.
- **Input / Output e impatto:** riceve `LspRequest` dall'app (`crates/app`) ed emette `LspEvent` su `EventReceiver`; avvia `session.rs`. Modifiche ai contratti `LspRequest`/`LspEvent` richiedono aggiornamenti in `session.rs` e nei gestori eventi della GUI.

## `session.rs`
- **Contenuto e dati:**
  - Costanti timeout: `TIMEOUT_INIT` (30s), `TIMEOUT_RICHIESTA` (10s), `TIMEOUT_SPEGNIMENTO` (3s).
  - `struct Doc { path: PathBuf, text: Arc<String> }`.
  - `struct Session { client: RpcClient, server: String, workspace: Option<PathBuf>, config: Value, inizializzata: bool, docs: HashMap<String, Doc>, ev_tx: mpsc::Sender<LspEvent> }`.
  - `enum Esito { ClienteRilasciato, Spento, Caduto, Fatale(String) }`.
- **Responsabilità e invarianti:** gestisce l'intero ciclo di vita del server LSP e possiede esclusivamente lo stato dei documenti aperti (`docs`, indicizzati per `path_key(&path)`). Esegue l'handshake `initialize` + `initialized` + `workspace/didChangeConfiguration` in modo lazy al primo `DidOpen`. Le richieste che attendono risposta (`documentSymbol`, `completion`, `definition`) vengono eseguite in task Tokio separati (`tokio::spawn`) clonando `Arc<String>` per non bloccare il ciclo `tokio::select!` tra richieste in arrivo e notifiche `publishDiagnostics`.
- **Funzioni chiave:**
  - `pub fn risolvi_programma(programma: &str, exe_dir: Option<&Path>, path_var: Option<&OsStr>) -> Option<PathBuf>`: usa direttamente percorsi assoluti esistenti oppure delega a `process::find_program` (invariante I10).
  - `pub fn language_id(path: &Path) -> &'static str`: mappa `.bib` in `"bibtex"` e tutto il resto in `"latex"`.
  - `pub fn initialize_params(root: Option<&Path>, pid: u32) -> Value`: costruisce il payload `initialize` dichiarando encoding `"utf-16"`, simboli gerarchici e `snippetSupport: false`.
  - `pub fn completion_context_json(trigger_char: Option<char>) -> Value`: genera `CompletionContext` (`triggerKind` 2 per carattere trigger, 1 altrimenti).
  - `pub(crate) async fn run(spec: LspServerSpec, workspace: Option<PathBuf>, mut req_rx: mpsc::UnboundedReceiver<LspRequest>, ev_tx: mpsc::Sender<LspEvent>)`: task principale che avvia il processo, crea `RpcClient` e guida `ciclo` fino all'emissione di `ServerExited` o `Unavailable`.
- **Input / Output e impatto:** legge da `req_rx` (`LspRequest`) e `notif_rx` (`ServerNotification`), muta lo specchio locale del testo su `DidChange`, invia `LspEvent` su `ev_tx`. Chiama `process.rs`, `client.rs`, `uri.rs`, `encoding.rs` e `parse.rs`.

## `client.rs`
- **Contenuto e dati:**
  - `pub const CODICE_CHIUSO: i64 = -1;`, `pub const CODICE_TIMEOUT: i64 = -2;`.
  - `pub struct RpcError { pub code: i64, pub message: String }`.
  - `pub struct ServerNotification { pub method: String, pub params: Value }`.
  - `pub enum Incoming`: `Response { id: i64, result: Result<Value, RpcError> }`, `Request { id: Value, method: String, params: Value }`, `Notification { method: String, params: Value }`.
  - `type Pending = Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value, RpcError>>>>>;`.
  - `pub struct RpcClient { writer: mpsc::UnboundedSender<Vec<u8>>, next_id: Arc<AtomicI64>, pending: Pending, chiuso: Arc<AtomicBool> }`.
- **Responsabilità e invarianti:** implementa il livello JSON-RPC 2.0 bidirezionale su stream asincroni. Correlazione richieste/risposte tramite mappa `Pending` protetta da `Mutex` e canali `oneshot`; un task dedicato scrive su `stdin` e uno legge da `stdout`. Invarianti: le richieste iniziate dal server (`Incoming::Request`, es. `workspace/configuration` o `client/registerCapability`) ricevono sempre risposta immediata per evitare deadlock del server; alla chiusura di `stdout`, `chiuso` diventa `true` e tutte le richieste pendenti vengono drenate e fallite con `CODICE_CHIUSO`.
- **Funzioni chiave:**
  - `pub fn classify(msg: Value) -> Option<Incoming>`, `pub fn build_request(...) -> Value`, `pub fn build_notification(...) -> Value`, `pub fn build_response(...) -> Value`, `pub fn respond_to_server_request(method: &str, params: &Value) -> Value`: funzioni pure di classificazione e costruzione messaggi JSON-RPC.
  - `pub fn spawn_io<W, R>(stdin: W, stdout: R, notifiche: mpsc::UnboundedSender<ServerNotification>) -> RpcClient`: avvia i due task I/O su Tokio e restituisce `RpcClient` clonabile.
  - `impl RpcClient { pub async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, RpcError>; pub fn notify(&self, method: &str, params: Value) -> bool; }`: invia richieste con timeout o notifiche fire-and-forget.
- **Input / Output e impatto:** riceve `Value` JSON da `session.rs`, codifica frame tramite `transport::encode_message`, decodifica lo stream tramite `transport::FrameDecoder` e inoltra `ServerNotification` a `session.rs`.

## `transport.rs`
- **Contenuto e dati:**
  - `pub const MAX_FRAME: usize = 64 * 1024 * 1024;`.
  - `pub enum TransportError { MissingContentLength, InvalidHeader(String), TooLarge(usize), InvalidJson(String) }`.
  - `pub struct FrameDecoder { buf: Vec<u8> }`.
- **Responsabilità e invarianti:** gestisce il framing LSP su byte stream (`Content-Length: <N>\r\n\r\n` + payload JSON UTF-8). Invariante: `Content-Length` misura sempre la lunghezza in byte (non in caratteri Unicode); in caso di header malformato, frame oltre `MAX_FRAME` o JSON invalido, `FrameDecoder` consuma/svuota sempre il frame difettoso per consentire la ripresa sui messaggi successivi.
- **Funzioni chiave:**
  - `pub fn encode_message(value: &Value) -> Vec<u8>`: serializza `Value` preceduto dall'header `Content-Length`.
  - `impl FrameDecoder { pub fn new() -> Self; pub fn push(&mut self, bytes: &[u8]); pub fn buffered(&self) -> usize; pub fn next_message(&mut self) -> Result<Option<Value>, TransportError>; }`: accumula chunk arbitrari ed estrae messaggi JSON completi.
- **Input / Output e impatto:** modulo puro chiamato esclusivamente da `client.rs` per serializzare in uscita e decodificare in ingresso i frame JSON-RPC.

## `process.rs`
*(allegato come `process_2.rs`)*
- **Contenuto e dati:**
  - `#[cfg(windows)] const CREATE_NO_WINDOW: u32 = 0x0800_0000;`.
- **Responsabilità e invarianti:** incapsula la risoluzione dell'eseguibile e lo spawn del processo figlio del language server. Rispetta l'invariante I10 (cerca prima nella directory dell'eseguibile Telchar, poi nel `PATH`) e l'invariante I2 (nessuna finestra console su Windows tramite `CREATE_NO_WINDOW`, terminazione garantita alla distruzione con `kill_on_drop(true)`, `stderr` rediretto a `Stdio::null()` per evitare deadlock da buffer pieno).
- **Funzioni chiave:**
  - `pub fn executable_name(base: &str) -> String`: aggiunge `.exe` su Windows se assente.
  - `pub fn find_program(base: &str, exe_dir: Option<&Path>, path_var: Option<&OsStr>) -> Option<PathBuf>`: risolve il percorso del binario secondo la gerarchia di priorità.
  - `pub fn spawn(program: &Path, args: &[String]) -> std::io::Result<Child>`: avvia il `tokio::process::Command` con `stdin`/`stdout` in pipe.
- **Input / Output e impatto:** invocato da `session.rs` all'avvio del task `run`; restituisce `tokio::process::Child` i cui handle `stdin`/`stdout` vengono trasferiti a `client::spawn_io`.

## `parse.rs`
- **Contenuto e dati:** funzioni pure prive di stato persistente; utilizza i tipi di dominio `telchar_core::{CompletionCandidate, CompletionCategory, Diagnostic, DiagnosticSource, OutlineSymbol, Severity, SourceLocation, SymbolKind}` e `telchar_core::nest_by_level`.
- **Responsabilità e invarianti:** traduce i payload JSON grezzi delle risposte e notifiche LSP nei modelli tipizzati di `telchar-core`. Invarianti: converte tutte le righe da 0-based (LSP) a 1-based (`telchar-core`); converte le colonne UTF-16 in offset in byte UTF-8 quando il testo del documento è disponibile; scarta le diagnostiche con `severity > 3` (hint); classifica i simboli dell'outline ispezionando direttamente la riga LaTeX sorgente (`\section`, `\label`, `\begin`, ecc.) con fallback sul `SymbolKind` numerico LSP.
- **Funzioni chiave:**
  - `pub fn classify_line(line: &str) -> Option<SymbolKind>` e `pub fn classify_symbol(line: &str, name: &str) -> Option<SymbolKind>`: deducono il tipo di simbolo LaTeX dal sorgente.
  - `pub fn parse_document_symbols(value: &Value, text: &str) -> Vec<OutlineSymbol>`: gestisce sia `DocumentSymbol[]` gerarchico sia `SymbolInformation[]` piatto (annidandolo con `nest_by_level`).
  - `pub fn parse_diagnostics(params: &Value, text: Option<&str>) -> Vec<Diagnostic>`: estrae errori/warning da `publishDiagnostics` con `source = DiagnosticSource::Lsp` e `file = None`.
  - `pub fn strip_snippet(s: &str) -> String`: rimuove i segnaposto snippet (`$1`, `${1:testo}`, `$0`) conservando i valori di default ed escape.
  - `pub fn parse_completion(value: &Value, text: Option<&str>) -> Vec<CompletionCandidate>`: parsa `CompletionItem[]` o `CompletionList`, ripulisce gli snippet, calcola `replace_from` in byte e ordina stabilmente per `sortText`.
  - `pub fn parse_definition(value: &Value) -> Vec<SourceLocation>`: parsa `Location`, `Location[]` o `LocationLink[]` convertendo gli URI tramite `uri::uri_to_path`.
- **Input / Output e impatto:** riceve `serde_json::Value` e `&str` da `session.rs`, chiama `encoding.rs` e `uri.rs`, e produce strutture `telchar-core` emesse in `LspEvent`.

## `encoding.rs`
- **Contenuto e dati:**
  - `pub struct LspPosition { pub line: u32, pub character: u32 }` (con `pub fn to_json(self) -> Value`).
- **Responsabilità e invarianti:** funge da ponte puro tra il sistema di coordinate dell'editor (riga 0-based, colonna 0-based in byte UTF-8) e lo standard LSP (riga 0-based, `character` in code unit UTF-16). Invariante: ogni operazione applica clamp sicuro ai limiti della riga/testo e arretra al confine di carattere UTF-8 valido (`is_char_boundary`) o all'inizio della coppia surrogata UTF-16 senza mai andare in panico su indici fuori scala o multi-byte.
- **Funzioni chiave:**
  - `pub fn line_text(text: &str, line: usize) -> &str`: estrae la riga 0-based rimuovendo eventuale `\r`.
  - `pub fn byte_to_utf16_col(line: &str, col_byte: usize) -> usize` e `pub fn utf16_to_byte_col(line: &str, col_utf16: usize) -> usize`: conversioni bidirezionali colonna byte <-> code unit UTF-16.
  - `pub fn to_lsp_position(text: &str, line: usize, col_byte: usize) -> LspPosition` e `pub fn from_lsp_position(text: &str, pos: LspPosition) -> (usize, usize)`: conversioni complete di posizione.
  - `pub fn byte_offset(text: &str, line: usize, col_byte: usize) -> usize`, `pub fn apply_change(text: &str, range: &Range, nuovo: &str) -> String`, `pub fn range_to_json(text: &str, range: &Range) -> Value`: calcolo offset assoluti, applicazione incrementale di `TextChange` e serializzazione di `Range` LSP.
- **Input / Output e impatto:** modulo puro chiamato da `session.rs` (per `DidChange`, `Completion`, `Definition`) e da `parse.rs` (per diagnostiche e `textEdit` del completamento).

## `uri.rs`
- **Contenuto e dati:** funzioni pure prive di strutture dati proprie.
- **Responsabilità e invarianti:** converte in modo deterministico e cross-platform tra `std::path::Path` e URI `file://` conforme a LSP, gestendo separatori Windows (`\`), prefissi extended-length (`\\?\`), drive letter (`C:` / `c%3A`), host `localhost` e percent-encoding/decoding UTF-8. Fornisce inoltre una chiave canonica per indicizzare i documenti in `HashMap` evitando duplicati dovuti a separatori diversi o case-insensitivity su Windows.
- **Funzioni chiave:**
  - `pub fn path_to_uri(path: &Path) -> String`: converte un percorso filesystem in URI `file:///...` con percent-encoding dei byte non non-riservati.
  - `pub fn uri_to_path(uri: &str) -> Option<PathBuf>`: decodifica un URI `file://` in `PathBuf` (restituisce `None` per altri schemi).
  - `pub fn path_key(path: &Path) -> String`: normalizza i separatori in `/` e converte in minuscolo su Windows.
- **Input / Output e impatto:** chiamato da `session.rs` (per `initialize`, `didOpen`/`didChange`/`didSave`/`didClose`, richieste e matching di `publishDiagnostics`) e da `parse.rs` (per risolvere le destinazioni di `textDocument/definition`).
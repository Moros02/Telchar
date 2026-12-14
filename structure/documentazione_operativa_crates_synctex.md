La cartella `crates/synctex` implementa la navigazione bidirezionale SyncTeX (`Editor <-> PDF`) invocando il CLI esterno `synctex` senza dipendenze dalla GUI o da `telchar-pdf`. Il file `Cargo.toml` risiede nella radice `crates/synctex`, mentre tutti i sorgenti Rust si trovano nella sottocartella `crates/synctex/src/`. Il flusso interno parte dalle API asincrone pubbliche `forward` e `inverse` in `lib.rs` (che verificano gli artefatti e risolvono i percorsi relativi/assoluti), passa a `cli.rs` per individuare ed eseguire il binario `synctex` con timeout e senza console, e termina nelle funzioni pure di `parse.rs` che convertono l'output testuale in `PdfLocation` o `SourceLocation` di `telchar-core`.

## `Cargo.toml`

*(posizionato nella radice `crates/synctex/Cargo.toml`; tutti i file successivi risiedono in `crates/synctex/src/`)*

- **Contenuto e dati:**
  - `[package]`: `name = "telchar-synctex"`, `version.workspace = true`, `edition.workspace = true`.
  - `[dependencies]`: `telchar-core = { path = "../core" }`, `tokio = { workspace = true, features = ["process", "time", "rt"] }`.
- **Responsabilità e invarianti:** definisce le dipendenze minime del crate `telchar-synctex`, limitando `tokio` ai sottosistemi `process`, `time` e `rt` ed evitando qualsiasi accoppiamento con `iced` o con il motore `telchar-pdf`.
- **Funzioni chiave:** manifesto dichiarativo Cargo (nessuna funzione Rust).
- **Input / Output e impatto:** governa la compilazione della libreria consumata dal crate principale `telchar`.

## `lib.rs`

*(allegato come `lib_5.rs`)*

- **Contenuto e dati:**
  - `#[derive(Debug, Clone, PartialEq)] pub enum SyncTexError`: `NotAvailable(String)`, `NoMatch`, `Parse(String)`, `Io(String)` (implementa `fmt::Display` e `std::error::Error`).
  - Moduli interni privati: `mod cli;`, `mod parse;`.
- **Responsabilità e invarianti:** espone l'API pubblica del crate per la ricerca diretta (`forward`: sorgente -> PDF) e inversa (`inverse`: PDF -> sorgente). Invarianti: verifica preventivamente l'esistenza su disco di `artifacts.synctex` (`.synctex.gz`); converte le pagine tra la convenzione pubblica 0-based e quella 1-based del CLI `synctex`; gestisce la discrepanza dei percorsi registrati in `.synctex.gz` tentando sia il percorso assoluto sia le forme relative alla directory del PDF e al suo parent (`candidati_input` / `risolvi_input`).
- **Funzioni chiave:**
  - `pub async fn forward(artifacts: &BuildArtifacts, at: &SourceLocation) -> Result<Vec<PdfLocation>, SyncTexError>`: esegue `synctex view -i <line>:<col>:<file> -o <pdf>` iterando sui candidati di percorso finché non ottiene almeno una corrispondenza.
  - `pub async fn inverse(artifacts: &BuildArtifacts, page: usize, x_pt: f32, y_pt: f32) -> Result<SourceLocation, SyncTexError>`: esegue `synctex edit -o <page+1>:<x_pt>:<y_pt>:<pdf>` e normalizza il percorso sorgente restituito.
  - `pub(crate) fn candidati_input(sorgente: &Path, pdf: &Path) -> Vec<PathBuf>` e `pub(crate) fn risolvi_input(input: &str, pdf: &Path) -> PathBuf`: mappano i percorsi sorgente tra filesystem e archivio SyncTeX eliminando duplicati.
- **Input / Output e impatto:** riceve `BuildArtifacts` e coordinate/posizioni da `crates/app`, orchestra `cli::esegui` e `parse::{parse_view, parse_edit}`, e restituisce `Vec<PdfLocation>` o `SourceLocation` di `telchar-core`.

## `cli.rs`

- **Contenuto e dati:**
  - `const TIMEOUT: Duration = Duration::from_secs(15);`.
  - `const CREATE_NO_WINDOW: u32 = 0x0800_0000;` (solo `#[cfg(windows)]`).
  - `const NOME_PROGRAMMA: &str` (`"synctex.exe"` su Windows, `"synctex"` altrove).
- **Responsabilità e invarianti:** incapsula l'individuazione e l'esecuzione del sottoprocesso `synctex`. Invarianti: rispetta l'invariante I10 cercando `synctex` prima accanto all'eseguibile di Telchar (`std::env::current_exe()`) e ripiegando poi sul `PATH`; rispetta l'invariante I2 impostando `Stdio::null()` su stdin, `kill_on_drop(true)` e `CREATE_NO_WINDOW` su Windows; applica un timeout rigido di 15 secondi e segnala `SyncTexError::NotAvailable` se il binario non è installato (`ErrorKind::NotFound`).
- **Funzioni chiave:**
  - `pub(crate) fn programma_in(cartella_exe: Option<&Path>) -> PathBuf`: risolve il percorso del binario `synctex` dando precedenza alla cartella dell'eseguibile.
  - `pub(crate) async fn esegui(args: &[String], cwd: Option<&Path>) -> Result<String, SyncTexError>`: avvia il comando nella directory `cwd`, attende l'output entro `TIMEOUT` e restituisce lo `stdout` UTF-8 lossy (oppure `SyncTexError::Io` leggendo `stderr` se lo `stdout` è vuoto e l'exit status non è zero).
- **Input / Output e impatto:** chiamato esclusivamente da `lib.rs` (`forward` e `inverse`); produce la stringa `stdout` passata ai parser di `parse.rs`.

## `parse.rs`

*(allegato come `parse_2.rs`)*

- **Contenuto e dati:**
  - `#[derive(Debug, Clone, PartialEq)] pub(crate) struct SorgenteGrezza { pub input: String, pub line: usize, pub column: Option<usize> }`.
  - `#[derive(Default)] struct Parziale { page: Option<usize>, h: Option<f32>, v: Option<f32>, w: Option<f32>, altezza: Option<f32> }`.
- **Responsabilità e invarianti:** modulo puro che estrae e converte i record chiave/valore compresi tra i delimitatori `SyncTeX result begin` e `SyncTeX result end`. Invarianti: converte `Page` da 1-based a 0-based scartando `page == 0`; trasforma la coordinata verticale `v` (linea di base del box SyncTeX) nel bordo superiore del rettangolo `(v - H).max(0.0)` coerente con `PdfLocation`; interpreta `Column: -1` in `synctex edit` come `None` e `Line < 1` o assenza di record come `SyncTexError::NoMatch`; restituisce `SyncTexError::Parse` se mancano i marcatori di blocco o il campo obbligatorio `Line`.
- **Funzioni chiave:**
  - `pub(crate) fn parse_view(uscita: &str) -> Result<Vec<PdfLocation>, SyncTexError>`: estrae tutti i record delimitati da `Output` o `Page` dell'output di `synctex view` e li converte in `Vec<PdfLocation>`.
  - `pub(crate) fn parse_edit(uscita: &str) -> Result<SorgenteGrezza, SyncTexError>`: estrae il primo match (`Input`, `Line`, `Column`) dall'output di `synctex edit`.
- **Input / Output e impatto:** riceve l'output testuale prodotto da `cli::esegui` e restituisce strutture dati consumate da `lib.rs`; eventuali variazioni nel formato testuale del CLI `synctex` richiedono aggiornamenti solo in questo file.
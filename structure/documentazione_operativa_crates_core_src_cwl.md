La cartella `crates/core/src/cwl` implementa il motore dati puro e sincrono per l'autocompletamento combinato di `Telchar`, basato esclusivamente su `std` senza runtime asincrono o dipendenze GUI. `parser` decodifica e normalizza i dizionari `.cwl` (TeXstudio) e `.tcwl` in voci strutturate (`DictEntry`), `user_config` gestisce lettura, aggiornamento e scrittura atomica dei file personalizzabili dall'utente (`supersede.tcwl` e `scores.tcwl`), mentre `ranker` fonde dizionari locali, candidati LSP, sorgenti del CST e preferenze utente in un elenco ordinato secondo un ranking deterministico a 4 fasce.

## `mod.rs`
*(allegato come `mod_5.rs`)*
- **Contenuto e dati:**
  - Moduli pubblici: `pub mod parser`, `pub mod ranker`, `pub mod user_config`.
  - Struct condivisa: `pub struct FileWarning { pub line: usize, pub message: String }` (segnalazione non fatale 1-based durante il parsing di file `.cwl`/`.tcwl`).
  - Re-export pubblici: `command_key`, `decode_cwl_bytes`, `load_dictionary`, `parse_cwl`, `CwlDictionary`, `DictEntry`, `ZoneMask` (da `parser`); `arg_kind`, `env_kind`, `frecency_bonus`, `frecency_weight`, `merge_and_rank`, `ArgKind`, `EnvKind`, `LocalSources`, `RankInput`, `RankOptions`, `RankTier`, `RankedCandidate`, `BONUS_CONTESTO`, `FRECENCY_MAX` (da `ranker`); `create_if_missing`, `now_unix_secs`, `parse_supersede`, `read_to_string_opt`, `write_atomic`, `ConfigError`, `FrequentEntry`, `ScoresConfig`, `SupersedeList`, `DEFAULT_SCORES`, `DEFAULT_SUPERSEDE` (da `user_config`).
- **Responsabilità e invarianti:** aggrega ed espone l'API pubblica del sottosistema `telchar_core::cwl`. Invariante: nessuna dipendenza esterna oltre `std` e moduli fratelli di `telchar-core`.
- **Funzioni chiave:** solo dichiarazioni `pub mod`, `pub use` e `FileWarning`.
- **Input / Output e impatto:** interfaccia pubblica consumata da `crates/app` (in particolare `crates/app/src/editor/cwl`); modifiche ai re-export impattano direttamente il caricamento dizionari e il completamento nell'editor.

## `parser.rs`
- **Contenuto e dati:**
  - Costanti: `pub const PESO_PREDEFINITO: u8 = 50`, `pub const PESO_INTERNO: u8 = 10`, `PLACEHOLDER_AMBIENTE: &[&str] = &["env", "envname", "environment", "name", "type", "environ"]`.
  - `pub struct ZoneMask`: `pub preamble: bool`, `pub body: bool`, `pub math: bool`.
  - `pub struct DictEntry`: `pub key: String`, `pub label: String`, `pub insert_text: String`, `pub cursor_back: usize`, `pub weight: u8`, `pub zones: ZoneMask`, `pub env: Option<String>`, `pub internal: bool`, `pub package: Option<String>`, `pub defines_env: Option<String>`.
  - `pub struct CwlDictionary`: `pub entries: Vec<DictEntry>`, `pub includes: Vec<String>`, `pub warnings: Vec<FileWarning>`.
- **Responsabilità e invarianti:** parser tollerante e di sola lettura per file `.cwl` (TeXstudio) e `.tcwl` (estesi con `#@<peso>` e `#env:<nome>`). Invarianti:
  - un file malformato o con byte Latin-1 non blocca mai l'avvio: righe non valide generano `FileWarning` e i byte non UTF-8 sono decodificati come Latin-1 rimuovendo eventuali BOM UTF-8;
  - le flag di priorità assoluta dei `.cwl` esterni (`S`, `r`, `c`, `l`) vengono ignorate: la priorità assoluta proviene solo da `supersede.tcwl` e `scores.tcwl`;
  - i blocchi `#keyvals:` ... `#endkeyvals` sono saltati;
  - `command_key` normalizza le firme mantenendo `*` finale e includendo l'argomento letterale per `\begin{x}` / `\end{x}` (es. `\begin{tabular}`), mentre ignora i `#1` dei parametri macro e i `\#` escapati nella separazione delle flag.
- **Funzioni chiave:**
  - `pub fn command_key(signature: &str) -> String`: estrae la chiave canonica di deduplicazione/ranking da una firma o etichetta.
  - `pub fn parse_cwl(testo: &str, pacchetto: Option<&str>) -> CwlDictionary`: analizza il testo di un dizionario producendo voci, direttive `#include:` e avvisi.
  - `pub fn decode_cwl_bytes(byte: &[u8]) -> String`: decodifica byte UTF-8 con fallback Latin-1 e strip del BOM.
  - `pub fn load_dictionary(path: &Path) -> Result<CwlDictionary, ConfigError>`: legge un file da disco, lo decodifica e invoca `parse_cwl` usando lo stem come `package`.
  - `impl ZoneMask`: `is_any(&self) -> bool`, `contains(&self, zone: DocumentZone) -> bool`, `single(&self) -> Option<DocumentZone>`, `preamble_only(&self) -> bool`.
- **Input / Output e impatto:** legge file `.cwl`/`.tcwl` da `assets/` o `user_cwl`, dipende da `crate::syntax::DocumentZone` e `super::user_config::ConfigError`; produce `CwlDictionary` e `DictEntry` consumati da `ranker` e `crates/app`.

## `user_config.rs`
- **Contenuto e dati:**
  - Costanti: `pub const DEFAULT_SUPERSEDE: &str`, `pub const DEFAULT_SCORES: &str`.
  - `pub enum ConfigError`: `Io { path: PathBuf, message: String }`.
  - `pub struct SupersedeList`: `pub commands: Vec<String>`, `pub warnings: Vec<FileWarning>`.
  - `pub struct FrequentEntry`: `pub count: u32`, `pub last_used: Option<u64>`.
  - `pub struct ScoresConfig`: campi privati `lines: Vec<String>`, `crlf: bool`, `overrides: BTreeMap<String, u8>`, `frequent: BTreeMap<String, FrequentEntry>`, `dirty: bool` + campo pubblico `pub warnings: Vec<FileWarning>`.
- **Responsabilità e invarianti:** gestisce lettura, mutazione in memoria e persistenza atomica dei file editabili dall'utente `supersede.tcwl` e `scores.tcwl`. Invarianti:
  - `write_atomic` scrive su file temporaneo nella stessa directory (`.<nome>.<pid>.tmp`), esegue `sync_all()` e poi `rename()` per impedire corruzioni su crash;
  - `ScoresConfig` conserva le righe testuali originali (`lines`) e la convenzione di fine riga (`LF`/`CRLF`): `record_use` aggiorna in-place la sezione `[frequent]` preservando commenti, sezione `[override]` e sezioni sconosciute;
  - retrocompatibilità con il vecchio formato `[frequent]` senza timestamp (`\comando = contatore`).
- **Funzioni chiave:**
  - `pub fn now_unix_secs() -> u64`: restituisce il timestamp Unix corrente in secondi.
  - `pub fn read_to_string_opt(path: &Path) -> Result<Option<String>, ConfigError>`: legge un file opzionale (`None` su `NotFound`, decodifica lossy UTF-8).
  - `pub fn write_atomic(path: &Path, contenuto: &str) -> Result<(), ConfigError>` e `pub fn create_if_missing(path: &Path, contenuto: &str) -> Result<bool, ConfigError>`: scrittura atomica e inizializzazione dei file di default.
  - `pub fn parse_supersede(testo: &str) -> SupersedeList`: estrae l'elenco ordinato e privo di duplicati dei comandi prioritari.
  - `impl ScoresConfig`: `parse(testo: &str) -> Self`, `override_for(&self, chiave: &str) -> Option<u8>`, `frequent_for(&self, chiave: &str) -> Option<FrequentEntry>`, `record_use(&mut self, chiave: &str, now: u64)`, `render(&self) -> String`, `is_dirty(&self) -> bool`, `mark_saved(&mut self)`.
- **Input / Output e impatto:** chiamato da `crates/app` (inizializzazione config utente, conferma completamento con Invio/Tab, esportazione impostazioni in `settings_io.rs`) e da `ranker` (sola lettura); muta `scores.tcwl` e `supersede.tcwl` su disco.

## `ranker.rs`
- **Contenuto e dati:**
  - Costanti: `pub const BONUS_CONTESTO: f32 = 20.0`, `pub const FRECENCY_MAX: f32 = 30.0`, `SCORE_LSP: f32 = 5.0`, `SCORE_LSP_INTERNO: f32 = 1.0`, `PESO_SENZA_DATA: f32 = 0.3`.
  - Enum di ordinamento e classificazione:
    - `pub enum RankTier { Supersede, PrefixMatch, SubstringMatch, LspFallback }`
    - `pub enum ArgKind { Reference, Citation, File, Environment, Package }`
    - `pub enum EnvKind { MathOnly, DisplayMath, TextOnly, Any }`
  - Struct di input/output:
    - `pub struct RankedCandidate`: `pub candidate: CompletionCandidate`, `pub tier: RankTier`, `pub score: f32`, `pub key: String`, `pub cursor_back: usize`.
    - `pub struct LocalSources`: `pub labels: Vec<String>`, `pub citations: Vec<String>`, `pub files: Vec<String>`.
    - `pub struct RankOptions`: `pub now: u64`, `pub explicit: bool`, `pub strict_context: bool`, `pub max_results: Option<usize>`.
    - `pub struct RankInput<'a>`: `pub prefix: &'a str`, `pub context: &'a SyntaxContext`, `pub entries: &'a [DictEntry]`, `pub lsp: &'a [CompletionCandidate]`, `pub supersede: &'a [String]`, `pub scores: &'a ScoresConfig`, `pub sources: &'a LocalSources`, `pub options: &'a RankOptions`.
- **Responsabilità e invarianti:** motore puro e deterministico di fusione e ordinamento dei candidati di completamento. Invarianti:
  - nei commenti (`DocumentZone::Comment`) restituisce lista vuota salvo richiesta esplicita (`options.explicit == true`);
  - un override pari a `0` in `scores.tcwl` nasconde completamente la voce (anche se proveniente dall'LSP), e un candidato LSP omonimo di una voce locale filtrata dal contesto non rientra come fallback;
  - dentro il primo argomento obbligatorio (`arg_index == 0`) di comandi specializzati (`\ref`, `\cite`, `\input`, `\usepackage`, `\begin`, `\end`) propone esclusivamente elementi di dominio (`ArgKind`) e non comandi;
  - `\end{` propone sempre per primo l'ambiente attivo senza filtri di zona, mentre `\begin{` filtra gli ambienti per zona tramite `env_kind` (evitando l'annidamento di `DisplayMath` dentro `Math` e bloccando `MathOnly` fuori dalla matematica).
- **Funzioni chiave:**
  - `pub fn frecency_weight(elapsed_secs: u64) -> f32` e `pub fn frecency_bonus(entry: &FrequentEntry, now: u64) -> f32`: calcolano il bonus frecency con decadimento a gradini (`<= 1h: 1.0`, `<= 24h: 0.6`, `<= 7g: 0.3`, `<= 30g: 0.2`, `> 30g: 0.1`) limitato a `FRECENCY_MAX`.
  - `pub fn arg_kind(arg: &CommandArgContext) -> Option<ArgKind>`: determina se il cursore si trova in un argomento specializzato.
  - `pub fn env_kind(nome: &str) -> EnvKind`: classifica gli ambienti LaTeX in base alla zona ammessa.
  - `pub fn merge_and_rank(input: &RankInput<'_>) -> Vec<RankedCandidate>`: punto di ingresso principale che instrada tra completamento di argomenti (`rank_argument`) e comandi (`rank_commands`), applica le 4 fasce e ordina per fascia, punteggio decrescente, lunghezza crescente e ordine alfabetico.
- **Input / Output e impatto:** riceve `RankInput` da `crates/app` combinando `DictEntry`, `CompletionCandidate` (da `crate::completion`), `SyntaxContext` (da `crate::syntax`), `ScoresConfig` e `LocalSources`; restituisce `Vec<RankedCandidate>` pronto per il popup UI (`crates/app/src/ui/completion.rs`).
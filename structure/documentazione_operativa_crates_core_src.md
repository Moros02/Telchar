La cartella `crates/core/src` definisce il modello di dominio condiviso e puro di `Telchar`, privo di dipendenze dalla GUI o da I/O di sistema operativo. Fornisce i tipi fondamentali per progetto, percorsi, profili e opzioni di compilazione, diagnostiche, simboli outline, completamento, contesto sintattico e temi dell'editor, fungendo da contratto comune tra `telchar-build`, `telchar-lsp`, `telchar-pdf`, `telchar-synctex`, `telchar-syntax` e `crates/app`.

## `lib.rs`

*(allegato come `lib_2.rs`)*

* **Contenuto e dati:**

  * Moduli pubblici: `pub mod artifacts`, `pub mod build_options`, `pub mod completion`, `pub mod cwl`, `pub mod diagnostic`, `pub mod location`, `pub mod magic`, `pub mod outline`, `pub mod paths`, `pub mod profile`, `pub mod project`, `pub mod settings`, `pub mod syntax`, `pub mod theme`, `pub mod theme_import`.

  * Re-export pubblici nella root del crate (`telchar_core::*`) dei principali tipi e funzioni di ciascun modulo.

* **Responsabilità e invarianti:** aggrega ed espone l'API pubblica del crate `telchar-core`. Invariante: nessuna dipendenza da toolkit grafici o runtime asincroni.

* **Funzioni chiave:** solo dichiarazioni `pub mod` e `pub use`.

* **Input / Output e impatto:** interfaccia di contratto per l'intero workspace; qualsiasi modifica ai re-export impatta tutte le crate dipendenti.

## `artifacts.rs`

* **Contenuto e dati:**

  * `pub struct BuildArtifacts`: `pub pdf: PathBuf`, `pub log: PathBuf`, `pub synctex: PathBuf`, `pub aux: PathBuf`, `pub bcf: PathBuf`, `pub bbl: PathBuf`.

* **Responsabilità e invarianti:** rappresenta l'insieme dei file prodotti da una compilazione LaTeX, rispettando `-output-directory` e `-jobname`. Funzione pura senza accesso al disco.

* **Funzioni chiave:**

  * `pub fn from_pdf(pdf_path: PathBuf) -> Self`: deriva i percorsi di `.synctex.gz`, `.log`, `.aux`, `.bcf` e `.bbl` accanto a un PDF esistente usando la stessa directory e lo stesso `file_stem`.

* **Input / Output e impatto:** usato da `telchar-build` (`plan::expected_artifacts`) e da `crates/app` all'apertura manuale di un PDF o al termine di una build.

## `build_options.rs`

* **Contenuto e dati:**

  * `pub struct MetaCommands`: `pub compila_e_visualizza: String`, `pub compilatore_predefinito: String`, `pub visualizzatore_predefinito: String`, `pub visualizzatore_pdf: String`, `pub bibliografia: String`, `pub indice: String`, `pub glossario: String`, `pub catena_ps: String`.

  * `pub struct UserCommand`: `pub id: String`, `pub comando: String`.

  * `pub enum StdoutPolicy`: `SoloComandiUtente`, `Sempre`, `Mai` (`pub const ALL: [StdoutPolicy; 3]`).

  * `pub struct CompilationFlags`: `pub controlla_bibliografia: bool`, `pub mostra_messaggi_avvio: bool`, `pub riusa_istanza_visualizzatore: bool`, `pub sostituisci_variabili_ambiente: bool`, `pub mostra_log_su_errore: bool`, `pub interpreta_commenti_magici: bool`, `pub modalita_interattiva_build: bool`, `pub mostra_stdout: StdoutPolicy`, `pub max_cicli_compilazione: u32`.

  * `pub struct AdditionalSearchPaths`: `pub file_registro: String`, `pub file_pdf: String`, `pub comandi_path: String`.

  * `pub struct BuildOptions`: `pub meta: MetaCommands`, `pub comandi_utente: Vec<UserCommand>`, `pub opzioni: CompilationFlags`, `pub percorsi_aggiuntivi: AdditionalSearchPaths`.

  * `pub struct CommandContext`: `pub root_file: PathBuf`, `pub current_file: Option<PathBuf>`, `pub env: Vec<(String, String)>`.

  * `pub enum ResolvedStep`: `External { program: String, args: Vec<String>, is_user_command: bool, raw_expanded: String }`, `InternalPdfView { embedded: bool }`.

  * `pub enum CommandResolveError`: `EmptyCommand`, `UnclosedQuote`, `CycleDetected(String)`, `UnknownMetaCommand(String)`.

* **Responsabilità e invarianti:** modella la configurazione di compilazione stile TeXstudio (meta-comandi `txs:///...`, comandi utente con segnaposto `%`, `%.tex`, `?ame`, `?am`, `?a`, `?c:...`, catene pipe `|`) e risolve espressioni in passi eseguibili. Invariante: rileva i riferimenti circolari tra meta-comandi/comandi utente tramite `HashSet<String>` impedendo ricorsioni infinite; rispetta virgolette ed escape durante splitting su `|` e tokenizzazione.

* **Funzioni chiave:**

  * `pub fn espandi_segnaposto_comando(template: &str, ctx: &CommandContext, sostituisci_env: bool) -> String`: espande variabili d'ambiente opzionali (`$VAR`, `${VAR}`, `%VAR%`) e segnaposto TeXstudio.

  * `pub fn tokenizza_comando(cmd_line: &str) -> Result<(String, Vec<String>), CommandResolveError>`: divide programma e argomenti gestendo virgolette singole/doppie ed escape.

  * `pub fn dividi_catena_pipe(expr: &str) -> Vec<String>`: separa i segmenti di una pipeline su `|` fuori dalle virgolette.

  * `pub fn risolvi_catena(expr: &str, options: &BuildOptions, ctx: &CommandContext) -> Result<Vec<ResolvedStep>, CommandResolveError>` e `pub fn risolvi_comando_utente(cmd: &UserCommand, options: &BuildOptions, ctx: &CommandContext) -> Result<Vec<ResolvedStep>, CommandResolveError>`: risolvono ricorsivamente URI `txs:///` e comandi esterni.

  * `impl BuildOptions`: `opzioni_compilatore_disponibili(&self) -> Vec<String>`, `motore_dedotto(&self) -> Option<Engine>`, `trova_comando_utente(&self, id: &str) -> Option<&UserCommand>`.

* **Input / Output e impatto:** serializzato in `Settings` (`settings.rs`) e consumato dal runner comandi custom/interattivo in `crates/app`.

## `completion.rs`

*(allegato come `completion_2.rs`)*

* **Contenuto e dati:**

  * Costanti: `COMANDI_FONDAMENTALI: &[&str]`, `COMANDI_COMUNI: &[&str]`.

  * `pub enum CompletionCategory`: `Command`, `Environment`, `Label`, `Citation`, `File`, `Package`, `Other`.

  * `pub struct CompletionCandidate`: `pub label: String`, `pub insert_text: String`, `pub detail: Option<String>`, `pub category: CompletionCategory`, `pub replace_from: Option<usize>`.

* **Responsabilità e invarianti:** definisce i candidati di completamento indipendenti dal protocollo LSP (colonne 0-based in byte nella riga). Invarianti: le macro interne TeX contenenti `@` sono nascoste per `Command` e `Other` a meno che il prefisso digitato non contenga `@`, mentre chiavi bibliografiche (`rossi@2020`) o percorsi non sono mai filtrati come macro interne.

* **Funzioni chiave:**

  * `pub fn is_internal_tex_macro(label: &str) -> bool`: verifica presenza di `@`.

  * `pub fn relevance_score(candidate: &CompletionCandidate) -> u32`: assegna punteggio di rilevanza (100 elementi contestuali, 90 comandi fondamentali, 75 comandi comuni, 50 altri, 5 macro interne).

  * `pub fn filter_candidates(candidates: &[CompletionCandidate], prefix: &str) -> Vec<usize>`: filtra e ordina gli indici dei candidati per qualità match (`starts_with` poi `contains`), rilevanza, lunghezza e ordine originale.

  * `impl CompletionCategory`: `tag(self) -> &'static str`; `impl CompletionCandidate`: `match_rank(&self, prefix: &str) -> Option<u8>`.

* **Input / Output e impatto:** prodotto da `telchar-lsp` e consumato da `cwl::ranker` e dalla UI di completamento in `crates/app`.

## `diagnostic.rs`

* **Contenuto e dati:**

  * `pub enum Severity`: `Error`, `Warning`.

  * `pub enum DiagnosticSource`: `TexLog` (default), `Lsp`, `Spelling`.

  * `pub struct Diagnostic`: `pub severity: Severity`, `pub file: Option<PathBuf>`, `pub line: usize` (1-based), `pub message: String`, `pub column: Option<usize>` (0-based byte), `pub source: DiagnosticSource`, `pub context: Option<String>`.

* **Responsabilità e invarianti:** unifica errori e warning provenienti dal log TeX, da `texlab` e dal correttore ortografico `ltex-ls`. Invarianti:

  * dopo `resolve_files` o assegnazione da LSP, `file` è assoluto e normalizzato lessicalmente;

  * `merge_diagnostics` tratta le diagnostiche `TexLog` come autorevoli (restano tutte e precedono le altre); le diagnostiche `Lsp` sono scartate se la build ha già segnalato la stessa `Severity` sullo stesso file normalizzato e stessa riga; le `Spelling` non si deduplicano mai contro la build.

* **Funzioni chiave:**

  * `pub fn resolve_files(diagnostics: &mut [Diagnostic], base: &Path)`: risolve e normalizza i percorsi relativi delle diagnostiche rispetto alla directory base del progetto.

  * `pub fn merge_diagnostics(build: &[Diagnostic], lsp: &[Diagnostic]) -> Vec<Diagnostic>`: fonde e deduplica diagnostiche della build e sorgenti live.

  * `impl DiagnosticSource`: `is_build(self) -> bool`, `is_lsp(self) -> bool`, `is_spelling(self) -> bool`.

* **Input / Output e impatto:** prodotto da `telchar-build` (`log.rs`) e `telchar-lsp`; fuso e visualizzato nel pannello Problemi e nei gutter dell'editor in `crates/app`.

## `location.rs`

* **Contenuto e dati:**

  * `pub struct SourceLocation`: `pub file: PathBuf`, `pub line: usize` (1-based), `pub column: Option<usize>` (0-based byte).

  * `pub struct PdfLocation`: `pub page: usize` (0-based), `pub x_pt: f32`, `pub y_pt: f32`, `pub width_pt: f32`, `pub height_pt: f32`.

* **Responsabilità e invarianti:** definisce le coordinate canoniche condivise tra sorgente LaTeX (`line` 1-based, `column` 0-based byte) e pagina PDF (`page` 0-based, dimensioni in punti tipografici).

* **Funzioni chiave:** strutture dati pure senza metodi.

* **Input / Output e impatto:** contratto centrale per la sincronizzazione bidirezionale tra `telchar-synctex`, `telchar-pdf`, `telchar-lsp` e `crates/app`.

## `magic.rs`

* **Contenuto e dati:**

  * Costante: `const MAX_RIGHE: usize = 50`.

* **Responsabilità e invarianti:** estrae i magic comments stile TeXstudio (`% !TeX root|program|ts-program|encoding = valore`, case-insensitive) analizzando esclusivamente le prime `50` righe del sorgente. Invariante: vince sempre la prima occorrenza valida di ogni chiave.

* **Funzioni chiave:**

  * `pub fn parse_magic_comments(source: &str) -> MagicComments`: analizza l'intestazione del file `.tex` e popola `MagicComments`.

* **Input / Output e impatto:** chiama `Engine::from_name` (`profile.rs`) e produce `MagicComments` (`project.rs`); invocato da `project::risolvi_radice` e `crates/app` all'apertura/compilazione dei file.

## `outline.rs`

*(allegato come `outline_2.rs`)*

* **Contenuto e dati:**

  * `pub enum SymbolKind`: `Part`, `Chapter`, `Section`, `SubSection`, `SubSubSection`, `Paragraph`, `Label`, `Environment`, `Other`.

  * `pub struct OutlineSymbol`: `pub name: String`, `pub kind: SymbolKind`, `pub line: usize` (1-based), `pub children: Vec<OutlineSymbol>`.

* **Responsabilità e invarianti:** rappresenta la struttura gerarchica del documento (sezioni, label, ambienti) indipendentemente da LSP/CST. Invariante: in `nest_by_level`, le sezioni si annidano in base alla gerarchia `SymbolKind::level()` (`0..=5`), mentre simboli non-sezione (`level() == None`) diventano figli della sezione aperta più profonda.

* **Funzioni chiave:**

  * `pub fn flatten_outline(symbols: &[OutlineSymbol]) -> Vec<(usize, &OutlineSymbol)>`: appiattisce l'albero in ordine di documento associando la profondità di annidamento.

  * `pub fn nest_by_level(flat: Vec<OutlineSymbol>) -> Vec<OutlineSymbol>`: ricostruisce l'albero gerarchico a partire da una lista piatta ordinata per riga.

  * `impl SymbolKind`: `level(self) -> Option<u8>`.

* **Input / Output e impatto:** popolato da `telchar-syntax` (CST) o `telchar-lsp` e consumato dal pannello Struttura/Outline in `crates/app`.

## `paths.rs`

* **Contenuto e dati:** funzioni pure su `std::path::{Component, Path, PathBuf}` senza struct proprie.

* **Responsabilità e invarianti:** esegue normalizzazione esclusivamente *lessicale* dei percorsi senza accedere al filesystem né risolvere symlink, garantendo che le chiavi dei buffer aperti, `Project::root` e `Diagnostic.file` coincidano sempre. Invariante: rimuove `.`, risolve `..` senza mai risalire oltre la radice assoluta, preserva `..` iniziali nei percorsi relativi e mappa il percorso vuoto a `.`.

* **Funzioni chiave:**

  * `pub fn normalize_path(p: &Path) -> PathBuf`: normalizza lessicalmente un percorso.

  * `pub fn resolve_in(base: &Path, p: &Path) -> PathBuf`: risolve `p` rispetto a `base` se relativo e lo normalizza.

* **Input / Output e impatto:** modulo fondazionale usato da `project.rs`, `diagnostic.rs`, `settings.rs` e `crates/app`.

## `profile.rs`

* **Contenuto e dati:**

  * `pub enum Engine`: `PdfLatex`, `XeLatex`, `LuaLatex`, `Tectonic`, `Latexmk` (`pub const ALL: [Engine; 5]`).

  * `pub enum PostStep`: `Bibtex`, `Biber`, `Makeindex`, `Custom { program: String, args: Vec<String> }`.

  * `pub enum Preset`: `Final`, `Draft`, `Fast` (`pub const ALL: [Preset; 3]`).

  * `pub struct BuildProfile`: `pub name: String`, `pub preset: Preset`, `pub engine: Engine`, `pub extra_args: Vec<String>`, `pub inject_before_input: Vec<String>`, `pub output_dir: Option<PathBuf>`, `pub jobname: Option<String>`, `pub timeout_secs: u64`.

* **Responsabilità e invarianti:** definisce motori TeX, preset di compilazione e profili di build. Invariante: `is_adaptive()` è `true` esclusivamente quando `preset == Preset::Final` e il motore non è atomico (`!engine.is_atomic()`, escludendo `Tectonic` e `Latexmk`); `Preset::Draft` inietta `\PassOptionsToPackage{draft}{graphicx}` e usa timeout 60s (120s per `Final`).

* **Funzioni chiave:**

  * `impl Engine`: `program(&self) -> &'static str`, `from_name(nome: &str) -> Option<Engine>`, `supports_synctex(&self) -> bool`, `supports_draftmode(&self) -> bool`, `is_atomic(&self) -> bool`.

  * `impl Preset`: `name(&self) -> &'static str`, `from_name(nome: &str) -> Option<Preset>`.

  * `impl BuildProfile`: `from_preset(preset: Preset) -> Self`, `builtin_final() -> Self`, `builtin_draft() -> Self`, `builtin_fast() -> Self`, `with_engine(mut self, engine: Engine) -> Self`, `is_adaptive(&self) -> bool`.

* **Input / Output e impatto:** condiviso tra `settings.rs`, `build_options.rs`, `telchar-build` (`plan.rs`, `run.rs`) e la toolbar/impostazioni di `crates/app`.

## `project.rs`

* **Contenuto e dati:**

  * `pub struct Project`: `pub root: PathBuf`.

  * `pub struct MagicComments`: `pub root: Option<PathBuf>`, `pub program: Option<Engine>`, `pub encoding: Option<String>`.

* **Responsabilità e invarianti:** gestisce l'identità del progetto LaTeX, la risoluzione del file radice e l'ordinamento dei sorgenti. Invarianti:

  * `Project::new` normalizza sempre `root` tramite `normalize_path`;

  * `risolvi_radice` applica la priorità: (1) `% !TeX root` risolto rispetto alla directory del file, (2) radice del progetto già aperto se il file non contiene `\documentclass` fuori dai commenti, (3) il file stesso;

  * `ordina_sorgenti` accetta solo `.tex` e `.bib`, deduplica e ordina per profondità crescente e percorso relativo case-insensitive.

* **Funzioni chiave:**

  * `impl Project`: `new(root: PathBuf) -> Self`, `dir(&self) -> &Path`, `contains(&self, file: &Path) -> bool`.

  * `pub fn contiene_documentclass(testo: &str) -> bool`: rileva `\documentclass` ignorando i commenti `%` non escapati.

  * `pub fn risolvi_radice(file: &Path, testo: &str, radice_corrente: Option<&Path>) -> PathBuf`: determina il file radice da compilare.

  * `pub fn is_project_source(p: &Path) -> bool` e `pub fn ordina_sorgenti(files: Vec<PathBuf>, dir: &Path) -> Vec<PathBuf>`: filtraggio e ordinamento dei file del pannello progetto.

* **Input / Output e impatto:** chiama `magic::parse_magic_comments` e `paths::{normalize_path, resolve_in}`; usato da `crates/app` per gestione progetto, albero file e avvio build.

## `settings.rs`

* **Contenuto e dati:**

  * `pub struct Settings`: `pub build: BuildSettings`, `pub build_options: BuildOptions`, `pub paths: ToolPaths`, `pub template: Option<PathBuf>`, `pub editor_theme: String`, `pub custom_themes: Vec<EditorTheme>`, `pub warn_theme_overwrite: bool`, `pub mostra_warning_sintassi: bool`.

  * `pub struct BuildSettings`: `pub default_profile: String`, `pub profiles: Vec<BuildProfile>`.

  * `pub struct ToolPaths`: `pub texlab: Option<PathBuf>`, `pub pdfium: Option<PathBuf>`, `pub synctex: Option<PathBuf>`, `pub ltex: Option<PathBuf>`.

  * Strutture di deserializzazione TOML: `pub struct SettingsFile`, `pub struct BuildFile`, `pub struct ProfileFile`.

  * `pub enum SettingsError`: `Parse(String)`.

* **Responsabilità e invarianti:** modella e stratifica le impostazioni senza eseguire I/O su disco, applicando la gerarchia di precedenza: (4) `Settings::builtin()` -> (3) configurazione globale -> (2) `telchar.toml` di progetto -> (1) magic comments (`risolvi_motore`). Invarianti:

  * parser tollerante: chiavi sconosciute sono ignorate e valori non validi generano avvisi senza fallire;

  * `valida()` garantisce che `default_profile` ed `editor_theme` puntino sempre a entità esistenti e che `max_cicli_compilazione >= 1`;

  * le funzioni `aggiorna_*_in_toml` manipolano una `toml::Table` preservando tutte le altre chiavi/sezioni esistenti nel file utente.

* **Funzioni chiave:**

  * `impl Settings`: `builtin() -> Self`, `profile(&self, nome: &str) -> Option<&BuildProfile>`, `profile_names(&self) -> Vec<String>`, `default_profile(&self) -> BuildProfile`, `register_custom_themes(&mut self, themes: Vec<EditorTheme>)`, `find_theme(&self, id: &str) -> Option<EditorTheme>`, `active_theme(&self) -> EditorTheme`, `available_themes(&self) -> Vec<EditorTheme>`, `apply(&mut self, file: SettingsFile, base: Option<&Path>) -> Vec<String>`, `valida(&mut self) -> Vec<String>`, `layered(...) -> (Settings, Vec<String>)`, `layered_with_themes(...) -> (Settings, Vec<String>)`.

  * `pub fn risolvi_motore(magic: &MagicComments, scelto: Engine) -> Engine`: applica l'override `% !TeX program`.

  * Helper di aggiornamento TOML: `aggiorna_tema_in_toml`, `aggiorna_avviso_sovrascrittura_tema_in_toml`, `aggiorna_mostra_warning_sintassi_in_toml`, `aggiorna_build_options_in_toml`.

* **Input / Output e impatto:** aggrega `build_options`, `profile`, `theme`, `paths`, `project`; invocato da `crates/app` (`settings_io.rs`) all'avvio, al cambio progetto e al salvataggio delle preferenze UI.

## `syntax.rs`

* **Contenuto e dati:**

  * `pub enum DocumentZone`: `Preamble`, `BodyText` (default), `Math`, `Comment`.

  * `pub struct CommandArgContext`: `pub command: String` (senza backslash), `pub arg_index: usize` (0-based, conta solo gli argomenti obbligatori `{...}`).

  * `pub struct SyntaxContext`: `pub zone: DocumentZone`, `pub active_env: Option<String>`, `pub inside_arg: Option<CommandArgContext>`.

* **Responsabilità e invarianti:** incapsula il contesto sintattico al cursore in tipi Rust puri disaccoppiati da `tree-sitter`. Invariante: `CommandArgContext::arg_index` conta esclusivamente gli argomenti obbligatori `{...}` (ignorando gli opzionali `[...]`), così `\cite[p.~3]{|}` ha `arg_index == 0`.

* **Funzioni chiave:**

  * `impl SyntaxContext`: `in_zone(zone: DocumentZone) -> Self`, `with_env(mut self, env: &str) -> Self`, `with_arg(mut self, command: &str, arg_index: usize) -> Self`.

* **Input / Output e impatto:** popolato da `telchar-syntax` tramite analisi del CST e consumato da `cwl::ranker` e dall'editor in `crates/app`.

## `theme.rs`

* **Contenuto e dati:**

  * Costante: `pub const THEME_SCHEMA_HEADER: &str = "# telchar-theme: v1"`.

  * `pub struct RgbColor`: `pub r: u8`, `pub g: u8`, `pub b: u8` (serializzato come `#RRGGBB`, deserializzato da hex o mappa `{ r, g, b }`).

  * `pub struct RgbaColor`: `pub r: u8`, `pub g: u8`, `pub b: u8`, `pub a: u8` (serializzato come `#RRGGBBAA`, deserializzato da hex o mappa `{ r, g, b, a }`).

  * `pub struct EditorSurfaceColors`: `pub background: RgbColor`, `pub foreground: RgbColor`, `pub selection: RgbaColor`, `pub gutter_foreground: RgbColor`, `pub border: RgbColor`.

  * `pub struct EditorSyntaxColors`: `pub math_delimiter: RgbColor`, `pub math_text: RgbColor`, `pub math_command: RgbColor`, `pub env_command: RgbColor`, `pub env_name: RgbColor`, `pub structure_command: RgbColor`, `pub command: RgbColor`, `pub line_break: RgbColor`, `pub special_char: RgbColor`, `pub braces: RgbColor`, `pub comment: RgbColor`.

  * `pub struct EditorTheme`: `pub id: String`, `pub name: String`, `pub surface: EditorSurfaceColors`, `pub syntax: EditorSyntaxColors` (`pub const DEFAULT_ID: &'static str = "texstudio-classic"`).

* **Responsabilità e invarianti:** definisce il modello colore agnostico per superfici dell'editor e token sintattici LaTeX, oltre ai 3 temi predefiniti compilati (`texstudio-classic`, `texstudio-dark`, `telchar-slate`). Invariante: la serializzazione nativa TOML antepone sempre `THEME_SCHEMA_HEADER`.

* **Funzioni chiave:**

  * `impl RgbColor`: `new`, `from_hex_u32`, `from_hex_str`, `to_hex_string`, `perceived_luminance`.

  * `impl RgbaColor`: `new`, `from_hex_str`, `to_hex_string`.

  * `impl EditorTheme`: `texstudio_classic()`, `texstudio_dark()`, `telchar_slate()`, `builtin_themes() -> Vec<EditorTheme>`, `default_theme() -> Self`, `builtin_by_id(id: &str) -> Option<Self>`, `to_native_toml(&self) -> Result<String, String>`, `from_native_toml(testo: &str) -> Result<Self, String>`.

* **Input / Output e impatto:** usato da `settings.rs`, `theme_import.rs` e dall'highlighter/UI dell'editor in `crates/app`.

## `theme_import.rs`

* **Contenuto e dati:**

  * `pub enum ThemeImportKind`: `DirectCompatible`, `Converted`.

  * `pub struct ImportedTheme`: `pub theme: EditorTheme`, `pub canonical_toml: String`, `pub kind: ThemeImportKind`.

  * `pub enum ThemeImportError`: `EmptyInput`, `IncompatibleSchema(String)`, `ConversionFailed(String)`, `SerializationFailed(String)`.

* **Responsabilità e invarianti:** valida i temi nativi Telchar (`# telchar-theme: v1`) e converte una tantum temi esterni nel formato canonico TOML v1 senza dipendenze esterne per il JSON. Supporta in cascata: (1) tema TOML nativo con header, (2) tema TOML standalone senza header, (3) tabella singola `[theme]`, (4) array `[[theme]]` stile `telchar.toml`, (5) temi colore VS Code `.json`/`.jsonc` tramite parser JSON/JSONC interno con gestione commenti `//`/`/* */` e coppie surrogate UTF-16.

* **Funzioni chiave:**

  * `pub fn slugify_theme_id(raw: &str) -> String`: genera un identificativo kebab-case ASCII valido (fallback `"imported-theme"`).

  * `pub fn has_compatible_header(raw: &str) -> bool`: verifica la presenza di `THEME_SCHEMA_HEADER` sulla prima riga non vuota (ignorando BOM UTF-8).

  * `pub fn import_all_and_normalize(raw_content: &str, fallback_stem: &str) -> Result<Vec<ImportedTheme>, ThemeImportError>`: estrae, normalizza metadati e serializza uno o più temi.

  * `pub fn import_and_normalize(raw_content: &str, fallback_stem: &str) -> Result<ImportedTheme, ThemeImportError>`: variante a singolo tema.

* **Input / Output e impatto:** dipende da `theme.rs` e `settings::SettingsFile`; utilizzato da `crates/app` nella finestra di importazione/esportazione temi per produrre file `.toml` canonici da salvare in `<config_dir>/themes/`.
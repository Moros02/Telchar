La cartella `crates/syntax/src` implementa il sottosistema di analisi sintattica e lessicale LaTeX di Telchar, incapsulando completamente i tipi C/FFI di `tree-sitter` ed esponendo esclusivamente strutture Rust pure e `Send` compatibili con `telchar-core` e la GUI `iced`. Il punto di ingresso `lib.rs` gestisce l'albero sintattico incrementale `SyntaxTree` mantenendo sincronizzata una copia del buffer sorgente, mentre delega a `lexical.rs` il calcolo deterministico del contesto al cursore (`SyntaxContext`, immune dai nodi `ERROR` durante la digitazione), a `extractors.rs` (supportato da `context.rs`) l'estrazione strutturale dal CST poi fusa con i fallback lessicali, e a `highlight.rs` la tokenizzazione riga-per-riga per lo syntax highlighting.

## `lib.rs`
*(allegato come `lib_6.rs`)*
- **Contenuto e dati:**
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub struct TextPosition { pub row: usize, pub column: usize }` (coordinate 0-based in byte).
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub struct TextEdit { pub start_byte: usize, pub old_end_byte: usize, pub new_end_byte: usize, pub start_position: TextPosition, pub old_end_position: TextPosition, pub new_end_position: TextPosition }`.
  - `pub struct SyntaxTree` (incapsula `parser: Parser`, `tree: Option<Tree>` e `source: String`; implementa `Send`).
  - `enum LineChunk { Static(&'static [u8]), Owned(Vec<u8>) }`: wrapper interno `AsRef<[u8]>` per passare i byte delle righe alla callback `FnMut` di `tree-sitter` senza riferimenti pendenti.
  - Re-export pubblici: `SyntaxError`, `HighlightLineState`, `SyntaxTokenKind`, `TokenSpan`, e da `telchar-core` i tipi `CommandArgContext`, `DocumentZone`, `SyntaxContext`.
- **Responsabilità e invarianti:**
  - Possiede il parser `tree-sitter-latex`, l'albero CST corrente e una copia `source: String` sempre allineata al contenuto del buffer editor.
  - Invarianti: nessun tipo FFI di `tree-sitter` attraversa l'API pubblica; tutte le posizioni e gli intervalli sono 0-based in byte UTF-8; in `apply_edit_and_reparse` la chiamata `existing_tree.edit(...)` precede sempre `parse_with_options`, e se le coordinate dell'edit risultano disallineate scatta un fallback di ricostruzione completa di `self.source` dalle righe; gli estrattori (`extract_packages`, `extract_inputs`, `extract_classes`, `extract_labels`) uniscono sempre i risultati del CST con quelli dell'analisi lessicale (`unisci`) preservando l'ordine senza duplicati.
- **Funzioni chiave:**
  - `pub fn context_in_text(source: &str, byte_offset: usize) -> SyntaxContext`: calcola il contesto al cursore senza allocare o aggiornare un `SyntaxTree`.
  - `pub fn new() -> Result<Self, SyntaxError>`: inizializza `SyntaxTree` caricando la grammatica `tree_sitter_latex::LANGUAGE`.
  - `pub fn parse_lines<F, S>(&mut self, line_count: usize, get_line: F) -> Result<(), SyntaxError>`: ricostruisce da zero CST e `self.source` leggendo le righe su richiesta tramite callback (sintetizzando `\n` tra le righe).
  - `pub fn apply_edit_and_reparse<F, S>(&mut self, edit: &TextEdit, line_count: usize, get_line: F) -> Result<(), SyntaxError>`: applica una modifica incrementale al CST e aggiorna `self.source` leggendo solo le righe coinvolte.
  - `pub fn parse_str(&mut self, source: &str) -> Result<(), SyntaxError>`: helper che splitta su `\n` e invoca `parse_lines`.
  - `pub fn context_at(&self, byte_offset: usize) -> SyntaxContext`: delega a `lexical::analyze(&self.source, byte_offset)`.
  - `pub fn extract_packages(&self) -> Vec<String>`, `pub fn extract_inputs(&self) -> Vec<String>`, `pub fn extract_classes(&self) -> Vec<String>`, `pub fn extract_labels(&self) -> Vec<String>`: estraggono rispettivamente pacchetti, file inclusi, classi e label fondendo CST e scansione lessicale.
- **Input / Output e impatto:**
  - Riceve testi o callback di righe e `TextEdit` dal crate `app`/editor; chiama `lexical`, `extractors` ed `error`; espone `SyntaxTree`, `highlight` e `lexical` ai consumatori esterni (editor GUI e completamento). Qualsiasi modifica alle firme di `TextEdit`, `TextPosition` o dei metodi di `SyntaxTree` impatta direttamente lo stato dell'editor in `crates/app`.

## `lexical.rs`
- **Contenuto e dati:**
  - `enum Delim { Nessuno, Inline, Display, Parentesi, Quadre }`: stato interno dei delimitatori matematici (`$`, `$$`, `\(`, `\[`).
  - `struct Scansione { env_stack: Vec<String>, math: Delim, in_commento: bool, begin_document: Option<usize>, ha_documentclass: bool }`.
  - Tipi di output da `telchar-core`: `SyntaxContext`, `DocumentZone`, `CommandArgContext`.
- **Responsabilità e invarianti:**
  - Sostituisce il CST per il calcolo deterministico del contesto sintattico al cursore, evitando il degrado in nodi `ERROR` durante la digitazione di comandi incompleti (es. `\begin{ca`).
  - Invarianti: tutti gli offset sono 0-based in byte UTF-8 (in `analyze` l'offset viene sempre riportato al confine di carattere UTF-8 precedente con `is_char_boundary`); un `\begin{x}` o `\end{x}` altera `env_stack` solo se la `}` di chiusura cade entro `limit`; una riga vuota azzera i delimitatori matematici `$`/`$$`; `argomento_aperto` opera esclusivamente sul paragrafo corrente depurato dai commenti `%` e restituisce l'argomento obbligatorio `{...}` più interno (ignorando quelli opzionali `[...]`).
- **Funzioni chiave:**
  - `pub fn is_math_environment(name: &str) -> bool`: riconosce gli ambienti matematici standard e `amsmath` (ignorando l'eventuale `*` finale).
  - `pub fn analyze(source: &str, byte_offset: usize) -> SyntaxContext`: determina `zone` (`Comment`, `Math`, `Preamble`, `BodyText`), `active_env` e `inside_arg` all'offset specificato.
  - `pub fn packages(source: &str) -> Vec<String>`, `pub fn classes(source: &str) -> Vec<String>`, `pub fn inputs(source: &str) -> Vec<String>`, `pub fn labels(source: &str) -> Vec<String>`: estrattori lessicali puri (immuni ai commenti `%`) usati come integrazione agli estrattori CST.
- **Input / Output e impatto:**
  - Riceve `&str` (e `byte_offset`) da `lib.rs` (e `is_math_environment` è usato anche da `highlight.rs`); produce `SyntaxContext` e liste deduplicate di stringhe. Modifiche alla lista di ambienti matematici o alle regole di scansione influenzano sia l'autocompletamento contestuale sia lo syntax highlighting.

## `highlight.rs`
- **Contenuto e dati:**
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)] pub enum SyntaxTokenKind`: `Text`, `MathText`, `MathDelimiter`, `MathCommand`, `EnvCommand`, `EnvName`, `StructureCommand`, `Command`, `LineBreak`, `SpecialChar`, `Braces`, `Comment`.
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub struct TokenSpan { pub range: Range<usize>, pub kind: SyntaxTokenKind }`.
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)] pub struct HighlightLineState { math_delim: MathDelimiterState, math_env_depth: usize }`.
  - `enum MathDelimiterState { None, InlineDollar, DisplayDollar, Paren, Bracket }`.
- **Responsabilità e invarianti:**
  - Esegue la tokenizzazione lessicale incrementale riga-per-riga per l'evidenziazione sintattica dell'editor, propagando lo stato matematico tra righe consecutive tramite `HighlightLineState`.
  - Invarianti: gli intervalli `TokenSpan.range` sono espressi in byte UTF-8 all'interno della singola riga, sono contigui, non sovrapposti e coprono l'intera lunghezza `0..line.len()` (fondendo span adiacenti dello stesso `SyntaxTokenKind` tramite `push_span`); una riga vuota o composta solo da spazi azzera `math_delim` (fine paragrafo TeX) ma preserva `math_env_depth`; i comandi escapati (es. `\$`, `\%`) producono `SpecialChar` senza alterare lo stato matematico né avviare commenti.
- **Funzioni chiave:**
  - `pub fn tokenize_line(line: &str, state: &mut HighlightLineState) -> Vec<TokenSpan>`: tokenizza una singola riga in `Vec<TokenSpan>` e muta `state` per la riga successiva.
  - `pub fn is_math(&self) -> bool` (su `HighlightLineState`): indica se al punto corrente è attiva la modalità matematica per delimitatore o ambiente.
- **Input / Output e impatto:**
  - Riceve una singola riga `&str` e un riferimento mutabile a `HighlightLineState` dall'editor GUI; interroga `lexical::is_math_environment` quando incontra `\begin{...}` o `\end{...}`; produce `Vec<TokenSpan>`. Modifiche alle varianti di `SyntaxTokenKind` richiedono l'aggiornamento della mappatura colori/temi nella GUI (`crates/app`).

## `extractors.rs`
- **Contenuto e dati:**
  - Nessuna struct/enum pubblica; modulo interno (`pub(crate)`) che visita il CST `tree_sitter::Tree`.
- **Responsabilità e invarianti:**
  - Estrae dichiarazioni strutturali dal CST di `tree-sitter-latex` mantenendo l'ordine di apparizione ed evitando duplicati (`push_unique`).
  - Invarianti: gestisce sia i nodi tipizzati della grammatica (`package_include`, `class_include`, `label_definition`, `latex_include`, `generic_command`) sia i casi in cui dichiarazioni incomplete o ambienti aperti generino nodi `ERROR` (tracciando lo stato `expecting_*_group` sui figli); normalizza i percorsi di `\import`/`\subimport`/`\includefrom`/`\subincludefrom` concatenando i primi due gruppi graffa come `"{dir}/{file}"`.
- **Funzioni chiave:**
  - `pub(crate) fn extract_packages_from_tree(tree: &Tree, source: &str) -> Vec<String>`: estrae gli elementi separati da virgola in `\usepackage`, `\RequirePackage`, `\RequirePackageWithOptions`.
  - `pub(crate) fn extract_classes_from_tree(tree: &Tree, source: &str) -> Vec<String>`: estrae le classi in `\documentclass`, `\LoadClass`, `\LoadClassWithOptions`.
  - `pub(crate) fn extract_labels_from_tree(tree: &Tree, source: &str) -> Vec<String>`: estrae le chiavi dichiarate in `\label{...}`.
  - `pub(crate) fn extract_inputs_from_tree(tree: &Tree, source: &str) -> Vec<String>`: estrae i percorsi da `\input`, `\include`, `\subfile`, `\InputIfFileExists` e famiglia `\import`.
- **Input / Output e impatto:**
  - Riceve `&tree_sitter::Tree` e `&str` da `SyntaxTree` in `lib.rs`; utilizza le utility di ispezione nodi di `context.rs`; restituisce `Vec<String>` che `lib.rs` fonde con i risultati di `lexical.rs`.

## `context.rs`
- **Contenuto e dati:**
  - Nessuna struct/enum; raccolta di helper `pub(crate)` per l'ispezione dei nodi `tree_sitter::Node`.
- **Responsabilità e invarianti:**
  - Isola l'accesso ai nodi del CST di `tree-sitter-latex` per estrarre i nomi dei comandi LaTeX e il testo sottostante senza esporre `Node` fuori dal crate.
  - Invarianti: `extract_command_name` rimuove il backslash iniziale `\` e l'eventuale asterisco finale `*`, validando che i caratteri del nome siano esclusivamente alfabetici ASCII o `@`; `node_text` usa `source.get(node.start_byte()..node.end_byte())` evitando panico su slice fuori confine.
- **Funzioni chiave:**
  - `pub(crate) fn extract_command_name(node: Node<'_>, source: &str) -> Option<String>`: ricava il nome normalizzato di un comando da nodi `begin`, `end`, dal campo `"command"`, dal nodo stesso o dai figli `command_name`.
  - `pub(crate) fn is_curly_group_kind(kind: &str) -> bool`: verifica se il tipo di nodo CST inizia con `"curly_group"`.
  - `pub(crate) fn node_text<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str>`: estrae in sicurezza la slice `&str` corrispondente allo span del nodo.
- **Input / Output e impatto:**
  - Chiamato esclusivamente da `extractors.rs`; dipende da `tree_sitter::Node`. Eventuali aggiornamenti della grammatica `tree-sitter-latex` che cambiano i nomi dei nodi (`curly_group`, `command_name`, `begin`, `end`) vanno riflessi qui e in `extractors.rs`.

## `error.rs`
- **Contenuto e dati:**
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub enum SyntaxError`:
    - `LanguageInit(String)`
    - `ParseFailed`
    - `InvalidLineIndex { requested: usize, line_count: usize }`
  - Implementa `fmt::Display` e `std::error::Error`.
- **Responsabilità e invarianti:**
  - Definisce gli errori espliciti e confrontabili (`PartialEq`, `Eq`) del crate `telchar-syntax` senza propagare errori opachi delle librerie C sottostanti.
- **Funzioni chiave:**
  - Implementazioni standard di `fmt::Display` e `std::error::Error` per `SyntaxError`.
- **Input / Output e impatto:**
  - Emesso dai metodi di `SyntaxTree` in `lib.rs` (`new`, `parse_lines`, `apply_edit_and_reparse`, `parse_str`) e riesportato pubblicamente da `lib.rs`.
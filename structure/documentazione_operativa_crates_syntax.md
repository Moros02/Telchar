La cartella `crates/syntax` definisce il manifest e lo script di build del crate `telchar-syntax`, responsabile del parsing incrementale LaTeX basato su `tree-sitter`. In fase di compilazione `Cargo.toml` attiva `build.rs` prima della compilazione dei sorgenti Rust in `src/`, assicurando che i simboli C/C++ dello scanner esterno `tree-sitter-latex` siano presenti e linkabili nel binario finale.

## `Cargo.toml`
- **Contenuto e dati:**
  - `[package]`: `name = "telchar-syntax"`, `version.workspace = true`, `edition.workspace = true`.
  - `[dependencies]`: `telchar-core = { path = "../core" }`, `tree-sitter = "0.25"`, `tree-sitter-latex = "0.1"`.
  - `[build-dependencies]`: `cc = "1"`.
- **Responsabilità e invarianti:**
  * Dichiara le dipendenze runtime e build-time del sottosistema sintattico.
  * Invarianti: non deve dipendere da crate GUI (`iced`) o dagli altri crate di backend (`telchar-build`, `telchar-lsp`, `telchar-pdf`, `telchar-synctex`), comunicando con il resto del workspace solo tramite `telchar-core`; la dipendenza `cc` è vincolata a `build.rs` per la compilazione statica dello scanner C/C++.
- **Funzioni chiave:**
  * File dichiarativo Cargo (nessuna funzione Rust).
- **Input / Output e impatto:**
  * Letto da Cargo per risolvere il grafo delle dipendenze ed eseguire `build.rs`; produce i flag di compilazione e linking per `telchar-syntax`. L'aggiornamento di versione di `tree-sitter-latex` richiede la verifica di compatibilità dello scanner esterno in `build.rs`.

## `build.rs`
- **Contenuto e dati:**
  * Costanti/target C: libreria statica compilata `"tree_sitter_latex_scanner"`; file generato opzionale `$OUT_DIR/tree_sitter_latex_scanner_fallback.c`; 5 simboli ABI C (`tree_sitter_latex_external_scanner_create`, `tree_sitter_latex_external_scanner_destroy`, `tree_sitter_latex_external_scanner_scan`, `tree_sitter_latex_external_scanner_serialize`, `tree_sitter_latex_external_scanner_deserialize`).
- **Responsabilità e invarianti:**
  * Risolve il difetto di pacchettizzazione di `tree-sitter-latex 0.1.0` su crates.io, che omette `src/scanner.c` causando errori di linker (`undefined reference` ai simboli dello scanner esterno).
  * Invarianti: l'archivio statico `"tree_sitter_latex_scanner"` deve essere sempre compilato e linkato con i 5 entry-point ABI esatti; se `scanner.c` o `scanner.cc`/`.cpp` è reperibile nella build dir della dipendenza `tree-sitter-latex-*` viene compilato direttamente, altrimenti viene sintetizzato uno stub C no-op (dove `scan` restituisce `false` e `create` restituisce `NULL`) che lascia il parsing funzionante senza panico, demandando il fallback completo a `src/lexical.rs`.
- **Funzioni chiave:**
  * `fn main()`: emette `cargo:rerun-if-changed`, tenta di compilare lo scanner reale trovato da `locate_tree_sitter_latex_src()` tramite `cc::Build`, oppure genera e compila `tree_sitter_latex_scanner_fallback.c` in `OUT_DIR`.
  * `fn locate_tree_sitter_latex_src() -> Option<PathBuf>`: ispeziona `OUT_DIR/../../tree-sitter-latex-*/output` leggendo le direttive `cargo:rerun-if-changed=.../parser.c` per risalire alla cartella sorgente della grammatica.
- **Input / Output e impatto:**
  * Legge la variabile d'ambiente `OUT_DIR` e i metadati di build di Cargo; invoca il compilatore C/C++ tramite il crate `cc` e istruisce `rustc` al linking statico di `libtree_sitter_latex_scanner.a`. Se cambiano gli entry-point dello scanner o viene rimosso lo stub, `src/lib.rs` (e i fallback in `src/lexical.rs`) devono restare allineati al comportamento senza scanner esterno.
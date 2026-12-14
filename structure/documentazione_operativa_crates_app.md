La cartella `crates/app` costituisce il crate binario principale `telchar`, punto di convergenza e composizione dell'intera applicazione desktop. `Cargo.toml` aggrega le crate interne di dominio (`telchar-core`, `telchar-build`, `telchar-pdf`, `telchar-synctex`, `telchar-lsp`, `telchar-syntax`) con lo stack GUI/asincrono (`iced`, `tokio`, `notify`, `rfd`), mentre `build.rs` garantisce il deployment della libreria nativa `pdfium.dll` accanto all'eseguibile compilato e la sottocartella `assets/` fornisce i dizionari di completamento `.cwl`/`.tcwl`.

## `Cargo.toml`
- **Contenuto e dati:**
  - `[package]`: `name = "telchar"`, `version.workspace = true`, `edition.workspace = true`.
  - `[dependencies]`: crate interne (`telchar-core`, `telchar-build`, `telchar-pdf`, `telchar-synctex`, `telchar-lsp`, `telchar-syntax` via path `../...`) e dipendenze esterne (`iced` v0.13 con feature `["tokio", "highlighter", "image", "lazy", "advanced"]`, `tokio` con `["fs", "rt-multi-thread", "time", "sync", "process", "io-util"]`, `notify` v6, `rfd` v0.15 senza default-features con `["xdg-portal", "tokio"]`, `toml` v1.2.3).
- **Responsabilità e invarianti:** definisce il grafo delle dipendenze del binario eseguibile e configura i backend runtime. Invariante: `rfd` deve usare `xdg-portal` + `tokio` (disabilitando `async-std`) per condividere l'unico runtime `tokio` già inizializzato da `iced` su Linux senza duplicare executor.
- **Funzioni chiave:** manifesto dichiarativo Cargo (nessuna funzione Rust).
- **Input / Output e impatto:** governa la compilazione dell'intero workspace verso il binario `telchar`; l'aggiunta di nuove crate interne o feature GUI richiede l'aggiornamento di questo file.

## `build.rs`
*(allegato come `build_2.rs`)*
- **Contenuto e dati:**
  - Variabili d'ambiente Cargo lette a compile-time: `CARGO_MANIFEST_DIR`, `OUT_DIR`.
  - Percorsi candidati per `pdfium.dll`: `<CARGO_MANIFEST_DIR>/../../pdfium.dll` (root del workspace) e `<CARGO_MANIFEST_DIR>/pdfium.dll` (root del crate).
- **Responsabilità e invarianti:** assicura l'invariante operativa **I10** copiando `pdfium.dll` nella directory di output del profilo (`target/<profilo>`, risalendo di 3 livelli con `out.ancestors().nth(3)` da `OUT_DIR`), così che l'eseguibile trovi la DLL nativa al doppio clic fuori da `cargo run`. Se la DLL manca o la copia fallisce, emette un `cargo:warning=...` senza interrompere la build.
- **Funzioni chiave:**
  - `fn main()`: registra i trigger `cargo:rerun-if-changed` su `build.rs` e sui percorsi candidati, individua il primo `pdfium.dll` esistente e lo copia in `target/<profilo>/pdfium.dll`.
- **Input / Output e impatto:** legge `pdfium.dll` dal filesystem del repository e scrive in `target/<profilo>/pdfium.dll`; impatta direttamente il caricamento dinamico del renderer in `telchar-pdf` a runtime.

## Sottocartella `assets/`
La sottocartella `crates/app/assets` raccoglie i dizionari statici di autocompletamento LaTeX in formato `.cwl` (compatibile TeXstudio) e `.tcwl` (formato esteso nativo Telchar con metadati/punteggi). Tali file costituiscono la base di conoscenza predefinita per i comandi e gli ambienti LaTeX: vengono incorporati nel binario o caricati come sorgente iniziale per popolare e sincronizzare la directory di configurazione utente `user_cwl`, alimentando il motore di completamento in `crates/app/src/editor/cwl` e `telchar-core`.
La cartella `crates/core` costituisce la radice del crate fondazionale `telchar-core`, che definisce il modello dati condiviso e privo di dipendenze dalla GUI o da runtime asincroni. Il manifesto `Cargo.toml` vincola rigorosamente il perimetro delle dipendenze esterne alla sola serializzazione (`serde` e `toml`), delegando l'intera logica di dominio alle sottocartelle `src/` e `src/cwl/`.

## `Cargo.toml`

*(allegato come `Cargo_2.toml`)*

* **Contenuto e dati:**
  * `[package]`: `name = "telchar-core"`, `version.workspace = true`, `edition.workspace = true`.
  * `[dependencies]`: `serde = { version = "1", features = ["derive"] }`, `toml = "0.8"`.

* **Responsabilità e invarianti:** definisce il manifesto del crate `telchar-core` e impone il vincolo architetturale di isolamento totale da toolkit GUI (`iced`), runtime asincroni (`tokio`) o librerie di sistema operativo: sono ammesse esclusivamente `serde` e `toml` per serializzare/deserializzare impostazioni, opzioni di compilazione e temi.

* **Funzioni chiave:** manifesto dichiarativo Cargo (nessuna funzione Rust).

* **Input / Output e impatto:** governa la compilazione della libreria `telchar-core` importata da tutte le altre crate del workspace (`telchar-build`, `telchar-lsp`, `telchar-pdf`, `telchar-synctex`, `telchar-syntax` e `telchar`); qualsiasi aggiunta di dipendenze qui si propaga all'intero grafo di build.
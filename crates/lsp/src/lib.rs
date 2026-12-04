//! Client LSP generico (oggi: texlab). Nessuna dipendenza da GUI, `iced` o dagli altri crate
//! di backend: si parla solo con i tipi di `telchar-core`.
//!
//! Convenzioni (CONTRACTS.md §1): righe 1-based nei tipi di `core`, righe 0-based e colonne in
//! byte nelle richieste (`Position`). La conversione in UTF-16 e' interna (`encoding`).
//!
//! Il client gira su un runtime tokio dedicato: `LspClient::spawn` si puo' chiamare da qualsiasi
//! thread, anche prima che parta il runtime della GUI.

pub mod client;
pub mod encoding;
pub mod parse;
pub mod process;
pub mod session;
pub mod transport;
pub mod uri;

use std::path::PathBuf;
use std::sync::OnceLock;
use telchar_core::{CompletionCandidate, Diagnostic, OutlineSymbol, SourceLocation};
use tokio::sync::mpsc;

const CAPIENZA_EVENTI: usize = 64;

/// Ricevitore degli eventi del client.
pub type EventReceiver = mpsc::Receiver<LspEvent>;

/// Come trovare e lanciare un language server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspServerSpec {
    /// Nome mostrato all'utente.
    pub name: String,
    /// Nome del programma senza estensione (`texlab`): si cerca accanto all'eseguibile
    /// (invariante I10) e poi nel `PATH`.
    pub program: String,
    pub args: Vec<String>,
}

impl LspServerSpec {
    pub fn texlab() -> Self {
        Self {
            name: "texlab".to_string(),
            program: "texlab".to_string(),
            args: Vec::new(),
        }
    }
}

/// Posizione nel documento: riga 0-based, colonna 0-based in byte nella riga.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextChange {
    /// `None` = sostituzione dell'intero documento (sync completa).
    pub range: Option<Range>,
    pub text: String,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum LspRequest {
    /// La prima `DidOpen` avvia l'handshake `initialize` con `rootUri` = cartella del documento
    /// (o il `workspace` passato a `spawn`).
    DidOpen {
        path: PathBuf,
        text: String,
        version: i32,
    },
    DidChange {
        path: PathBuf,
        version: i32,
        changes: Vec<TextChange>,
    },
    DidSave {
        path: PathBuf,
    },
    DidClose {
        path: PathBuf,
    },
    Completion {
        req_id: u64,
        path: PathBuf,
        at: Position,
        /// `Some('\\')` o `Some('{')` se aperto da un carattere trigger; `None` se invocato
        /// a mano (Ctrl+Spazio) o durante la digitazione di un token esistente.
        trigger_char: Option<char>,
    },
    Definition {
        req_id: u64,
        path: PathBuf,
        at: Position,
    },
    DocumentSymbols {
        req_id: u64,
        path: PathBuf,
    },
    Shutdown,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum LspEvent {
    /// Handshake completato.
    Ready { server: String },
    /// Server non trovato o non avviabile: l'app continua senza LSP.
    Unavailable { reason: String },
    /// Diagnostiche live. `file` e' `None` (l'app lo ricava da `path`); `source` = `Lsp`.
    Diagnostics {
        path: PathBuf,
        diagnostics: Vec<Diagnostic>,
    },
    Symbols {
        req_id: u64,
        items: Vec<OutlineSymbol>,
    },
    Completion {
        req_id: u64,
        items: Vec<CompletionCandidate>,
    },
    Definition {
        req_id: u64,
        targets: Vec<SourceLocation>,
    },
    /// Il server e' terminato. `restart` = e' caduto (non l'abbiamo chiuso noi).
    ServerExited { server: String, restart: bool },
}

/// Maniglia verso il server. Rilasciarla chiude il server.
pub struct LspClient {
    tx: mpsc::UnboundedSender<LspRequest>,
}

impl LspClient {
    /// Avvia il task del client. Il server parte subito; l'handshake al primo `DidOpen`.
    pub fn spawn(spec: LspServerSpec, workspace: Option<PathBuf>) -> (LspClient, EventReceiver) {
        let (tx, rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::channel(CAPIENZA_EVENTI);
        runtime().spawn(session::run(spec, workspace, rx, ev_tx));
        (LspClient { tx }, ev_rx)
    }

    /// Mai bloccante; se il client e' terminato la richiesta si perde.
    pub fn send(&self, req: LspRequest) {
        let _ = self.tx.send(req);
    }
}

fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("telchar-lsp")
            .enable_all()
            .build()
            .expect("impossibile creare il runtime LSP")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_di_texlab() {
        let s = LspServerSpec::texlab();
        assert_eq!(s.name, "texlab");
        assert_eq!(s.program, "texlab");
        assert!(s.args.is_empty());
    }

    #[test]
    fn server_inesistente_emette_unavailable() {
        let spec = LspServerSpec {
            name: "finto".into(),
            program: "telchar_server_che_non_esiste_xyz".into(),
            args: Vec::new(),
        };
        let (_client, mut rx) = LspClient::spawn(spec, None);
        let evento = rx.blocking_recv();
        assert!(matches!(evento, Some(LspEvent::Unavailable { .. })));
    }
}

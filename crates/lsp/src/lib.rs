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

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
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
    /// Nome del programma, oppure percorso **assoluto** (da `Settings.paths`): in quel caso si
    /// usa direttamente, senza cercarlo accanto all'eseguibile o nel `PATH`.
    pub program: String,
    pub args: Vec<String>,
    /// Impostazioni inviate con `workspace/didChangeConfiguration` dopo l'handshake
    /// (`Value::Null` = nessuna).
    pub config: Value,
}

/// Lingua predefinita del correttore: `auto` = riconoscimento automatico di `ltex-ls`.
pub const LTEX_LINGUA_PREDEFINITA: &str = "auto";

fn programma_da(percorso: Option<&Path>, predefinito: &str) -> String {
    match percorso {
        Some(p) => p.to_string_lossy().into_owned(),
        None => predefinito.to_string(),
    }
}

/// texlab: `percorso` = valore di `Settings.paths.texlab` (o `None`).
pub fn texlab_spec(percorso: Option<&Path>) -> LspServerSpec {
    LspServerSpec {
        name: "texlab".to_string(),
        program: programma_da(percorso, "texlab"),
        args: Vec::new(),
        // [DA VERIFICARE] chiavi di configurazione di texlab; se sbagliate vengono ignorate.
        config: json!({ "texlab": { "chktex": { "onOpenAndSave": true, "onEdit": true } } }),
    }
}

/// ltex-ls (ortografia/grammatica). Parla LSP su stdio senza argomenti.
/// `lingua`: codice LTeX (`it`, `en-US`, ...) oppure `auto`. [DA VERIFICARE] la forma esatta di
/// `ltex.language` con una versione reale di ltex-ls.
pub fn ltex_spec(percorso: Option<&Path>, lingua: &str) -> LspServerSpec {
    LspServerSpec {
        name: "ltex-ls".to_string(),
        program: programma_da(percorso, "ltex-ls"),
        args: Vec::new(),
        config: json!({ "ltex": { "language": lingua } }),
    }
}

impl LspServerSpec {
    pub fn texlab() -> Self {
        texlab_spec(None)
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
        assert_eq!(s.config["texlab"]["chktex"]["onEdit"], true);
    }

    #[test]
    fn spec_di_texlab_con_percorso_configurato() {
        let s = texlab_spec(Some(Path::new("/opt/bin/texlab")));
        assert_eq!(s.name, "texlab");
        assert_eq!(s.program, "/opt/bin/texlab");
    }

    #[test]
    fn spec_di_ltex() {
        let s = ltex_spec(None, "it");
        assert_eq!(s.name, "ltex-ls");
        assert_eq!(s.program, "ltex-ls");
        assert_eq!(s.config["ltex"]["language"], "it");
        let s = ltex_spec(Some(Path::new("/x/ltex-ls")), LTEX_LINGUA_PREDEFINITA);
        assert_eq!(s.program, "/x/ltex-ls");
        assert_eq!(s.config["ltex"]["language"], "auto");
    }

    #[test]
    fn server_inesistente_emette_unavailable() {
        let spec = LspServerSpec {
            name: "finto".into(),
            program: "telchar_server_che_non_esiste_xyz".into(),
            args: Vec::new(),
            config: Value::Null,
        };
        let (_client, mut rx) = LspClient::spawn(spec, None);
        let evento = rx.blocking_recv();
        assert!(matches!(evento, Some(LspEvent::Unavailable { .. })));
    }
}

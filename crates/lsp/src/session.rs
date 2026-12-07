//! Sessione LSP: avvio del server, handshake `initialize`/`initialized`, sincronizzazione dei
//! documenti (`didOpen`/`didChange`/`didSave`/`didClose`) e richieste (`documentSymbol`,
//! `completion`, `definition`). Un solo task (`run`) possiede lo stato; le richieste che
//! attendono una risposta girano in task separati per non bloccare le notifiche.

use crate::client::{spawn_io, RpcClient, ServerNotification};
use crate::encoding::{apply_change, range_to_json, to_lsp_position};
use crate::parse::{
    parse_completion, parse_definition, parse_diagnostics, parse_document_symbols,
};
use crate::uri::{path_key, path_to_uri, uri_to_path};
use crate::{process, LspEvent, LspRequest, LspServerSpec, Position, TextChange};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

const TIMEOUT_INIT: Duration = Duration::from_secs(30);
const TIMEOUT_RICHIESTA: Duration = Duration::from_secs(10);
const TIMEOUT_SPEGNIMENTO: Duration = Duration::from_secs(3);

/// `CompletionContext` LSP: `triggerKind = 2` (TriggerCharacter) quando il completamento e'
/// aperto da `\\` o `{`, `triggerKind = 1` (Invoked) quando richiesto a mano o digitando.
pub fn completion_context_json(trigger_char: Option<char>) -> Value {
    match trigger_char {
        Some(ch) => json!({ "triggerKind": 2, "triggerCharacter": ch.to_string() }),
        None => json!({ "triggerKind": 1 }),
    }
}

/// Percorso assoluto configurato (da `Settings.paths`) -> usato cosi' com'e' se il file esiste;
/// altrimenti ricerca accanto all'eseguibile (invariante I10) e nel `PATH`.
pub fn risolvi_programma(
    programma: &str,
    exe_dir: Option<&Path>,
    path_var: Option<&OsStr>,
) -> Option<PathBuf> {
    let p = Path::new(programma);
    if p.is_absolute() {
        return p.is_file().then(|| p.to_path_buf());
    }
    process::find_program(programma, exe_dir, path_var)
}

/// `languageId` per `didOpen`.
pub fn language_id(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("bib") => "bibtex",
        _ => "latex",
    }
}

/// Parametri di `initialize`. `root` = cartella del progetto (se nota).
pub fn initialize_params(root: Option<&Path>, pid: u32) -> Value {
    let nome_root = root
        .and_then(|r| r.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    json!({
        "processId": pid,
        "clientInfo": { "name": "Telchar", "version": env!("CARGO_PKG_VERSION") },
        "rootUri": root.map(path_to_uri),
        "workspaceFolders": root.map(|r| vec![json!({ "uri": path_to_uri(r), "name": nome_root })]),
        "capabilities": {
            "general": { "positionEncodings": ["utf-16"] },
            "textDocument": {
                "synchronization": { "dynamicRegistration": false, "didSave": true },
                "completion": {
                    "completionItem": { "snippetSupport": false },
                    "contextSupport": true
                },
                "definition": { "linkSupport": true },
                "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
                "publishDiagnostics": { "relatedInformation": false }
            },
            "workspace": { "configuration": false, "workspaceFolders": true }
        }
    })
}

struct Doc {
    /// Percorso cosi' come l'ha aperto l'app: da qui si ricava sempre l'URI inviato al server.
    path: PathBuf,
    text: Arc<String>,
}

struct Session {
    client: RpcClient,
    server: String,
    workspace: Option<PathBuf>,
    /// Impostazioni da inviare dopo l'handshake (`Null` = nessuna).
    config: Value,
    inizializzata: bool,
    docs: HashMap<String, Doc>,
    ev_tx: mpsc::Sender<LspEvent>,
}

impl Session {
    fn new(
        client: RpcClient,
        server: String,
        workspace: Option<PathBuf>,
        config: Value,
        ev_tx: mpsc::Sender<LspEvent>,
    ) -> Self {
        Self {
            client,
            server,
            workspace,
            config,
            inizializzata: false,
            docs: HashMap::new(),
            ev_tx,
        }
    }

    async fn emetti(&self, evento: LspEvent) {
        let _ = self.ev_tx.send(evento).await;
    }

    /// Handshake al primo documento: `rootUri` = workspace dato o cartella del documento.
    /// I documenti aperti piu' tardi fuori dalla radice si aprono comunque come file singoli.
    async fn assicura_inizializzazione(&mut self, primo_documento: &Path) -> Result<(), String> {
        if self.inizializzata {
            return Ok(());
        }
        let root = self.workspace.clone().or_else(|| {
            primo_documento
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
        });
        let params = initialize_params(root.as_deref(), std::process::id());
        self.client
            .request("initialize", params, TIMEOUT_INIT)
            .await
            .map_err(|e| format!("initialize fallita: {e}"))?;
        self.client.notify("initialized", json!({}));
        if !self.config.is_null() {
            self.client.notify(
                "workspace/didChangeConfiguration",
                json!({ "settings": self.config.clone() }),
            );
        }
        self.inizializzata = true;
        self.emetti(LspEvent::Ready {
            server: self.server.clone(),
        })
        .await;
        Ok(())
    }

    async fn gestisci(&mut self, richiesta: LspRequest) -> Result<(), String> {
        match richiesta {
            LspRequest::DidOpen {
                path,
                text,
                version,
            } => {
                self.assicura_inizializzazione(&path).await?;
                self.did_open(path, text, version);
            }
            LspRequest::DidChange {
                path,
                version,
                changes,
            } => self.did_change(&path, version, changes),
            LspRequest::DidSave { path } => self.did_save(&path),
            LspRequest::DidClose { path } => self.did_close(&path),
            LspRequest::Completion {
                req_id,
                path,
                at,
                trigger_char,
            } => {
                self.richiedi_completamento(req_id, &path, at, trigger_char)
                    .await
            }
            LspRequest::Definition { req_id, path, at } => {
                self.richiedi_definizione(req_id, &path, at).await
            }
            LspRequest::DocumentSymbols { req_id, path } => {
                self.richiedi_simboli(req_id, &path).await
            }
            LspRequest::Shutdown => {}
        }
        Ok(())
    }

    fn did_open(&mut self, path: PathBuf, text: String, version: i32) {
        let uri = path_to_uri(&path);
        let lingua = language_id(&path);
        let testo = Arc::new(text);
        self.client.notify(
            "textDocument/didOpen",
            json!({ "textDocument": {
                "uri": uri,
                "languageId": lingua,
                "version": version,
                "text": testo.as_str(),
            } }),
        );
        self.docs.insert(path_key(&path), Doc { path, text: testo });
    }

    fn did_change(&mut self, path: &Path, version: i32, changes: Vec<TextChange>) {
        let Some(doc) = self.docs.get_mut(&path_key(path)) else {
            return;
        };
        let uri = path_to_uri(&doc.path);
        let mut testo: String = doc.text.as_str().to_string();
        let mut modifiche: Vec<Value> = Vec::new();
        for c in changes {
            match &c.range {
                None => {
                    modifiche.push(json!({ "text": c.text }));
                    testo = c.text;
                }
                Some(range) => {
                    // L'intervallo si riferisce al testo prima di questa modifica.
                    modifiche.push(json!({ "range": range_to_json(&testo, range), "text": c.text }));
                    testo = apply_change(&testo, range, &c.text);
                }
            }
        }
        doc.text = Arc::new(testo);
        self.client.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": modifiche,
            }),
        );
    }

    fn did_save(&mut self, path: &Path) {
        if let Some(doc) = self.docs.get(&path_key(path)) {
            self.client.notify(
                "textDocument/didSave",
                json!({ "textDocument": { "uri": path_to_uri(&doc.path) } }),
            );
        }
    }

    fn did_close(&mut self, path: &Path) {
        if let Some(doc) = self.docs.remove(&path_key(path)) {
            self.client.notify(
                "textDocument/didClose",
                json!({ "textDocument": { "uri": path_to_uri(&doc.path) } }),
            );
        }
    }

    async fn richiedi_simboli(&self, req_id: u64, path: &Path) {
        let Some(doc) = self.docs.get(&path_key(path)) else {
            self.emetti(LspEvent::Symbols {
                req_id,
                items: Vec::new(),
            })
            .await;
            return;
        };
        let uri = path_to_uri(&doc.path);
        let testo = doc.text.clone();
        let client = self.client.clone();
        let ev_tx = self.ev_tx.clone();
        tokio::spawn(async move {
            let params = json!({ "textDocument": { "uri": uri } });
            if let Ok(v) = client
                .request("textDocument/documentSymbol", params, TIMEOUT_RICHIESTA)
                .await
            {
                let items = parse_document_symbols(&v, &testo);
                let _ = ev_tx.send(LspEvent::Symbols { req_id, items }).await;
            }
        });
    }

    async fn richiedi_completamento(
        &self,
        req_id: u64,
        path: &Path,
        at: Position,
        trigger_char: Option<char>,
    ) {
        let Some(doc) = self.docs.get(&path_key(path)) else {
            self.emetti(LspEvent::Completion {
                req_id,
                items: Vec::new(),
            })
            .await;
            return;
        };
        let uri = path_to_uri(&doc.path);
        let testo = doc.text.clone();
        let pos = to_lsp_position(&testo, at.line, at.column);
        let client = self.client.clone();
        let ev_tx = self.ev_tx.clone();
        let contesto = completion_context_json(trigger_char);
        tokio::spawn(async move {
            let params = json!({
                "textDocument": { "uri": uri },
                "position": pos.to_json(),
                "context": contesto,
            });
            if let Ok(v) = client
                .request("textDocument/completion", params, TIMEOUT_RICHIESTA)
                .await
            {
                let items = parse_completion(&v, Some(testo.as_str()));
                let _ = ev_tx.send(LspEvent::Completion { req_id, items }).await;
            }
        });
    }

    async fn richiedi_definizione(&self, req_id: u64, path: &Path, at: Position) {
        let Some(doc) = self.docs.get(&path_key(path)) else {
            self.emetti(LspEvent::Definition {
                req_id,
                targets: Vec::new(),
            })
            .await;
            return;
        };
        let uri = path_to_uri(&doc.path);
        let pos = to_lsp_position(&doc.text, at.line, at.column);
        let client = self.client.clone();
        let ev_tx = self.ev_tx.clone();
        tokio::spawn(async move {
            let params = json!({
                "textDocument": { "uri": uri },
                "position": pos.to_json(),
            });
            let targets = match client
                .request("textDocument/definition", params, TIMEOUT_RICHIESTA)
                .await
            {
                Ok(v) => parse_definition(&v),
                Err(_) => Vec::new(),
            };
            let _ = ev_tx.send(LspEvent::Definition { req_id, targets }).await;
        });
    }

    async fn su_notifica(&mut self, n: ServerNotification) {
        if n.method != "textDocument/publishDiagnostics" {
            return;
        }
        let Some(path) = n
            .params
            .get("uri")
            .and_then(Value::as_str)
            .and_then(uri_to_path)
        else {
            return;
        };
        let (path, testo) = match self.docs.get(&path_key(&path)) {
            Some(doc) => (doc.path.clone(), Some(doc.text.clone())),
            None => (path, None),
        };
        let diagnostics = parse_diagnostics(&n.params, testo.as_ref().map(|t| t.as_str()));
        self.emetti(LspEvent::Diagnostics { path, diagnostics }).await;
    }

    async fn spegni(&self) {
        if self.inizializzata {
            let _ = self
                .client
                .request("shutdown", Value::Null, TIMEOUT_SPEGNIMENTO)
                .await;
            self.client.notify("exit", Value::Null);
        }
    }
}

enum Esito {
    ClienteRilasciato,
    Spento,
    Caduto,
    Fatale(String),
}

/// Smista richieste dell'app e notifiche del server finche' una delle due fonti si chiude.
async fn ciclo(
    sessione: &mut Session,
    req_rx: &mut mpsc::UnboundedReceiver<LspRequest>,
    notif_rx: &mut mpsc::UnboundedReceiver<ServerNotification>,
) -> Esito {
    loop {
        tokio::select! {
            richiesta = req_rx.recv() => {
                let Some(richiesta) = richiesta else {
                    return Esito::ClienteRilasciato;
                };
                if matches!(richiesta, LspRequest::Shutdown) {
                    sessione.spegni().await;
                    return Esito::Spento;
                }
                if let Err(motivo) = sessione.gestisci(richiesta).await {
                    return Esito::Fatale(motivo);
                }
            }
            notifica = notif_rx.recv() => {
                match notifica {
                    Some(n) => sessione.su_notifica(n).await,
                    None => return Esito::Caduto,
                }
            }
        }
    }
}

/// Task principale del client: avvia il server e smista richieste dell'app e notifiche del server.
pub(crate) async fn run(
    spec: LspServerSpec,
    workspace: Option<PathBuf>,
    mut req_rx: mpsc::UnboundedReceiver<LspRequest>,
    ev_tx: mpsc::Sender<LspEvent>,
) {
    let non_disponibile = |motivo: String| LspEvent::Unavailable { reason: motivo };

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let Some(programma) = risolvi_programma(
        &spec.program,
        exe_dir.as_deref(),
        std::env::var_os("PATH").as_deref(),
    ) else {
        let _ = ev_tx
            .send(non_disponibile(format!(
                "{} non trovato accanto all'eseguibile né nel PATH",
                process::executable_name(&spec.program)
            )))
            .await;
        return;
    };

    let mut figlio = match process::spawn(&programma, &spec.args) {
        Ok(c) => c,
        Err(e) => {
            let _ = ev_tx
                .send(non_disponibile(format!(
                    "impossibile avviare {}: {e}",
                    programma.display()
                )))
                .await;
            return;
        }
    };
    let (Some(stdin), Some(stdout)) = (figlio.stdin.take(), figlio.stdout.take()) else {
        let _ = ev_tx
            .send(non_disponibile("pipe del server non disponibili".to_string()))
            .await;
        return;
    };

    let (notif_tx, mut notif_rx) = mpsc::unbounded_channel::<ServerNotification>();
    let client = spawn_io(stdin, stdout, notif_tx);
    let mut sessione = Session::new(
        client,
        spec.name.clone(),
        workspace,
        spec.config.clone(),
        ev_tx.clone(),
    );

    let esito = ciclo(&mut sessione, &mut req_rx, &mut notif_rx).await;

    match esito {
        Esito::ClienteRilasciato => {}
        Esito::Spento => {
            let _ = ev_tx
                .send(LspEvent::ServerExited {
                    server: spec.name.clone(),
                    restart: false,
                })
                .await;
        }
        Esito::Caduto => {
            let _ = ev_tx
                .send(LspEvent::ServerExited {
                    server: spec.name.clone(),
                    restart: true,
                })
                .await;
        }
        Esito::Fatale(motivo) => {
            let _ = ev_tx.send(non_disponibile(motivo)).await;
        }
    }
    // `figlio` esce di scope qui: `kill_on_drop` termina il server.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lingua_dal_tipo_di_file() {
        assert_eq!(language_id(Path::new("a.tex")), "latex");
        assert_eq!(language_id(Path::new("a.sty")), "latex");
        assert_eq!(language_id(Path::new("refs.BIB")), "bibtex");
        assert_eq!(language_id(Path::new("senza_estensione")), "latex");
    }

    #[test]
    fn parametri_initialize_con_radice() {
        let p = initialize_params(Some(Path::new("/tmp/tesi")), 42);
        assert_eq!(p["processId"], 42);
        assert_eq!(p["rootUri"], "file:///tmp/tesi");
        assert_eq!(p["workspaceFolders"][0]["name"], "tesi");
        assert_eq!(p["workspaceFolders"][0]["uri"], "file:///tmp/tesi");
        assert_eq!(p["capabilities"]["general"]["positionEncodings"][0], "utf-16");
        assert_eq!(
            p["capabilities"]["textDocument"]["documentSymbol"]["hierarchicalDocumentSymbolSupport"],
            true
        );
        assert_eq!(
            p["capabilities"]["textDocument"]["completion"]["completionItem"]["snippetSupport"],
            false
        );
    }

    #[test]
    fn contesto_di_completamento() {
        assert_eq!(completion_context_json(None)["triggerKind"], 1);
        let c = completion_context_json(Some('\\'));
        assert_eq!(c["triggerKind"], 2);
        assert_eq!(c["triggerCharacter"], "\\");
    }

    #[test]
    fn programma_assoluto_inesistente_non_si_cerca_nel_path() {
        let p = std::env::temp_dir().join("telchar_ltex_inesistente_xyz");
        assert_eq!(
            risolvi_programma(&p.to_string_lossy(), None, std::env::var_os("PATH").as_deref()),
            None
        );
    }

    #[test]
    fn programma_assoluto_esistente_si_usa_direttamente() {
        let p = std::env::temp_dir().join("telchar_programma_finto_test");
        std::fs::write(&p, b"").unwrap();
        let r = risolvi_programma(&p.to_string_lossy(), None, None);
        let _ = std::fs::remove_file(&p);
        assert_eq!(r, Some(p));
    }

    #[test]
    fn parametri_initialize_senza_radice() {
        let p = initialize_params(None, 1);
        assert!(p["rootUri"].is_null());
        assert!(p["workspaceFolders"].is_null());
    }
}

//! Client JSON-RPC: correlazione richieste/risposte tramite `oneshot`, notifiche del server
//! inoltrate su un canale. Un task scrive su stdin, uno legge da stdout.

use crate::transport::{encode_message, FrameDecoder};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

/// Codice interno: connessione chiusa.
pub const CODICE_CHIUSO: i64 = -1;
/// Codice interno: nessuna risposta entro il timeout.
pub const CODICE_TIMEOUT: i64 = -2;

#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (codice {})", self.message, self.code)
    }
}

impl std::error::Error for RpcError {}

fn errore_chiuso() -> RpcError {
    RpcError {
        code: CODICE_CHIUSO,
        message: "connessione con il server chiusa".to_string(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServerNotification {
    pub method: String,
    pub params: Value,
}

/// Messaggio ricevuto dal server, classificato.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Response {
        id: i64,
        result: Result<Value, RpcError>,
    },
    /// Richiesta del server al client (va sempre risposta).
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
}

pub fn classify(msg: Value) -> Option<Incoming> {
    let id = msg.get("id").filter(|v| !v.is_null()).cloned();
    if let Some(method) = msg.get("method").and_then(Value::as_str) {
        let method = method.to_string();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        return Some(match id {
            Some(id) => Incoming::Request { id, method, params },
            None => Incoming::Notification { method, params },
        });
    }
    let id = id?.as_i64()?;
    if let Some(errore) = msg.get("error") {
        return Some(Incoming::Response {
            id,
            result: Err(RpcError {
                code: errore.get("code").and_then(Value::as_i64).unwrap_or(0),
                message: errore
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("errore sconosciuto")
                    .to_string(),
            }),
        });
    }
    Some(Incoming::Response {
        id,
        result: Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
    })
}

pub fn build_request(id: i64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

pub fn build_notification(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

pub fn build_response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Risposta alle richieste che il server fa al client (`window/workDoneProgress/create`,
/// `client/registerCapability`, `workspace/configuration`...): mai ignorarle, il server
/// potrebbe restare in attesa.
pub fn respond_to_server_request(method: &str, params: &Value) -> Value {
    if method == "workspace/configuration" {
        let n = params
            .get("items")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        return Value::Array(vec![Value::Null; n]);
    }
    Value::Null
}

type Pending = Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value, RpcError>>>>>;

#[derive(Clone)]
pub struct RpcClient {
    writer: mpsc::UnboundedSender<Vec<u8>>,
    next_id: Arc<AtomicI64>,
    pending: Pending,
    /// Impostato dal lettore quando lo stream si chiude: evita richieste che restano appese.
    chiuso: Arc<AtomicBool>,
}

impl RpcClient {
    fn toglie(&self, id: i64) -> Option<oneshot::Sender<Result<Value, RpcError>>> {
        self.pending.lock().ok().and_then(|mut p| p.remove(&id))
    }

    /// Richiesta con attesa della risposta (o del timeout).
    pub async fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, RpcError> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        match self.pending.lock() {
            Ok(mut p) => {
                p.insert(id, tx);
            }
            Err(_) => return Err(errore_chiuso()),
        }
        if self.chiuso.load(Ordering::SeqCst) {
            self.toglie(id);
            return Err(errore_chiuso());
        }
        let frame = encode_message(&build_request(id, method, params));
        if self.writer.send(frame).is_err() {
            self.toglie(id);
            return Err(errore_chiuso());
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(risposta)) => risposta,
            Ok(Err(_)) => Err(errore_chiuso()),
            Err(_) => {
                self.toglie(id);
                Err(RpcError {
                    code: CODICE_TIMEOUT,
                    message: format!("timeout in attesa di {method}"),
                })
            }
        }
    }

    /// Notifica (nessuna risposta). `false` se la connessione e' chiusa.
    pub fn notify(&self, method: &str, params: Value) -> bool {
        self.writer
            .send(encode_message(&build_notification(method, params)))
            .is_ok()
    }
}

fn smista(
    msg: Value,
    pending: &Pending,
    notifiche: &mpsc::UnboundedSender<ServerNotification>,
    writer: &mpsc::UnboundedSender<Vec<u8>>,
) {
    match classify(msg) {
        Some(Incoming::Response { id, result }) => {
            let tx = pending.lock().ok().and_then(|mut p| p.remove(&id));
            if let Some(tx) = tx {
                let _ = tx.send(result);
            }
        }
        Some(Incoming::Notification { method, params }) => {
            let _ = notifiche.send(ServerNotification { method, params });
        }
        Some(Incoming::Request { id, method, params }) => {
            let risposta = respond_to_server_request(&method, &params);
            let _ = writer.send(encode_message(&build_response(id, risposta)));
        }
        None => {}
    }
}

/// Avvia i task di scrittura e lettura (serve un runtime tokio attivo). Alla chiusura dello
/// stream di lettura le richieste pendenti falliscono e il canale delle notifiche si chiude.
pub fn spawn_io<W, R>(
    stdin: W,
    stdout: R,
    notifiche: mpsc::UnboundedSender<ServerNotification>,
) -> RpcClient
where
    W: AsyncWrite + Unpin + Send + 'static,
    R: AsyncRead + Unpin + Send + 'static,
{
    let (writer_tx, mut writer_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
    let chiuso = Arc::new(AtomicBool::new(false));

    tokio::spawn(async move {
        let mut stdin = stdin;
        while let Some(buf) = writer_rx.recv().await {
            if stdin.write_all(&buf).await.is_err() || stdin.flush().await.is_err() {
                break;
            }
        }
    });

    let pending_lettore = pending.clone();
    let writer_lettore = writer_tx.clone();
    let chiuso_lettore = chiuso.clone();
    tokio::spawn(async move {
        let mut stdout = stdout;
        let mut decoder = FrameDecoder::new();
        let mut buf = vec![0u8; 8192];
        loop {
            let n = match stdout.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            decoder.push(&buf[..n]);
            loop {
                match decoder.next_message() {
                    Ok(Some(msg)) => smista(msg, &pending_lettore, &notifiche, &writer_lettore),
                    Ok(None) => break,
                    // Il frame difettoso e' gia' stato consumato: si prosegue.
                    Err(_) => continue,
                }
            }
        }
        chiuso_lettore.store(true, Ordering::SeqCst);
        let rimaste: Vec<_> = match pending_lettore.lock() {
            Ok(mut p) => p.drain().collect(),
            Err(_) => Vec::new(),
        };
        for (_, tx) in rimaste {
            let _ = tx.send(Err(errore_chiuso()));
        }
    });

    RpcClient {
        writer: writer_tx,
        next_id: Arc::new(AtomicI64::new(1)),
        pending,
        chiuso,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifica_risposta_ok_e_errore() {
        let ok = classify(json!({"jsonrpc":"2.0","id":3,"result":{"a":1}})).unwrap();
        assert_eq!(
            ok,
            Incoming::Response {
                id: 3,
                result: Ok(json!({"a": 1}))
            }
        );
        let err = classify(json!({"id":4,"error":{"code":-32601,"message":"no"}})).unwrap();
        assert_eq!(
            err,
            Incoming::Response {
                id: 4,
                result: Err(RpcError {
                    code: -32601,
                    message: "no".into()
                })
            }
        );
    }

    #[test]
    fn risposta_con_result_nullo() {
        let r = classify(json!({"id":1,"result":null})).unwrap();
        assert_eq!(
            r,
            Incoming::Response {
                id: 1,
                result: Ok(Value::Null)
            }
        );
    }

    #[test]
    fn classifica_notifica_e_richiesta_del_server() {
        let n = classify(json!({"method":"window/logMessage","params":{"x":1}})).unwrap();
        assert!(matches!(n, Incoming::Notification { .. }));
        let r = classify(json!({"id":0,"method":"client/registerCapability","params":{}})).unwrap();
        assert!(matches!(r, Incoming::Request { .. }));
        let s = classify(json!({"id":"abc","method":"x"})).unwrap();
        assert!(matches!(s, Incoming::Request { .. }));
    }

    #[test]
    fn messaggi_non_validi() {
        assert_eq!(classify(json!({})), None);
        assert_eq!(classify(json!({"id":"x","result":1})), None);
        assert_eq!(classify(json!(5)), None);
    }

    #[test]
    fn risposte_alle_richieste_del_server() {
        assert_eq!(
            respond_to_server_request("workspace/configuration", &json!({"items":[{},{}]})),
            json!([null, null])
        );
        assert_eq!(
            respond_to_server_request("client/registerCapability", &json!({})),
            Value::Null
        );
        assert_eq!(
            respond_to_server_request("workspace/configuration", &Value::Null),
            json!([])
        );
    }

    #[test]
    fn costruttori_dei_messaggi() {
        let r = build_request(7, "m", json!({"p": 1}));
        assert_eq!(r["id"], 7);
        assert_eq!(r["jsonrpc"], "2.0");
        let n = build_notification("n", json!({}));
        assert!(n.get("id").is_none());
        assert_eq!(build_response(json!(2), json!(null))["id"], 2);
    }

    #[tokio::test]
    async fn correlazione_richiesta_risposta_e_notifiche() {
        let (client_io, server_io) = tokio::io::duplex(8192);
        let (cr, cw) = tokio::io::split(client_io);
        let (mut sr, mut sw) = tokio::io::split(server_io);
        let (ntx, mut nrx) = mpsc::unbounded_channel();
        let client = spawn_io(cw, cr, ntx);

        tokio::spawn(async move {
            let mut dec = FrameDecoder::new();
            let mut buf = [0u8; 1024];
            loop {
                let n = sr.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                dec.push(&buf[..n]);
                while let Ok(Some(msg)) = dec.next_message() {
                    if let Some(id) = msg.get("id") {
                        let log = build_notification("window/logMessage", json!({}));
                        let risposta = build_response(id.clone(), json!({"eco": msg["method"]}));
                        let _ = sw.write_all(&encode_message(&log)).await;
                        let _ = sw.write_all(&encode_message(&risposta)).await;
                    }
                }
            }
        });

        let r = client
            .request("foo", json!({}), Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(r["eco"], "foo");
        let n = nrx.recv().await.unwrap();
        assert_eq!(n.method, "window/logMessage");
        assert!(client.notify("bar", json!({})));
    }

    #[tokio::test]
    async fn timeout_senza_risposta() {
        let (client_io, _server_io) = tokio::io::duplex(1024);
        let (cr, cw) = tokio::io::split(client_io);
        let (ntx, _nrx) = mpsc::unbounded_channel();
        let client = spawn_io(cw, cr, ntx);
        let e = client
            .request("lento", json!({}), Duration::from_millis(50))
            .await
            .unwrap_err();
        assert_eq!(e.code, CODICE_TIMEOUT);
    }

    #[tokio::test]
    async fn chiusura_dello_stream_fallisce_le_richieste() {
        let (client_io, server_io) = tokio::io::duplex(1024);
        let (cr, cw) = tokio::io::split(client_io);
        let (ntx, mut nrx) = mpsc::unbounded_channel();
        let client = spawn_io(cw, cr, ntx);
        drop(server_io);
        let e = client
            .request("x", json!({}), Duration::from_secs(2))
            .await
            .unwrap_err();
        assert_eq!(e.code, CODICE_CHIUSO);
        assert!(nrx.recv().await.is_none());
    }
}

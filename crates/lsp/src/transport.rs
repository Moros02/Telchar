//! Framing JSON-RPC su stdio: `Content-Length: <N>\r\n\r\n` + corpo JSON UTF-8 (funzioni pure).

use serde_json::Value;
use std::fmt;

/// Oltre questa dimensione un frame e' considerato corrotto.
pub const MAX_FRAME: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    MissingContentLength,
    InvalidHeader(String),
    TooLarge(usize),
    InvalidJson(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransportError::MissingContentLength => write!(f, "manca Content-Length"),
            TransportError::InvalidHeader(h) => write!(f, "intestazione non valida ({h})"),
            TransportError::TooLarge(n) => write!(f, "frame troppo grande ({n} byte)"),
            TransportError::InvalidJson(e) => write!(f, "JSON non valido ({e})"),
        }
    }
}

impl std::error::Error for TransportError {}

/// Messaggio completo pronto da scrivere sul pipe. `Content-Length` conta i byte, non i caratteri.
pub fn encode_message(value: &Value) -> Vec<u8> {
    let corpo = value.to_string();
    let mut out = format!("Content-Length: {}\r\n\r\n", corpo.len()).into_bytes();
    out.extend_from_slice(corpo.as_bytes());
    out
}

fn trova(pagliaio: &[u8], ago: &[u8]) -> Option<usize> {
    pagliaio.windows(ago.len()).position(|w| w == ago)
}

fn content_length(intestazione: &str) -> Result<usize, TransportError> {
    for riga in intestazione.split("\r\n") {
        if let Some((nome, valore)) = riga.split_once(':') {
            if nome.trim().eq_ignore_ascii_case("content-length") {
                return valore
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| TransportError::InvalidHeader(riga.to_string()));
            }
        }
    }
    Err(TransportError::MissingContentLength)
}

/// Decodificatore incrementale: si alimenta con i byte letti e si estraggono i messaggi completi.
/// In caso d'errore consuma sempre il frame difettoso, cosi' il chiamante puo' continuare.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Byte accumulati e non ancora consumati.
    pub fn buffered(&self) -> usize {
        self.buf.len()
    }

    /// `Ok(None)` = servono altri byte.
    pub fn next_message(&mut self) -> Result<Option<Value>, TransportError> {
        let Some(fine_header) = trova(&self.buf, b"\r\n\r\n") else {
            return Ok(None);
        };
        let inizio_corpo = fine_header + 4;
        let header = String::from_utf8_lossy(&self.buf[..fine_header]).into_owned();
        let lunghezza = match content_length(&header) {
            Ok(l) => l,
            Err(e) => {
                self.buf.drain(..inizio_corpo);
                return Err(e);
            }
        };
        if lunghezza > MAX_FRAME {
            self.buf.clear();
            return Err(TransportError::TooLarge(lunghezza));
        }
        if self.buf.len() < inizio_corpo + lunghezza {
            return Ok(None);
        }
        let frame: Vec<u8> = self.buf.drain(..inizio_corpo + lunghezza).collect();
        serde_json::from_slice(&frame[inizio_corpo..])
            .map(Some)
            .map_err(|e| TransportError::InvalidJson(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn codifica_con_lunghezza_in_byte() {
        let v = json!({"t": "è"});
        let b = encode_message(&v);
        let s = String::from_utf8(b.clone()).unwrap();
        let corpo = v.to_string();
        assert!(s.starts_with(&format!("Content-Length: {}\r\n\r\n", corpo.len())));
        assert!(corpo.len() > corpo.chars().count());
        assert!(s.ends_with(&corpo));
    }

    #[test]
    fn roundtrip_con_unicode() {
        let v = json!({"jsonrpc": "2.0", "method": "x", "params": {"s": "à€😀"}});
        let mut d = FrameDecoder::new();
        d.push(&encode_message(&v));
        assert_eq!(d.next_message().unwrap(), Some(v));
        assert_eq!(d.next_message().unwrap(), None);
        assert_eq!(d.buffered(), 0);
    }

    #[test]
    fn arrivo_a_pezzi() {
        let v = json!({"a": 1});
        let b = encode_message(&v);
        let mut d = FrameDecoder::new();
        for pezzo in b.chunks(3) {
            assert_eq!(d.next_message().unwrap(), None);
            d.push(pezzo);
        }
        assert_eq!(d.next_message().unwrap(), Some(v));
    }

    #[test]
    fn due_messaggi_in_un_colpo() {
        let mut b = encode_message(&json!({"n": 1}));
        b.extend(encode_message(&json!({"n": 2})));
        let mut d = FrameDecoder::new();
        d.push(&b);
        assert_eq!(d.next_message().unwrap().unwrap()["n"], 1);
        assert_eq!(d.next_message().unwrap().unwrap()["n"], 2);
        assert_eq!(d.next_message().unwrap(), None);
    }

    #[test]
    fn intestazioni_extra_e_maiuscole() {
        let corpo = "{\"k\":true}";
        let msg = format!(
            "content-length: {}\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{corpo}",
            corpo.len()
        );
        let mut d = FrameDecoder::new();
        d.push(msg.as_bytes());
        assert_eq!(d.next_message().unwrap().unwrap()["k"], true);
    }

    #[test]
    fn manca_content_length_e_si_prosegue() {
        let mut d = FrameDecoder::new();
        d.push(b"Content-Type: x\r\n\r\n");
        d.push(&encode_message(&json!({"ok": 1})));
        assert_eq!(d.next_message(), Err(TransportError::MissingContentLength));
        assert_eq!(d.next_message().unwrap().unwrap()["ok"], 1);
    }

    #[test]
    fn content_length_non_numerico() {
        let mut d = FrameDecoder::new();
        d.push(b"Content-Length: abc\r\n\r\n");
        assert!(matches!(d.next_message(), Err(TransportError::InvalidHeader(_))));
        assert_eq!(d.buffered(), 0);
    }

    #[test]
    fn json_non_valido_consuma_il_frame() {
        let mut d = FrameDecoder::new();
        d.push(b"Content-Length: 3\r\n\r\n{x}");
        d.push(&encode_message(&json!({"dopo": 1})));
        assert!(matches!(d.next_message(), Err(TransportError::InvalidJson(_))));
        assert_eq!(d.next_message().unwrap().unwrap()["dopo"], 1);
    }

    #[test]
    fn frame_enorme_svuota_il_buffer() {
        let mut d = FrameDecoder::new();
        d.push(format!("Content-Length: {}\r\n\r\nxx", MAX_FRAME + 1).as_bytes());
        assert!(matches!(d.next_message(), Err(TransportError::TooLarge(_))));
        assert_eq!(d.buffered(), 0);
    }
}

//! Conversione percorso <-> URI `file://` (funzioni pure).

use std::path::{Path, PathBuf};

/// `C:\Users\x y\a.tex` -> `file:///C:/Users/x%20y/a.tex`; `/tmp/a.tex` -> `file:///tmp/a.tex`.
pub fn path_to_uri(path: &Path) -> String {
    let mut s = path.to_string_lossy().replace('\\', "/");
    if let Some(resto) = s.strip_prefix("//?/") {
        s = resto.to_string();
    }
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn valore_esadecimale(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decodifica_percentuale(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (valore_esadecimale(b[i + 1]), valore_esadecimale(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `file:///c%3A/Users/x%20y/a.tex` -> `c:/Users/x y/a.tex`. `None` se non e' un URI `file:`.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let resto = uri.strip_prefix("file://")?;
    let resto = resto.strip_prefix("localhost").unwrap_or(resto);
    let decodificato = decodifica_percentuale(resto);
    let b = decodificato.as_bytes();
    let con_unita = b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':';
    if con_unita {
        Some(PathBuf::from(&decodificato[1..]))
    } else {
        Some(PathBuf::from(decodificato))
    }
}

/// Chiave normalizzata per confrontare percorsi (separatori `/`, minuscolo su Windows).
pub fn path_key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_con_spazi_e_accenti() {
        let uri = path_to_uri(Path::new("/tmp/a b/è.tex"));
        assert_eq!(uri, "file:///tmp/a%20b/%C3%A8.tex");
        assert_eq!(uri_to_path(&uri), Some(PathBuf::from("/tmp/a b/è.tex")));
    }

    #[test]
    fn windows_con_unita() {
        assert_eq!(
            path_to_uri(Path::new("C:\\Users\\x y\\a.tex")),
            "file:///C:/Users/x%20y/a.tex"
        );
    }

    #[test]
    fn windows_prefisso_esteso() {
        assert_eq!(path_to_uri(Path::new("\\\\?\\C:\\a.tex")), "file:///C:/a.tex");
    }

    #[test]
    fn decodifica_unita_con_due_punti_codificato() {
        let p = uri_to_path("file:///c%3A/Users/x%20y/a.tex").unwrap();
        assert_eq!(p.to_string_lossy(), "c:/Users/x y/a.tex");
    }

    #[test]
    fn decodifica_unita_con_due_punti_normale() {
        let p = uri_to_path("file:///C:/a.tex").unwrap();
        assert_eq!(p.to_string_lossy(), "C:/a.tex");
    }

    #[test]
    fn non_file_e_none() {
        assert_eq!(uri_to_path("http://example.com/a"), None);
        assert_eq!(uri_to_path(""), None);
    }

    #[test]
    fn percentuale_troncata_resta_letterale() {
        let p = uri_to_path("file:///tmp/a%2").unwrap();
        assert_eq!(p.to_string_lossy(), "/tmp/a%2");
        let p = uri_to_path("file:///tmp/a%").unwrap();
        assert_eq!(p.to_string_lossy(), "/tmp/a%");
    }

    #[test]
    fn chiave_uniforme_sui_separatori() {
        assert_eq!(path_key(Path::new("a\\b/c")), path_key(Path::new("a/b/c")));
    }
}

//! Logica *pura* degli eventi del file system (nessuna dipendenza da iced, notify o tokio):
//! classificazione dei percorsi, riconoscimento delle scritture fatte da noi, decisione
//! "ricarica / banner / ignora". Testabile senza GUI.
//!
//! Le scritture interne (salvataggi, build) si filtrano per **contenuto**: si ricorda l'hash
//! di cio' che abbiamo scritto, e un evento il cui contenuto su disco ha lo stesso hash si scarta.
//! Niente finestre temporali: il risultato non dipende dalla velocita' di `notify`.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Evento dal file system (CONTRACTS.md §9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsEvent {
    Changed(PathBuf),
    Removed(PathBuf),
}

impl FsEvent {
    pub fn path(&self) -> &Path {
        match self {
            FsEvent::Changed(p) | FsEvent::Removed(p) => p,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoFile {
    /// `.tex` / `.bib`
    Sorgente,
    Pdf,
    /// `telchar.toml`
    Config,
}

pub const NOME_CONFIG_PROGETTO: &str = "telchar.toml";

/// Quali file interessano all'app; tutto il resto (`.aux`, `.log`, `.synctex.gz`...) si scarta.
pub fn classifica(path: &Path) -> Option<TipoFile> {
    if path.file_name().and_then(|n| n.to_str()) == Some(NOME_CONFIG_PROGETTO) {
        return Some(TipoFile::Config);
    }
    let est = path.extension()?.to_str()?.to_ascii_lowercase();
    match est.as_str() {
        "tex" | "bib" => Some(TipoFile::Sorgente),
        "pdf" => Some(TipoFile::Pdf),
        _ => None,
    }
}

pub fn hash_bytes(b: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

pub fn hash_testo(t: &str) -> u64 {
    hash_bytes(t.as_bytes())
}

/// Confronto che ignora i fine riga: `Content::text()` aggiunge un `\n` finale e i file di
/// Windows hanno `\r\n`.
pub fn uguali_testo(a: &str, b: &str) -> bool {
    fn norm(s: &str) -> String {
        s.replace("\r\n", "\n").trim_end_matches('\n').to_string()
    }
    norm(a) == norm(b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Azione {
    Ignora,
    RicaricaSilenziosa,
    MostraBanner,
}

/// Cosa fare quando un `.tex`/`.bib` aperto e' cambiato su disco.
/// - contenuto uguale al buffer, o uguale a cio' che abbiamo scritto noi, o gia' "ignorato"
///   dall'utente -> `Ignora`;
/// - buffer non modificato -> ricarica silenziosa;
/// - buffer modificato -> banner non bloccante.
pub fn decidi(
    testo_disco: &str,
    testo_buffer: &str,
    buffer_modificato: bool,
    ultimo_scritto: Option<u64>,
    ignorato: Option<u64>,
) -> Azione {
    let h = hash_testo(testo_disco);
    if uguali_testo(testo_disco, testo_buffer) || ultimo_scritto == Some(h) || ignorato == Some(h)
    {
        return Azione::Ignora;
    }
    if buffer_modificato {
        Azione::MostraBanner
    } else {
        Azione::RicaricaSilenziosa
    }
}

/// Un `.pdf` cambiato su disco va ricaricato solo se: nessuna build nostra e' in corso (la sua
/// fine carichera' il PDF), e' il PDF che mostriamo (o che ci aspettiamo), e il contenuto e'
/// diverso da quello gia' caricato. I percorsi vanno passati normalizzati.
pub fn pdf_da_ricaricare(
    evento: &Path,
    pdf_atteso: Option<&Path>,
    build_in_corso: bool,
    hash_disco: u64,
    hash_caricato: Option<u64>,
) -> bool {
    if build_in_corso {
        return false;
    }
    match pdf_atteso {
        Some(p) => p == evento && hash_caricato != Some(hash_disco),
        None => false,
    }
}

/// Memoria di cio' che l'app ha scritto o deciso di ignorare, per percorso.
#[derive(Debug, Default)]
pub struct RegistroFs {
    scritti: HashMap<PathBuf, u64>,
    ignorati: HashMap<PathBuf, u64>,
}

impl RegistroFs {
    /// Da chiamare **prima** di scrivere `testo` su `path`.
    pub fn registra_scrittura(&mut self, path: &Path, testo: &str) {
        self.scritti.insert(path.to_path_buf(), hash_testo(testo));
    }

    pub fn ultimo_scritto(&self, path: &Path) -> Option<u64> {
        self.scritti.get(path).copied()
    }

    /// L'utente ha scelto "Ignora" per questa versione del file su disco.
    pub fn ignora(&mut self, path: &Path, hash: u64) {
        self.ignorati.insert(path.to_path_buf(), hash);
    }

    pub fn ignorato(&self, path: &Path) -> Option<u64> {
        self.ignorati.get(path).copied()
    }

    pub fn dimentica(&mut self, path: &Path) {
        self.scritti.remove(path);
        self.ignorati.remove(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classificazione_dei_percorsi() {
        assert_eq!(classifica(Path::new("/p/main.tex")), Some(TipoFile::Sorgente));
        assert_eq!(classifica(Path::new("/p/refs.BIB")), Some(TipoFile::Sorgente));
        assert_eq!(classifica(Path::new("/p/main.pdf")), Some(TipoFile::Pdf));
        assert_eq!(classifica(Path::new("/p/telchar.toml")), Some(TipoFile::Config));
        assert_eq!(classifica(Path::new("/p/main.aux")), None);
        assert_eq!(classifica(Path::new("/p/main.synctex.gz")), None);
        assert_eq!(classifica(Path::new("/p/main.log")), None);
        assert_eq!(classifica(Path::new("/p/altro.toml")), None);
        assert_eq!(classifica(Path::new("/p/Makefile")), None);
    }

    #[test]
    fn confronto_ignora_i_fine_riga() {
        assert!(uguali_testo("a\nb", "a\nb\n"));
        assert!(uguali_testo("a\r\nb\r\n", "a\nb\n"));
        assert!(!uguali_testo("a\nb", "a\nc"));
    }

    #[test]
    fn stesso_contenuto_del_buffer_si_ignora() {
        assert_eq!(decidi("ciao\n", "ciao", true, None, None), Azione::Ignora);
        assert_eq!(decidi("ciao", "ciao\n", false, None, None), Azione::Ignora);
    }

    #[test]
    fn buffer_pulito_si_ricarica_in_silenzio() {
        assert_eq!(decidi("nuovo", "vecchio", false, None, None), Azione::RicaricaSilenziosa);
    }

    #[test]
    fn buffer_modificato_mostra_il_banner() {
        assert_eq!(decidi("nuovo", "mio", true, None, None), Azione::MostraBanner);
    }

    #[test]
    fn una_nostra_scrittura_si_scarta_anche_se_il_buffer_e_cambiato_dopo() {
        // Salvato "v1", poi l'utente ha continuato a scrivere ("v2", modificato).
        let h = hash_testo("v1");
        assert_eq!(decidi("v1", "v2", true, Some(h), None), Azione::Ignora);
        // Un contenuto diverso dal nostro e' una vera modifica esterna.
        assert_eq!(decidi("esterno", "v2", true, Some(h), None), Azione::MostraBanner);
    }

    #[test]
    fn ignora_vale_solo_per_quella_versione() {
        let h = hash_testo("esterno1");
        assert_eq!(decidi("esterno1", "mio", true, None, Some(h)), Azione::Ignora);
        assert_eq!(decidi("esterno2", "mio", true, None, Some(h)), Azione::MostraBanner);
    }

    #[test]
    fn pdf_da_ricaricare_solo_se_serve() {
        let p = Path::new("/p/main.pdf");
        assert!(pdf_da_ricaricare(p, Some(p), false, 1, Some(2)));
        assert!(pdf_da_ricaricare(p, Some(p), false, 1, None));
        // stesso contenuto gia' caricato (build nostra appena finita)
        assert!(!pdf_da_ricaricare(p, Some(p), false, 1, Some(1)));
        // build in corso: sara' la sua fine a caricarlo
        assert!(!pdf_da_ricaricare(p, Some(p), true, 1, Some(2)));
        // altro PDF o nessun PDF atteso
        assert!(!pdf_da_ricaricare(Path::new("/p/altro.pdf"), Some(p), false, 1, None));
        assert!(!pdf_da_ricaricare(p, None, false, 1, None));
    }

    #[test]
    fn registro_scritture_e_ignorati() {
        let mut r = RegistroFs::default();
        let p = Path::new("/p/a.tex");
        assert_eq!(r.ultimo_scritto(p), None);
        r.registra_scrittura(p, "x");
        assert_eq!(r.ultimo_scritto(p), Some(hash_testo("x")));
        r.registra_scrittura(p, "y");
        assert_eq!(r.ultimo_scritto(p), Some(hash_testo("y")));
        r.ignora(p, 7);
        assert_eq!(r.ignorato(p), Some(7));
        r.dimentica(p);
        assert_eq!(r.ultimo_scritto(p), None);
        assert_eq!(r.ignorato(p), None);
    }

    #[test]
    fn evento_espone_il_percorso() {
        assert_eq!(FsEvent::Changed(PathBuf::from("/a")).path(), Path::new("/a"));
        assert_eq!(FsEvent::Removed(PathBuf::from("/b")).path(), Path::new("/b"));
    }
}

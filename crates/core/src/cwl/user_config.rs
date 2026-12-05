//! File editabili dall'utente: `supersede.tcwl` (ordine forzato) e `scores.tcwl` (punteggi e
//! frecency). Lettura tollerante, scrittura atomica che preserva commenti e sezioni sconosciute.

use super::parser::command_key;
use super::FileWarning;
use std::collections::BTreeMap;
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Contenuto di `supersede.tcwl` generato quando manca.
pub const DEFAULT_SUPERSEDE: &str = "\
# supersede.tcwl - comandi che scavalcano il ranking a punteggi.
# Uno per riga, nell'ordine in cui devono comparire nel popup
# (filtrati per prefisso e per contesto). Le righe con # sono commenti.
\\begin
\\end
\\section
\\subsection
\\label
\\ref
\\cite
";

/// Contenuto di `scores.tcwl` generato quando manca.
pub const DEFAULT_SCORES: &str = "\
# scores.tcwl - punteggi dei comandi.
#
# [override]: \\comando = 0..100 forza il punteggio globale (0 nasconde il comando).
# [frequent]: \\comando = contatore,ultimo_utilizzo_unix_secs. Lo aggiorna Telchar a ogni
#             conferma con Invio o Tab; si puo' modificare o cancellare a mano.

[override]

[frequent]
";

// ------------------------------------------------------------------------------ errori e I/O

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Io { path: PathBuf, message: String },
}

impl ConfigError {
    pub fn io(path: &Path, errore: &std::io::Error) -> Self {
        ConfigError::Io {
            path: path.to_path_buf(),
            message: errore.to_string(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io { path, message } => write!(f, "{}: {message}", path.display()),
        }
    }
}

impl std::error::Error for ConfigError {}

/// Secondi Unix correnti (0 se l'orologio e' prima dell'epoca).
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Legge un file di testo; `None` se non esiste. Byte non UTF-8 sostituiti.
pub fn read_to_string_opt(path: &Path) -> Result<Option<String>, ConfigError> {
    match std::fs::read(path) {
        Ok(byte) => Ok(Some(String::from_utf8_lossy(&byte).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(ConfigError::io(path, &e)),
    }
}

/// Scrive in modo atomico: file temporaneo nella stessa cartella, `sync_all`, `rename`. Un
/// crash a meta' scrittura non lascia mai il file utente troncato.
pub fn write_atomic(path: &Path, contenuto: &str) -> Result<(), ConfigError> {
    if let Some(cartella) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(cartella).map_err(|e| ConfigError::io(path, &e))?;
    }
    let nome = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let temporaneo = path.with_file_name(format!(".{nome}.{}.tmp", std::process::id()));

    let esito = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temporaneo)?;
        file.write_all(contenuto.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temporaneo, path)
    })();
    if let Err(e) = esito {
        let _ = std::fs::remove_file(&temporaneo);
        return Err(ConfigError::io(path, &e));
    }
    Ok(())
}

/// Crea il file con `contenuto` se non esiste. `true` = creato.
pub fn create_if_missing(path: &Path, contenuto: &str) -> Result<bool, ConfigError> {
    if path.exists() {
        return Ok(false);
    }
    write_atomic(path, contenuto)?;
    Ok(true)
}

// ------------------------------------------------------------------------------ supersede

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SupersedeList {
    /// Chiavi canoniche (`\section`) nell'ordine delle righe, senza doppioni.
    pub commands: Vec<String>,
    pub warnings: Vec<FileWarning>,
}

/// Legge `supersede.tcwl`: un comando per riga, `#` per i commenti.
pub fn parse_supersede(testo: &str) -> SupersedeList {
    let mut lista = SupersedeList::default();
    for (i, grezza) in testo.lines().enumerate() {
        let riga = grezza.trim();
        if riga.is_empty() || riga.starts_with('#') {
            continue;
        }
        if !riga.starts_with('\\') {
            lista.warnings.push(FileWarning {
                line: i + 1,
                message: format!("atteso un comando che inizia con \\: {riga}"),
            });
            continue;
        }
        let chiave = command_key(riga);
        if !lista.commands.contains(&chiave) {
            lista.commands.push(chiave);
        }
    }
    lista
}

// ------------------------------------------------------------------------------ scores

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrequentEntry {
    pub count: u32,
    /// Secondi Unix dell'ultimo uso; `None` se il file contiene solo il contatore (vecchio formato).
    pub last_used: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sezione {
    Nessuna,
    Override,
    Frequent,
    Altra,
}

/// Contenuto di `scores.tcwl`. Conserva le righe originali: aggiornando `[frequent]` commenti,
/// `[override]`, sezioni sconosciute e fine riga (LF/CRLF) restano intatti.
#[derive(Debug, Clone, Default)]
pub struct ScoresConfig {
    lines: Vec<String>,
    crlf: bool,
    overrides: BTreeMap<String, u8>,
    frequent: BTreeMap<String, FrequentEntry>,
    dirty: bool,
    pub warnings: Vec<FileWarning>,
}

fn intestazione(riga: &str) -> Option<String> {
    let r = riga.trim();
    let interno = r.strip_prefix('[')?.strip_suffix(']')?;
    Some(interno.trim().to_ascii_lowercase())
}

fn coppia(riga: &str) -> Option<(&str, &str)> {
    let (k, v) = riga.split_once('=')?;
    Some((k.trim(), v.trim()))
}

fn leggi_frequente(valore: &str) -> Option<FrequentEntry> {
    match valore.split_once(',') {
        Some((c, t)) => Some(FrequentEntry {
            count: c.trim().parse().ok()?,
            last_used: Some(t.trim().parse().ok()?),
        }),
        None => Some(FrequentEntry {
            count: valore.trim().parse().ok()?,
            last_used: None,
        }),
    }
}

/// `(inizio, fine)` della sezione `nome`: indice dell'intestazione e della prima riga successiva
/// che appartiene a un'altra sezione (o `lines.len()`).
fn trova_sezione(lines: &[String], nome: &str) -> Option<(usize, usize)> {
    let mut inizio: Option<usize> = None;
    for (i, riga) in lines.iter().enumerate() {
        if let Some(n) = intestazione(riga) {
            if let Some(s) = inizio {
                return Some((s, i));
            }
            if n == nome {
                inizio = Some(i);
            }
        }
    }
    inizio.map(|s| (s, lines.len()))
}

impl ScoresConfig {
    /// Lettura tollerante: le righe non valide diventano avvisi e restano nel file.
    pub fn parse(testo: &str) -> Self {
        let lines: Vec<String> = testo.lines().map(str::to_string).collect();
        let mut config = ScoresConfig {
            crlf: testo.contains("\r\n"),
            ..ScoresConfig::default()
        };
        let mut sezione = Sezione::Nessuna;

        for (i, riga) in lines.iter().enumerate() {
            let numero = i + 1;
            let t = riga.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if let Some(nome) = intestazione(t) {
                sezione = match nome.as_str() {
                    "override" => Sezione::Override,
                    "frequent" => Sezione::Frequent,
                    _ => Sezione::Altra,
                };
                continue;
            }
            let avviso = |messaggio: String| FileWarning {
                line: numero,
                message: messaggio,
            };
            match sezione {
                Sezione::Nessuna => config
                    .warnings
                    .push(avviso("voce fuori da una sezione: ignorata".to_string())),
                Sezione::Altra => {}
                Sezione::Override | Sezione::Frequent => {
                    let Some((chiave, valore)) = coppia(t) else {
                        config.warnings.push(avviso(format!("attesa la forma \\comando = valore: {t}")));
                        continue;
                    };
                    if !chiave.starts_with('\\') {
                        config
                            .warnings
                            .push(avviso(format!("il comando deve iniziare con \\: {chiave}")));
                        continue;
                    }
                    let chiave = command_key(chiave);
                    if sezione == Sezione::Override {
                        match valore.parse::<u8>() {
                            Ok(v) if v <= 100 => {
                                config.overrides.insert(chiave, v);
                            }
                            _ => config
                                .warnings
                                .push(avviso(format!("punteggio non valido (0..100): {valore}"))),
                        }
                    } else {
                        match leggi_frequente(valore) {
                            Some(f) => {
                                config.frequent.insert(chiave, f);
                            }
                            None => config.warnings.push(avviso(format!(
                                "atteso contatore[,timestamp]: {valore}"
                            ))),
                        }
                    }
                }
            }
        }
        config.lines = lines;
        config
    }

    /// Punteggio forzato da `[override]`.
    pub fn override_for(&self, chiave: &str) -> Option<u8> {
        self.overrides.get(chiave).copied()
    }

    pub fn frequent_for(&self, chiave: &str) -> Option<FrequentEntry> {
        self.frequent.get(chiave).copied()
    }

    pub fn overrides(&self) -> &BTreeMap<String, u8> {
        &self.overrides
    }

    pub fn frequent(&self) -> &BTreeMap<String, FrequentEntry> {
        &self.frequent
    }

    /// Ci sono modifiche non ancora scritte su disco?
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Da chiamare dopo una scrittura riuscita.
    pub fn mark_saved(&mut self) {
        self.dirty = false;
    }

    /// Registra una conferma (Invio/Tab): contatore + 1 e ultimo uso = `now`. Aggiorna anche le
    /// righe, cosi' `render()` produce il file completo. Nessun I/O: chi chiama decide quando
    /// scrivere (conviene accorpare le scritture con un breve debounce).
    pub fn record_use(&mut self, chiave: &str, now: u64) {
        let voce = self.frequent.entry(chiave.to_string()).or_insert(FrequentEntry {
            count: 0,
            last_used: None,
        });
        voce.count = voce.count.saturating_add(1);
        voce.last_used = Some(now);
        let nuova = format!("{chiave} = {},{now}", voce.count);
        self.dirty = true;
        self.aggiorna_riga(chiave, nuova);
    }

    fn aggiorna_riga(&mut self, chiave: &str, nuova: String) {
        let Some((inizio, fine)) = trova_sezione(&self.lines, "frequent") else {
            if self.lines.last().is_some_and(|l| !l.trim().is_empty()) {
                self.lines.push(String::new());
            }
            self.lines.push("[frequent]".to_string());
            self.lines.push(nuova);
            return;
        };
        let esistente = (inizio + 1..fine).find(|&i| {
            let t = self.lines[i].trim();
            !t.starts_with('#') && coppia(t).is_some_and(|(k, _)| command_key(k) == chiave)
        });
        match esistente {
            Some(i) => self.lines[i] = nuova,
            None => {
                // Dopo l'ultima riga non vuota della sezione: le righe vuote prima della
                // sezione successiva restano al loro posto.
                let ultima = (inizio + 1..fine)
                    .rev()
                    .find(|&i| !self.lines[i].trim().is_empty());
                self.lines.insert(ultima.map_or(inizio + 1, |u| u + 1), nuova);
            }
        }
    }

    /// Testo da scrivere su disco (stessa convenzione di fine riga dell'originale).
    pub fn render(&self) -> String {
        let separatore = if self.crlf { "\r\n" } else { "\n" };
        let mut testo = self.lines.join(separatore);
        if !self.lines.is_empty() {
            testo.push_str(separatore);
        }
        testo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ESEMPIO: &str = "\
# punteggi personali
[override]
\\alpha = 90
\\hack = 0
# commento nella sezione

[frequent]
\\section = 4,1700000000
\\label = 7
";

    #[test]
    fn lettura_di_override_e_frequent() {
        let c = ScoresConfig::parse(ESEMPIO);
        assert_eq!(c.override_for("\\alpha"), Some(90));
        assert_eq!(c.override_for("\\hack"), Some(0));
        assert_eq!(c.override_for("\\beta"), None);
        assert_eq!(
            c.frequent_for("\\section"),
            Some(FrequentEntry {
                count: 4,
                last_used: Some(1_700_000_000)
            })
        );
        assert!(c.warnings.is_empty());
        assert!(!c.is_dirty());
    }

    #[test]
    fn retrocompatibilita_con_il_solo_contatore() {
        let c = ScoresConfig::parse(ESEMPIO);
        assert_eq!(
            c.frequent_for("\\label"),
            Some(FrequentEntry {
                count: 7,
                last_used: None
            })
        );
    }

    #[test]
    fn righe_non_valide_diventano_avvisi() {
        let testo = "[override]\n\\a = 150\n\\b = abc\nsenza_uguale\nnoslash = 5\n[frequent]\n\\c = x,y\n\\d = 3\nfuori = 1\n";
        let c = ScoresConfig::parse(testo);
        assert_eq!(c.override_for("\\a"), None);
        assert_eq!(c.frequent_for("\\d").map(|f| f.count), Some(3));
        let righe: Vec<usize> = c.warnings.iter().map(|w| w.line).collect();
        assert_eq!(righe, vec![2, 3, 4, 5, 7, 9]);
    }

    #[test]
    fn voci_fuori_da_una_sezione_sono_ignorate() {
        let c = ScoresConfig::parse("\\a = 5\n[override]\n\\b = 6\n");
        assert_eq!(c.override_for("\\a"), None);
        assert_eq!(c.override_for("\\b"), Some(6));
        assert_eq!(c.warnings.len(), 1);
    }

    #[test]
    fn registrare_un_uso_aggiorna_la_riga_esistente_e_conserva_il_resto() {
        let mut c = ScoresConfig::parse(ESEMPIO);
        c.record_use("\\section", 1_800_000_000);
        assert!(c.is_dirty());
        assert_eq!(
            c.frequent_for("\\section"),
            Some(FrequentEntry {
                count: 5,
                last_used: Some(1_800_000_000)
            })
        );
        let atteso = ESEMPIO.replace("\\section = 4,1700000000", "\\section = 5,1800000000");
        assert_eq!(c.render(), atteso);
    }

    #[test]
    fn il_vecchio_formato_si_aggiorna_a_contatore_e_timestamp() {
        let mut c = ScoresConfig::parse(ESEMPIO);
        c.record_use("\\label", 42);
        assert!(c.render().contains("\\label = 8,42\n"));
    }

    #[test]
    fn nuova_voce_in_fondo_alla_sezione_prima_delle_righe_vuote() {
        let testo = "[frequent]\n\\a = 1,10\n\n[altra]\nx = 1\n";
        let mut c = ScoresConfig::parse(testo);
        c.record_use("\\b", 20);
        assert_eq!(
            c.render(),
            "[frequent]\n\\a = 1,10\n\\b = 1,20\n\n[altra]\nx = 1\n"
        );
    }

    #[test]
    fn senza_sezione_frequent_viene_aggiunta_in_coda() {
        let mut c = ScoresConfig::parse("# solo commento\n[override]\n\\a = 5\n");
        c.record_use("\\x", 9);
        assert_eq!(
            c.render(),
            "# solo commento\n[override]\n\\a = 5\n\n[frequent]\n\\x = 1,9\n"
        );
        let mut vuoto = ScoresConfig::parse("");
        vuoto.record_use("\\x", 9);
        assert_eq!(vuoto.render(), "[frequent]\n\\x = 1,9\n");
    }

    #[test]
    fn fine_riga_crlf_preservata() {
        let mut c = ScoresConfig::parse("[frequent]\r\n\\a = 1,5\r\n");
        c.record_use("\\a", 6);
        assert_eq!(c.render(), "[frequent]\r\n\\a = 2,6\r\n");
    }

    #[test]
    fn il_contatore_non_va_in_overflow() {
        let mut c = ScoresConfig::parse(&format!("[frequent]\n\\a = {},1\n", u32::MAX));
        c.record_use("\\a", 2);
        assert_eq!(c.frequent_for("\\a").map(|f| f.count), Some(u32::MAX));
    }

    #[test]
    fn rilettura_di_cio_che_si_e_scritto() {
        let mut c = ScoresConfig::parse(ESEMPIO);
        c.record_use("\\nuovo", 77);
        let riletto = ScoresConfig::parse(&c.render());
        assert_eq!(riletto.frequent(), c.frequent());
        assert_eq!(riletto.overrides(), c.overrides());
        assert!(riletto.warnings.is_empty());
        c.mark_saved();
        assert!(!c.is_dirty());
    }

    #[test]
    fn i_default_sono_validi() {
        let c = ScoresConfig::parse(DEFAULT_SCORES);
        assert!(c.warnings.is_empty());
        assert!(c.overrides().is_empty());
        let s = parse_supersede(DEFAULT_SUPERSEDE);
        assert!(s.warnings.is_empty());
        assert_eq!(s.commands.first().map(String::as_str), Some("\\begin"));
    }

    #[test]
    fn supersede_ordine_commenti_e_doppioni() {
        let s = parse_supersede("# titolo\n\\section\n\n  \\label  \n\\section*\n\\section\nbegin\n");
        assert_eq!(
            s.commands,
            vec!["\\section".to_string(), "\\label".to_string(), "\\section*".to_string()]
        );
        assert_eq!(s.warnings.len(), 1);
        assert_eq!(s.warnings[0].line, 7);
    }

    #[test]
    fn scrittura_atomica_e_creazione_dei_default() {
        let dir = std::env::temp_dir().join(format!("telchar_cfg_test_{}", std::process::id()));
        let file = dir.join("annidata").join("scores.tcwl");
        assert_eq!(read_to_string_opt(&file).unwrap(), None);

        assert!(create_if_missing(&file, DEFAULT_SCORES).unwrap());
        assert!(!create_if_missing(&file, "altro").unwrap());
        assert_eq!(read_to_string_opt(&file).unwrap().as_deref(), Some(DEFAULT_SCORES));

        write_atomic(&file, "[frequent]\n\\a = 1,2\n").unwrap();
        assert_eq!(
            read_to_string_opt(&file).unwrap().as_deref(),
            Some("[frequent]\n\\a = 1,2\n")
        );
        // Nessun file temporaneo residuo.
        let residui: Vec<_> = std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(residui.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn orologio_di_sistema_plausibile() {
        assert!(now_unix_secs() > 1_600_000_000);
    }
}

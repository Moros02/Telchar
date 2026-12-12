//! Parser dei dizionari di comandi `.cwl` / `.tcwl` (sola lettura).
//!
//! Sintassi compatibile con i `.cwl` di TeXstudio, piu' estensioni opzionali dopo `#`:
//!
//! ```text
//! \usepackage{package}#p@95
//! \section{title}#n@95
//! \frac{num}{den}#m@90
//! \hline#env:tabular@90
//! \alpha#m
//! \internalmacro#*
//! ```
//!
//! Flag: `m` matematica, `n` testo, `p` preambolo (si combinano in unione), `env:<nome>` valido
//! dentro quell'ambiente, `*` comando interno (peso predefinito 10 invece di 50), `@<peso>`
//! 0..=100. Le altre flag dei `.cwl` esterni (`S`, `r`, `c`, `l`...) sono ignorate: nessuna priorita'
//! assoluta puo' arrivare da un dizionario, solo da `supersede.tcwl` e `scores.tcwl`.

use super::user_config::ConfigError;
use super::FileWarning;
use crate::syntax::DocumentZone;
use std::path::Path;

/// Peso predefinito di un comando.
pub const PESO_PREDEFINITO: u8 = 50;
/// Peso predefinito di un comando interno (`#*`).
pub const PESO_INTERNO: u8 = 10;

/// Zone in cui un comando e' valido. Tutte `false` = nessuna restrizione.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ZoneMask {
    pub preamble: bool,
    pub body: bool,
    pub math: bool,
}

impl ZoneMask {
    pub fn is_any(&self) -> bool {
        !self.preamble && !self.body && !self.math
    }

    /// I commenti non hanno restrizioni.
    pub fn contains(&self, zone: DocumentZone) -> bool {
        if self.is_any() {
            return true;
        }
        match zone {
            DocumentZone::Preamble => self.preamble,
            DocumentZone::BodyText => self.body,
            DocumentZone::Math => self.math,
            DocumentZone::Comment => true,
        }
    }

    /// La sola zona ammessa, se la restrizione ne indica esattamente una.
    pub fn single(&self) -> Option<DocumentZone> {
        match (self.preamble, self.body, self.math) {
            (true, false, false) => Some(DocumentZone::Preamble),
            (false, true, false) => Some(DocumentZone::BodyText),
            (false, false, true) => Some(DocumentZone::Math),
            _ => None,
        }
    }

    pub fn preamble_only(&self) -> bool {
        self.preamble && !self.body && !self.math
    }
}

/// Una voce di dizionario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DictEntry {
    /// Chiave canonica (`\frac`, `\section*`, `\begin{tabular}`): quella usata da
    /// `supersede.tcwl`, `scores.tcwl` e dalla deduplicazione con l'LSP.
    pub key: String,
    /// Firma completa con segnaposto, mostrata nel popup (`\frac{num}{den}`).
    pub label: String,
    /// Testo da inserire: graffe vuote al posto dei segnaposto, argomenti opzionali omessi
    /// (`\frac{}{}`).
    pub insert_text: String,
    /// Di quanti caratteri portare il cursore a sinistra dopo l'inserimento (dentro la prima `{}`
    /// o sul marcatore `%|`).
    pub cursor_back: usize,
    pub weight: u8,
    pub zones: ZoneMask,
    /// `#env:<nome>`: valido/promosso dentro `\begin{<nome>}`.
    pub env: Option<String>,
    pub internal: bool,
    /// Nome del dizionario di provenienza (stem del file).
    pub package: Option<String>,
    /// Per `\begin{nome}` / `\end{nome}` con nome letterale: l'ambiente che la voce dichiara.
    /// Queste voci non sono comandi da proporre: alimentano il completamento di `\begin{|}`.
    pub defines_env: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CwlDictionary {
    pub entries: Vec<DictEntry>,
    /// Dizionari richiesti da `#include:<nome>`.
    pub includes: Vec<String>,
    pub warnings: Vec<FileWarning>,
}

// ------------------------------------------------------------------------------ chiavi

/// Segnaposto che non sono nomi di ambiente reali (`\begin{env}`).
const PLACEHOLDER_AMBIENTE: &[&str] = &["env", "envname", "environment", "name", "type", "environ"];

fn e_ambiente_letterale(nome: &str) -> bool {
    !nome.is_empty()
        && !PLACEHOLDER_AMBIENTE.contains(&nome.to_ascii_lowercase().as_str())
        && nome.chars().all(|c| c.is_alphanumeric() || c == '*')
}

fn e_lettera_comando(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '@'
}

/// Chiave canonica di un comando a partire da firma o etichetta: nome con backslash, asterisco
/// finale incluso, argomenti esclusi. Per `\begin{x}` / `\end{x}` con `x` letterale la chiave
/// include l'ambiente (`\begin{tabular}`). Un testo senza backslash resta com'e'.
pub fn command_key(signature: &str) -> String {
    let s = signature.trim();
    let Some(resto) = s.strip_prefix('\\') else {
        return s.to_string();
    };
    let Some(primo) = resto.chars().next() else {
        return "\\".to_string();
    };
    let lettere = e_lettera_comando(primo);
    let mut fine = if lettere {
        resto
            .find(|c: char| !e_lettera_comando(c))
            .unwrap_or(resto.len())
    } else {
        primo.len_utf8() // simbolo singolo: `\,` `\\` `\#`
    };
    if lettere && resto[fine..].starts_with('*') {
        fine += 1;
    }
    let nome = &resto[..fine];
    if lettere && (nome == "begin" || nome == "end") {
        let interno = resto[fine..]
            .strip_prefix('{')
            .and_then(|r| r.split_once('}'))
            .map(|(i, _)| i);
        if let Some(interno) = interno {
            if e_ambiente_letterale(interno) {
                return format!("\\{nome}{{{interno}}}");
            }
        }
    }
    format!("\\{nome}")
}

// ------------------------------------------------------------------------------ firma

/// Toglie i marcatori `%<` `%>` `%|` e le annotazioni di tipo dei `.cwl` di TeXstudio
/// (`{file%file}`, `[options%keyvals]`, `{key%labeldef}`): restano i nomi degli argomenti.
fn pulisci_etichetta(firma: &str) -> String {
    let senza_marcatori = firma
        .replace("%<", "")
        .replace("%>", "")
        .replace("%|", "");
    let mut out = String::with_capacity(senza_marcatori.len());
    let mut chars = senza_marcatori.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            while chars.peek().is_some_and(|n| n.is_ascii_alphanumeric()) {
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Indice del carattere che chiude il gruppo aperto in `inizio` (con annidamento).
fn chiude_gruppo(c: &[char], inizio: usize, apri: char, chiudi: char) -> Option<usize> {
    let mut profondita = 0usize;
    for (i, &ch) in c.iter().enumerate().skip(inizio) {
        if ch == apri {
            profondita += 1;
        } else if ch == chiudi {
            profondita -= 1;
            if profondita == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// Da una firma `.cwl` ricava il testo da inserire e la posizione del cursore (caratteri dalla
/// fine). Argomenti obbligatori -> `{}`; opzionali `[...]` e overlay `<...>` omessi; marcatore
/// `%|` = posizione esplicita del cursore. Per `\begin{x}`/`\end{x}` letterali il nome resta.
fn costruisci_inserimento(firma: &str, chiave: &str) -> (String, usize) {
    let c: Vec<char> = firma.chars().collect();
    let tiene_primo_argomento = chiave.starts_with("\\begin{") || chiave.starts_with("\\end{");
    let mut out = String::new();
    let mut marcatore: Option<usize> = None;
    let mut primo_argomento = true;
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '%' if c.get(i + 1) == Some(&'|') => {
                marcatore = Some(out.chars().count());
                i += 2;
            }
            '{' => match chiude_gruppo(&c, i, '{', '}') {
                Some(j) => {
                    if primo_argomento && tiene_primo_argomento {
                        let interno: String = c[i + 1..j].iter().collect();
                        out.push('{');
                        out.push_str(&interno.replace("%<", "").replace("%>", ""));
                        out.push('}');
                    } else {
                        out.push_str("{}");
                    }
                    primo_argomento = false;
                    i = j + 1;
                }
                None => {
                    out.extend(&c[i..]);
                    break;
                }
            },
            '[' => match chiude_gruppo(&c, i, '[', ']') {
                Some(j) => i = j + 1,
                None => {
                    out.extend(&c[i..]);
                    break;
                }
            },
            '<' => match c[i..].iter().position(|&x| x == '>') {
                Some(d) => i += d + 1,
                None => {
                    out.push('<');
                    i += 1;
                }
            },
            altro => {
                out.push(altro);
                i += 1;
            }
        }
    }
    let totale = out.chars().count();
    let indietro = match marcatore {
        Some(m) => totale - m,
        None => out
            .chars()
            .position(|ch| ch == '{')
            .map_or(0, |p| totale - p - 1),
    };
    (out, indietro)
}

// ------------------------------------------------------------------------------ flag

fn spec_valida(spec: &str) -> bool {
    let Some(primo) = spec.chars().next() else {
        return false;
    };
    !primo.is_ascii_digit()
        && spec
            .chars()
            .all(|c| c.is_alphanumeric() || "*,:@_-/\\".contains(c))
}

/// Separa firma e specifica dopo l'ultimo `#` valido. `\#` (backslash dispari) e i `#1` dei
/// parametri (`\newcommand{\x}[1]{#1}`) non sono separatori.
fn separa_flag(riga: &str) -> (&str, Option<&str>) {
    for (i, c) in riga.char_indices().rev() {
        if c != '#' {
            continue;
        }
        let backslash = riga[..i].chars().rev().take_while(|&b| b == '\\').count();
        if backslash % 2 == 1 {
            continue;
        }
        let spec = &riga[i + 1..];
        if spec_valida(spec) {
            return (&riga[..i], Some(spec));
        }
    }
    (riga, None)
}

#[derive(Default)]
struct Flag {
    zones: ZoneMask,
    env: Option<String>,
    internal: bool,
    weight: Option<u8>,
    avvisi: Vec<String>,
}

fn analizza_flag(spec: &str) -> Flag {
    let mut f = Flag::default();
    let mut flag = spec;
    if let Some(at) = spec.rfind('@') {
        let cifre = &spec[at + 1..];
        if !cifre.is_empty() && cifre.bytes().all(|b| b.is_ascii_digit()) {
            match cifre.parse::<u32>() {
                Ok(v) => {
                    if v > 100 {
                        f.avvisi.push(format!("peso {v} oltre 100: ridotto a 100"));
                    }
                    f.weight = Some(v.min(100) as u8);
                }
                Err(_) => f.avvisi.push(format!("peso non valido: {cifre}")),
            }
            flag = &spec[..at];
        }
    }
    for parte in flag.split(',') {
        let parte = parte.trim();
        // `#\math`, `#\array`...: dichiarano il tipo di contenuto dell'ambiente (TeXstudio).
        // La compatibilita' degli ambienti con la zona e' decisa dal ranker (`env_kind`).
        if parte.starts_with('\\') {
            continue;
        }
        if let Some(nome) = parte.strip_prefix("env:") {
            if nome.is_empty() {
                f.avvisi.push("flag env: senza nome".to_string());
            } else {
                f.env = Some(nome.to_string());
            }
            continue;
        }
        for ch in parte.chars() {
            match ch {
                '*' => f.internal = true,
                'm' => f.zones.math = true,
                'n' => f.zones.body = true,
                'p' => f.zones.preamble = true,
                _ => {}
            }
        }
    }
    f
}

fn analizza_voce(
    riga: &str,
    numero: usize,
    pacchetto: Option<&str>,
    avvisi: &mut Vec<FileWarning>,
) -> Option<DictEntry> {
    let (firma, spec) = separa_flag(riga);
    let firma = firma.trim();
    if firma.len() <= 1 {
        avvisi.push(FileWarning {
            line: numero,
            message: "comando vuoto".to_string(),
        });
        return None;
    }
    let flag = spec.map(analizza_flag).unwrap_or_default();
    for a in flag.avvisi {
        avvisi.push(FileWarning {
            line: numero,
            message: a,
        });
    }
    let label = pulisci_etichetta(firma);
    let key = command_key(&label);
    let (insert_text, cursor_back) = costruisci_inserimento(firma, &key);
    let defines_env = key
        .strip_prefix("\\begin{")
        .or_else(|| key.strip_prefix("\\end{"))
        .and_then(|r| r.strip_suffix('}'))
        .map(str::to_string);
    let weight = flag
        .weight
        .unwrap_or(if flag.internal { PESO_INTERNO } else { PESO_PREDEFINITO });
    Some(DictEntry {
        key,
        label,
        insert_text,
        cursor_back,
        weight,
        zones: flag.zones,
        env: flag.env,
        internal: flag.internal,
        package: pacchetto.map(str::to_string),
        defines_env,
    })
}

/// Legge un dizionario. Righe non valide o sconosciute sono ignorate (con avviso quando utile):
/// un `.cwl` esterno non deve mai impedire l'avvio. I blocchi `#keyvals:` ... `#endkeyvals`
/// (valori di chiavi, non comandi) sono saltati.
pub fn parse_cwl(testo: &str, pacchetto: Option<&str>) -> CwlDictionary {
    let mut dizionario = CwlDictionary::default();
    let mut in_keyvals = false;
    for (i, grezza) in testo.lines().enumerate() {
        let numero = i + 1;
        let riga = grezza.trim();
        if riga.is_empty() {
            continue;
        }
        if in_keyvals {
            if riga.starts_with("#endkeyvals") {
                in_keyvals = false;
            }
            continue;
        }
        if let Some(resto) = riga.strip_prefix('#') {
            if resto.starts_with("keyvals:") {
                in_keyvals = true;
            } else if let Some(nome) = resto.strip_prefix("include:") {
                let nome = nome.trim();
                if !nome.is_empty() {
                    dizionario.includes.push(nome.to_string());
                }
            }
            continue;
        }
        if !riga.starts_with('\\') {
            continue;
        }
        if let Some(voce) = analizza_voce(riga, numero, pacchetto, &mut dizionario.warnings) {
            dizionario.entries.push(voce);
        }
    }
    if in_keyvals {
        dizionario.warnings.push(FileWarning {
            line: testo.lines().count(),
            message: "blocco #keyvals non chiuso".to_string(),
        });
    }
    dizionario
}

/// Decodifica un `.cwl`: UTF-8 se valido, altrimenti Latin-1 (alcuni file storici di TeXstudio),
/// dove ogni byte e' il codice Unicode corrispondente. Cosi' una lettera accentata in un commento
/// non altera il resto del file. Un BOM UTF-8 iniziale e' rimosso.
pub fn decode_cwl_bytes(byte: &[u8]) -> String {
    let byte = byte.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(byte);
    match std::str::from_utf8(byte) {
        Ok(s) => s.to_string(),
        Err(_) => byte.iter().map(|&b| b as char).collect(),
    }
}

/// Legge un dizionario da file (vedi [`decode_cwl_bytes`] per la codifica).
pub fn load_dictionary(path: &Path) -> Result<CwlDictionary, ConfigError> {
    let byte = std::fs::read(path).map_err(|e| ConfigError::io(path, &e))?;
    let testo = decode_cwl_bytes(&byte);
    let pacchetto = path.file_stem().and_then(|s| s.to_str());
    Ok(parse_cwl(&testo, pacchetto))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn una(riga: &str) -> DictEntry {
        let d = parse_cwl(riga, Some("test"));
        assert_eq!(d.entries.len(), 1, "voci per {riga:?}: {d:?}");
        d.entries.into_iter().next().unwrap()
    }

    #[test]
    fn chiavi_canoniche() {
        assert_eq!(command_key("\\frac{num}{den}"), "\\frac");
        assert_eq!(command_key("\\section*{title}"), "\\section*");
        assert_eq!(command_key("\\section"), "\\section");
        assert_eq!(command_key("\\\\[length]"), "\\\\");
        assert_eq!(command_key("\\,"), "\\,");
        assert_eq!(command_key("\\#"), "\\#");
        assert_eq!(command_key("\\@ifnextchar"), "\\@ifnextchar");
        assert_eq!(command_key("\\"), "\\");
        assert_eq!(command_key("section"), "section");
        assert_eq!(command_key("  \\alpha  "), "\\alpha");
    }

    #[test]
    fn chiavi_di_begin_e_end() {
        assert_eq!(command_key("\\begin{tabular}[pos]{cols}"), "\\begin{tabular}");
        assert_eq!(command_key("\\end{align*}"), "\\end{align*}");
        assert_eq!(command_key("\\begin{env}"), "\\begin");
        assert_eq!(command_key("\\begin{%<env%>}"), "\\begin");
        assert_eq!(command_key("\\begin"), "\\begin");
        assert_eq!(command_key("\\beginx{tabular}"), "\\beginx");
    }

    #[test]
    fn voce_con_flag_matematica_e_peso() {
        let e = una("\\frac{num}{den}#m@90");
        assert_eq!(e.key, "\\frac");
        assert_eq!(e.label, "\\frac{num}{den}");
        assert_eq!(e.insert_text, "\\frac{}{}");
        assert_eq!(e.cursor_back, 3);
        assert_eq!(e.weight, 90);
        assert_eq!(e.zones.single(), Some(DocumentZone::Math));
        assert_eq!(e.package.as_deref(), Some("test"));
        assert!(!e.internal);
    }

    #[test]
    fn voce_di_preambolo() {
        let e = una("\\usepackage{package}#p@95");
        assert_eq!(e.insert_text, "\\usepackage{}");
        assert_eq!(e.cursor_back, 1);
        assert!(e.zones.preamble_only());
        assert_eq!(e.weight, 95);
    }

    #[test]
    fn voce_di_testo() {
        let e = una("\\section{title}#n@95");
        assert_eq!(e.zones.single(), Some(DocumentZone::BodyText));
    }

    #[test]
    fn voce_con_ambiente() {
        let e = una("\\hline#env:tabular@90");
        assert_eq!(e.env.as_deref(), Some("tabular"));
        assert_eq!(e.weight, 90);
        assert!(e.zones.is_any());
        assert_eq!(e.insert_text, "\\hline");
        assert_eq!(e.cursor_back, 0);
    }

    #[test]
    fn voce_interna_ha_peso_basso_ma_il_peso_esplicito_vince() {
        let e = una("\\internalmacro#*");
        assert!(e.internal);
        assert_eq!(e.weight, PESO_INTERNO);
        let e = una("\\internalmacro#*@40");
        assert_eq!(e.weight, 40);
    }

    #[test]
    fn voce_senza_flag() {
        let e = una("\\alpha");
        assert_eq!(e.weight, PESO_PREDEFINITO);
        assert!(e.zones.is_any());
        assert_eq!(una("\\alpha#m").weight, PESO_PREDEFINITO);
    }

    #[test]
    fn flag_combinate_e_sconosciute() {
        let e = una("\\foo#mn,S,r");
        assert!(e.zones.math && e.zones.body && !e.zones.preamble);
        assert_eq!(e.zones.single(), None);
        let e = una("\\foo#m,env:array@70");
        assert!(e.zones.math);
        assert_eq!(e.env.as_deref(), Some("array"));
        assert_eq!(e.weight, 70);
    }

    #[test]
    fn peso_oltre_cento_e_ridotto_con_avviso() {
        let d = parse_cwl("\\foo#m@250\n", None);
        assert_eq!(d.entries[0].weight, 100);
        assert_eq!(d.warnings.len(), 1);
        assert_eq!(d.warnings[0].line, 1);
    }

    #[test]
    fn argomenti_opzionali_omessi_dall_inserimento() {
        let e = una("\\section[short title]{title}");
        assert_eq!(e.label, "\\section[short title]{title}");
        assert_eq!(e.insert_text, "\\section{}");
        let e = una("\\usepackage[options]{package}#p");
        assert_eq!(e.insert_text, "\\usepackage{}");
        let e = una("\\frametitle<overlay>{title}");
        assert_eq!(e.insert_text, "\\frametitle{}");
    }

    #[test]
    fn segnaposto_percent_angolare_e_marcatore_del_cursore() {
        let e = una("\\textbf{%<testo%>}");
        assert_eq!(e.label, "\\textbf{testo}");
        assert_eq!(e.insert_text, "\\textbf{}");
        let e = una("\\foo{%<a%>}%|");
        assert_eq!(e.insert_text, "\\foo{}");
        assert_eq!(e.cursor_back, 0);
        let e = una("\\foo{x}%|{y}");
        assert_eq!(e.insert_text, "\\foo{}{}");
        assert_eq!(e.cursor_back, 2);
    }

    #[test]
    fn il_diesis_dei_parametri_non_e_un_separatore() {
        let e = una("\\newcommand{\\cmd}[1]{#1}");
        assert_eq!(e.key, "\\newcommand");
        assert_eq!(e.insert_text, "\\newcommand{}{}");
        assert_eq!(e.weight, PESO_PREDEFINITO);
    }

    #[test]
    fn backslash_diesis_e_un_comando() {
        let e = una("\\#");
        assert_eq!(e.key, "\\#");
        assert_eq!(e.weight, PESO_PREDEFINITO);
        let e = una("\\\\#m");
        assert_eq!(e.key, "\\\\");
        assert_eq!(e.zones.single(), Some(DocumentZone::Math));
    }

    #[test]
    fn dichiarazioni_di_ambiente() {
        let e = una("\\begin{tabular}[pos]{cols}#n");
        assert_eq!(e.defines_env.as_deref(), Some("tabular"));
        assert_eq!(e.insert_text, "\\begin{tabular}{}");
        let e = una("\\begin{env}");
        assert_eq!(e.defines_env, None);
        assert_eq!(e.insert_text, "\\begin{}");
        assert_eq!(e.cursor_back, 1);
        let e = una("\\begin{%<environment%>}");
        assert_eq!(e.defines_env, None);
    }

    #[test]
    fn asterisco_fa_parte_della_chiave() {
        let e = una("\\section*{title}");
        assert_eq!(e.key, "\\section*");
        assert_eq!(e.insert_text, "\\section*{}");
    }

    #[test]
    fn commenti_include_e_keyvals() {
        let testo = "# commento\n#include:amsmath\n#include: graphicx \n\\includegraphics[keyvals]{file}\n#keyvals:\\includegraphics\nwidth=\n\\non_un_comando\n#endkeyvals\nparola libera\n\\foo\n";
        let d = parse_cwl(testo, None);
        assert_eq!(d.includes, vec!["amsmath".to_string(), "graphicx".to_string()]);
        let chiavi: Vec<&str> = d.entries.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(chiavi, vec!["\\includegraphics", "\\foo"]);
        assert!(d.warnings.is_empty());
    }

    #[test]
    fn keyvals_non_chiuso_da_un_avviso() {
        let d = parse_cwl("\\a\n#keyvals:\\a\nx=\n", None);
        assert_eq!(d.entries.len(), 1);
        assert_eq!(d.warnings.len(), 1);
    }

    #[test]
    fn fine_riga_windows_e_righe_vuote() {
        let d = parse_cwl("\\a#m\r\n\r\n\\b#p\r\n", None);
        assert_eq!(d.entries.len(), 2);
        assert_eq!(d.entries[1].key, "\\b");
        assert!(d.entries[1].zones.preamble_only());
    }

    #[test]
    fn comando_vuoto_e_ignorato() {
        let d = parse_cwl("\\#m\n", None);
        // `\#m`: il `#` e' escapato, quindi e' il comando `\#` seguito da `m`.
        assert_eq!(d.entries.len(), 1);
        let d = parse_cwl("\\\n", None);
        assert!(d.entries.is_empty());
        assert_eq!(d.warnings.len(), 1);
    }

    #[test]
    fn maschera_delle_zone() {
        let m = ZoneMask {
            math: true,
            ..ZoneMask::default()
        };
        assert!(m.contains(DocumentZone::Math));
        assert!(!m.contains(DocumentZone::BodyText));
        assert!(m.contains(DocumentZone::Comment));
        assert!(ZoneMask::default().contains(DocumentZone::Preamble));
        let due = ZoneMask {
            math: true,
            body: true,
            ..ZoneMask::default()
        };
        assert_eq!(due.single(), None);
        assert!(!due.preamble_only());
    }

    #[test]
    fn caricamento_da_file_con_byte_non_utf8() {
        let dir = std::env::temp_dir().join(format!("telchar_cwl_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("latin.cwl");
        std::fs::write(&file, b"\\foo#m\n\\caff\xe8\n").unwrap();
        let d = load_dictionary(&file).unwrap();
        assert_eq!(d.entries.len(), 2);
        assert_eq!(d.entries[0].package.as_deref(), Some("latin"));
        assert!(load_dictionary(&dir.join("non_esiste.cwl")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodifica_latin1_e_utf8() {
        assert_eq!(decode_cwl_bytes(b"caff\xe8"), "caff\u{e8}");
        assert_eq!(decode_cwl_bytes("caff\u{e8}".as_bytes()), "caff\u{e8}");
        assert_eq!(decode_cwl_bytes(b"\xef\xbb\xbf\\foo"), "\\foo");
        // Un commento Latin-1 non altera le voci seguenti.
        let testo = decode_cwl_bytes(b"# perch\xe9 si\n\\begin{cases}#m\n");
        let d = parse_cwl(&testo, None);
        assert_eq!(d.entries.len(), 1);
        assert_eq!(d.entries[0].defines_env.as_deref(), Some("cases"));
    }

    #[test]
    fn flag_di_texstudio_con_backslash_non_rompono_la_voce() {
        let e = una("\\begin{equation}#\\math");
        assert_eq!(e.key, "\\begin{equation}");
        assert_eq!(e.defines_env.as_deref(), Some("equation"));
        assert_eq!(e.insert_text, "\\begin{equation}");
        assert!(e.zones.is_any());
        let e = una("\\begin{array}{cols}#\\array");
        assert_eq!(e.defines_env.as_deref(), Some("array"));
        assert_eq!(e.label, "\\begin{array}{cols}");
    }

    #[test]
    fn annotazioni_di_tipo_di_texstudio_tolte_dall_etichetta() {
        let e = una("\\includegraphics[options%keyvals]{file%file}#g");
        assert_eq!(e.label, "\\includegraphics[options]{file}");
        assert_eq!(e.insert_text, "\\includegraphics{}");
        let e = una("\\ref{key%labeluse}#r");
        assert_eq!(e.label, "\\ref{key}");
    }

    #[test]
    fn ambienti_matematici_di_amsmath() {
        let d = parse_cwl(
            "\\begin{cases}#m\n\\end{cases}#m\n\\begin{Bmatrix}\n\\begin{bmatrix}\n",
            Some("amsmath"),
        );
        let envs: Vec<&str> = d
            .entries
            .iter()
            .filter_map(|e| e.defines_env.as_deref())
            .collect();
        assert_eq!(envs, vec!["cases", "cases", "Bmatrix", "bmatrix"]);
    }
}

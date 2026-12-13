//! Layer 2 dell'importazione temi: verifica di compatibilita' tramite intestazione schema
//! (`# telchar-theme: v1`) e conversione una tantum di temi esterni (TOML senza intestazione
//! o temi colore VS Code `.json`/`.jsonc`) nel formato nativo canonico di Telchar.

use crate::theme::{EditorTheme, RgbColor, RgbaColor, THEME_SCHEMA_HEADER};
use std::fmt;

/// Modalita' con cui un tema e' stato acquisito.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeImportKind {
    /// Il file conteneva gia' la riga di verifica `# telchar-theme: v1` ed era valido.
    DirectCompatible,
    /// Il file era in un formato compatibile o esterno (es. VS Code JSON) ed e' stato convertito.
    Converted,
}

/// Risultato della pipeline di validazione/conversione, pronto per essere scritto su disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedTheme {
    pub theme: EditorTheme,
    /// Contenuto TOML canonico con riga di verifica in testa (`# telchar-theme: v1`).
    pub canonical_toml: String,
    pub kind: ThemeImportKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeImportError {
    EmptyInput,
    IncompatibleSchema(String),
    ConversionFailed(String),
    SerializationFailed(String),
}

impl fmt::Display for ThemeImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ThemeImportError::EmptyInput => write!(f, "il file del tema e' vuoto"),
            ThemeImportError::IncompatibleSchema(m) => {
                write!(f, "schema tema Telchar non compatibile: {m}")
            }
            ThemeImportError::ConversionFailed(m) => {
                write!(f, "impossibile convertire il tema: {m}")
            }
            ThemeImportError::SerializationFailed(m) => {
                write!(f, "errore nella serializzazione del tema: {m}")
            }
        }
    }
}

impl std::error::Error for ThemeImportError {}

/// Converte un nome arbitrario (es. `"Monokai Pro (Dark)"`) in un identificativo stabile
/// adatto anche come nome file (`"monokai-pro-dark"`).
pub fn slugify_theme_id(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "imported-theme".to_string()
    } else {
        out
    }
}

/// Verifica se la prima riga non vuota del contenuto e' la riga di verifica schema v1.
pub fn has_compatible_header(raw: &str) -> bool {
    let stripped = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    stripped
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .is_some_and(|first| first == THEME_SCHEMA_HEADER)
}

#[derive(serde::Deserialize)]
struct SingleThemeTable {
    theme: EditorTheme,
}

/// Analizza `raw_content` ed estrae uno o piu' temi normalizzati e serializzati con `# telchar-theme: v1`:
/// 1. Se presenta `# telchar-theme: v1`, lo valida direttamente come tema nativo Telchar.
/// 2. Altrimenti tenta la conversione da:
///    - tema TOML Telchar standalone senza intestazione (`id`, `name`, `[surface]`, `[syntax]`);
///    - tabella singola `[theme]` (`[theme.surface]`, `[theme.syntax]`);
///    - uno o piu' blocchi `[[theme]]` in stile `telchar.toml`;
///    - tema colore VS Code (`.json` / `.jsonc`).
pub fn import_all_and_normalize(
    raw_content: &str,
    fallback_stem: &str,
) -> Result<Vec<ImportedTheme>, ThemeImportError> {
    let content = raw_content.strip_prefix('\u{feff}').unwrap_or(raw_content);
    if content.trim().is_empty() {
        return Err(ThemeImportError::EmptyInput);
    }

    if has_compatible_header(content) {
        let mut theme: EditorTheme = toml::from_str(content)
            .map_err(|e| ThemeImportError::IncompatibleSchema(e.to_string().replace('\n', " ")))?;
        normalizza_metadati(&mut theme, fallback_stem);
        let canonical_toml = theme
            .to_native_toml()
            .map_err(ThemeImportError::SerializationFailed)?;
        return Ok(vec![ImportedTheme {
            theme,
            canonical_toml,
            kind: ThemeImportKind::DirectCompatible,
        }]);
    }

    // Tentativo A1: tema TOML standalone senza riga di verifica in testa.
    if let Ok(mut theme) = toml::from_str::<EditorTheme>(content) {
        normalizza_metadati(&mut theme, fallback_stem);
        let canonical_toml = theme
            .to_native_toml()
            .map_err(ThemeImportError::SerializationFailed)?;
        return Ok(vec![ImportedTheme {
            theme,
            canonical_toml,
            kind: ThemeImportKind::Converted,
        }]);
    }

    // Tentativo A2: tabella singola `[theme]` (`[theme.surface]`, `[theme.syntax]`).
    if let Ok(SingleThemeTable { mut theme }) = toml::from_str::<SingleThemeTable>(content) {
        normalizza_metadati(&mut theme, fallback_stem);
        let canonical_toml = theme
            .to_native_toml()
            .map_err(ThemeImportError::SerializationFailed)?;
        return Ok(vec![ImportedTheme {
            theme,
            canonical_toml,
            kind: ThemeImportKind::Converted,
        }]);
    }

    // Tentativo A3: uno o piu' blocchi `[[theme]]` (es. estratti da `telchar.toml`).
    let errore_toml = match toml::from_str::<crate::settings::SettingsFile>(content) {
        Ok(settings_file) => {
            if !settings_file.themes.is_empty() {
                let totale = settings_file.themes.len();
                let mut risultati = Vec::with_capacity(totale);
                for (idx, mut theme) in settings_file.themes.into_iter().enumerate() {
                    let stem_corrente = if totale == 1 {
                        fallback_stem.to_string()
                    } else {
                        format!("{fallback_stem}-{}", idx + 1)
                    };
                    normalizza_metadati(&mut theme, &stem_corrente);
                    let canonical_toml = theme
                        .to_native_toml()
                        .map_err(ThemeImportError::SerializationFailed)?;
                    risultati.push(ImportedTheme {
                        theme,
                        canonical_toml,
                        kind: ThemeImportKind::Converted,
                    });
                }
                return Ok(risultati);
            }
            Some("nessuna definizione tema trovata nel file TOML (attese sezioni [surface]/[syntax] oppure almeno un blocco [[theme]])".to_string())
        }
        Err(err) => Some(format!("TOML non valido: {}", err.to_string().replace('\n', " "))),
    };

    // Tentativo B: tema colore VS Code (JSON / JSONC), solo se il contenuto inizia come oggetto JSON `{ ... }`.
    if inizia_come_oggetto_json(content) {
        let mut theme = convert_vscode_theme_json(content, fallback_stem)?;
        normalizza_metadati(&mut theme, fallback_stem);
        let canonical_toml = theme
            .to_native_toml()
            .map_err(ThemeImportError::SerializationFailed)?;
        return Ok(vec![ImportedTheme {
            theme,
            canonical_toml,
            kind: ThemeImportKind::Converted,
        }]);
    }

    Err(ThemeImportError::ConversionFailed(
        errore_toml.unwrap_or_else(|| {
            "formato non riconosciuto (atteso tema TOML Telchar o JSON VS Code)".to_string()
        }),
    ))
}

/// Variante a singolo risultato di [`import_all_and_normalize`] (restituisce il primo tema trovato).
pub fn import_and_normalize(
    raw_content: &str,
    fallback_stem: &str,
) -> Result<ImportedTheme, ThemeImportError> {
    import_all_and_normalize(raw_content, fallback_stem)?
        .into_iter()
        .next()
        .ok_or(ThemeImportError::EmptyInput)
}

fn inizia_come_oggetto_json(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i..i + 2) == Some(b"//") {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if bytes.get(i..i + 2) == Some(b"/*") {
            i += 2;
            while i + 1 < bytes.len() && &bytes[i..i + 2] != b"*/" {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            break;
        }
    }
    bytes.get(i) == Some(&b'{')
}

fn normalizza_metadati(theme: &mut EditorTheme, fallback_stem: &str) {
    let fallback_clean = fallback_stem.trim();
    if theme.name.trim().is_empty() {
        theme.name = if fallback_clean.is_empty() {
            "Tema Importato".to_string()
        } else {
            fallback_clean.to_string()
        };
    }
    if theme.id.trim().is_empty() {
        let base = if fallback_clean.is_empty() {
            theme.name.as_str()
        } else {
            fallback_clean
        };
        theme.id = slugify_theme_id(base);
    } else {
        theme.id = slugify_theme_id(&theme.id);
    }
}

// ----------------------------------------------------------------------------- Convertitore VS Code JSON/JSONC

fn convert_vscode_theme_json(
    raw: &str,
    fallback_stem: &str,
) -> Result<EditorTheme, ThemeImportError> {
    let root = JsonParser::new(raw)
        .parse_root()
        .map_err(ThemeImportError::ConversionFailed)?;

    let obj = root
        .as_object()
        .ok_or_else(|| ThemeImportError::ConversionFailed("il documento JSON non e' un oggetto".into()))?;

    let nome_json = get_str_ci(obj, "name")
        .or_else(|| get_str_ci(obj, "label"))
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let colors_obj = get_val_ci(obj, "colors").and_then(JsonVal::as_object);
    let token_colors = get_val_ci(obj, "tokenColors").and_then(JsonVal::as_array);

    if colors_obj.is_none() && token_colors.is_none() {
        return Err(ThemeImportError::ConversionFailed(
            "formato non riconosciuto (mancano intestazione telchar-theme e sezioni colors/tokenColors)"
                .into(),
        ));
    }

    let bg_color = colors_obj
        .and_then(|c| find_hex_rgb(c, &["editor.background", "background"]))
        .unwrap_or_else(|| {
            if is_light_type(get_str_ci(obj, "type")) {
                EditorTheme::texstudio_classic().surface.background
            } else {
                EditorTheme::texstudio_dark().surface.background
            }
        });

    let is_dark = match get_str_ci(obj, "type").map(|s| s.trim().to_ascii_lowercase()) {
        Some(t) if t == "light" || t == "hclight" => false,
        Some(t) if t == "dark" || t == "hcdark" => true,
        _ => bg_color.perceived_luminance() < 128.0,
    };

    let mut tema = if is_dark {
        EditorTheme::texstudio_dark()
    } else {
        EditorTheme::texstudio_classic()
    };

    let nome_finale = nome_json
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            if fallback_stem.trim().is_empty() {
                "Tema VS Code".to_string()
            } else {
                fallback_stem.trim().to_string()
            }
        });
    tema.id = slugify_theme_id(&nome_finale);
    tema.name = nome_finale;
    tema.surface.background = bg_color;

    if let Some(c) = colors_obj {
        if let Some(fg) = find_hex_rgb(c, &["editor.foreground", "foreground"]) {
            tema.surface.foreground = fg;
        }
        if let Some(mut sel) = find_hex_rgba(
            c,
            &[
                "editor.selectionBackground",
                "editor.inactiveSelectionBackground",
                "selection.background",
            ],
        ) {
            if sel.a == 0xFF {
                sel.a = 0x88;
            }
            tema.surface.selection = sel;
        }
        if let Some(gutter) = find_hex_rgb(
            c,
            &[
                "editorLineNumber.foreground",
                "editorGutter.foreground",
                "descriptionForeground",
            ],
        ) {
            tema.surface.gutter_foreground = gutter;
        }
        if let Some(border) = find_hex_rgb(
            c,
            &[
                "editorGroup.border",
                "panel.border",
                "contrastBorder",
                "widget.border",
            ],
        ) {
            tema.surface.border = border;
        }
    }

    if let Some(tokens) = token_colors {
        let mut command_trovato = None;
        let mut keyword_trovato = None;
        let mut type_trovato = None;
        let mut string_trovato = None;

        for entry in tokens {
            let Some(entry_obj) = entry.as_object() else {
                continue;
            };
            let Some(settings_obj) = get_val_ci(entry_obj, "settings").and_then(JsonVal::as_object) else {
                continue;
            };
            let Some(fg_str) = get_str_ci(settings_obj, "foreground") else {
                continue;
            };
            let Ok(colore) = RgbColor::from_hex_str(fg_str) else {
                continue;
            };
            let scopes = extract_scopes(get_val_ci(entry_obj, "scope"));
            if scopes.is_empty() {
                continue;
            }

            if scope_matches(&scopes, &["comment"]) {
                tema.syntax.comment = colore;
            }
            if scope_matches(&scopes, &["keyword.control", "keyword"]) {
                keyword_trovato = Some(colore);
                tema.syntax.env_command = colore;
                tema.syntax.structure_command = colore;
            }
            if scope_matches(
                &scopes,
                &[
                    "entity.name.type",
                    "support.class",
                    "storage.type",
                    "variable.parameter",
                ],
            ) {
                type_trovato = Some(colore);
                tema.syntax.env_name = colore;
            }
            if scope_matches(&scopes, &["support.function", "entity.name.function"]) {
                command_trovato = Some(colore);
                tema.syntax.command = colore;
            }
            if scope_matches(&scopes, &["string", "constant.numeric", "markup.inline.raw"]) {
                string_trovato = Some(colore);
                tema.syntax.math_text = colore;
            }
            if scope_matches(&scopes, &["keyword.operator", "punctuation.definition.math"]) {
                tema.syntax.math_delimiter = colore;
            }
            if scope_matches(&scopes, &["constant.character.escape", "constant.other"]) {
                tema.syntax.line_break = colore;
                tema.syntax.special_char = colore;
            }
            if scope_matches(&scopes, &["punctuation.section", "meta.brace", "punctuation"]) {
                tema.syntax.braces = colore;
            }
        }

        if let Some(cmd) = command_trovato.or(keyword_trovato) {
            tema.syntax.command = cmd;
            tema.syntax.math_command = type_trovato.unwrap_or(cmd);
        } else if let Some(s) = string_trovato {
            tema.syntax.math_command = s;
        }
    }

    Ok(tema)
}

fn is_light_type(t: Option<&str>) -> bool {
    matches!(
        t.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("light") | Some("hclight")
    )
}

fn find_hex_rgb(obj: &[(String, JsonVal)], keys: &[&str]) -> Option<RgbColor> {
    for k in keys {
        if let Some(val) = get_str_ci(obj, k) {
            if let Ok(c) = RgbColor::from_hex_str(val) {
                return Some(c);
            }
        }
    }
    None
}

fn find_hex_rgba(obj: &[(String, JsonVal)], keys: &[&str]) -> Option<RgbaColor> {
    for k in keys {
        if let Some(val) = get_str_ci(obj, k) {
            if let Ok(c) = RgbaColor::from_hex_str(val) {
                return Some(c);
            }
        }
    }
    None
}

fn extract_scopes(val: Option<&JsonVal>) -> Vec<String> {
    match val {
        Some(JsonVal::Str(s)) => s
            .split(',')
            .map(|p| p.trim().to_ascii_lowercase())
            .filter(|p| !p.is_empty())
            .collect(),
        Some(JsonVal::Array(arr)) => arr
            .iter()
            .filter_map(|v| match v {
                JsonVal::Str(s) => Some(s.trim().to_ascii_lowercase()),
                _ => None,
            })
            .filter(|p| !p.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn scope_matches(scopes: &[String], targets: &[&str]) -> bool {
    scopes.iter().any(|s| {
        targets
            .iter()
            .any(|t| s == t || s.starts_with(&format!("{t}.")))
    })
}

fn get_val_ci<'a>(obj: &'a [(String, JsonVal)], key: &str) -> Option<&'a JsonVal> {
    obj.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

fn get_str_ci<'a>(obj: &'a [(String, JsonVal)], key: &str) -> Option<&'a str> {
    match get_val_ci(obj, key) {
        Some(JsonVal::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

// ----------------------------------------------------------------------------- Parser JSON/JSONC minimale (zero dipendenze)

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool,
    Number,
    Str(String),
    Array(Vec<JsonVal>),
    Object(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn as_object(&self) -> Option<&[(String, JsonVal)]> {
        match self {
            JsonVal::Object(entries) => Some(entries),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Array(items) => Some(items),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            src: input.as_bytes(),
            pos: 0,
        }
    }

    fn parse_root(&mut self) -> Result<JsonVal, String> {
        self.skip_ws_and_comments()?;
        let val = self.parse_value()?;
        self.skip_ws_and_comments()?;
        if self.pos != self.src.len() {
            return Err("caratteri imprevisti dopo la radice JSON".into());
        }
        Ok(val)
    }

    fn skip_ws_and_comments(&mut self) -> Result<(), String> {
        loop {
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
            if self.pos + 1 < self.src.len()
                && self.src[self.pos] == b'/'
                && self.src[self.pos + 1] == b'/'
            {
                self.pos += 2;
                while self.pos < self.src.len() && self.src[self.pos] != b'\n' {
                    self.pos += 1;
                }
                continue;
            }
            if self.pos + 1 < self.src.len()
                && self.src[self.pos] == b'/'
                && self.src[self.pos + 1] == b'*'
            {
                self.pos += 2;
                let mut chiuso = false;
                while self.pos + 1 < self.src.len() {
                    if self.src[self.pos] == b'*' && self.src[self.pos + 1] == b'/' {
                        self.pos += 2;
                        chiuso = true;
                        break;
                    }
                    self.pos += 1;
                }
                if !chiuso {
                    return Err("commento /* non chiuso nel JSON".into());
                }
                continue;
            }
            break;
        }
        Ok(())
    }

    fn parse_value(&mut self) -> Result<JsonVal, String> {
        self.skip_ws_and_comments()?;
        let Some(&b) = self.src.get(self.pos) else {
            return Err("fine inattesa dell'input JSON".into());
        };
        match b {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => self.parse_string().map(JsonVal::Str),
            b't' => self.parse_literal(b"true", JsonVal::Bool),
            b'f' => self.parse_literal(b"false", JsonVal::Bool),
            b'n' => self.parse_literal(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            other => Err(format!("token JSON non valido: '{}'", other as char)),
        }
    }

    fn parse_literal(&mut self, lit: &[u8], val: JsonVal) -> Result<JsonVal, String> {
        if self.src.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err("letterale JSON non valido".into())
        }
    }

    fn parse_number(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        if self.src.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.src.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if matches!(self.src.get(self.pos), Some(&b'e') | Some(&b'E')) {
            self.pos += 1;
            if matches!(self.src.get(self.pos), Some(&b'+') | Some(&b'-')) {
                self.pos += 1;
            }
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.pos == start {
            return Err("numero JSON non valido".into());
        }
        Ok(JsonVal::Number)
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.src.get(self.pos) != Some(&b'"') {
            return Err("attesa stringa JSON".into());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let Some(&esc) = self.src.get(self.pos) else {
                    return Err("escape JSON incompleto".into());
                };
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_u16_hex()?;
                        if (0xD800..=0xDBFF).contains(&code)
                            && self.src.get(self.pos..self.pos + 2) == Some(b"\\u")
                        {
                            self.pos += 2;
                            let low = self.parse_u16_hex()?;
                            if let Some(Ok(ch)) = std::char::decode_utf16([code, low]).next() {
                                out.push(ch);
                            }
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        }
                    }
                    other => out.push(other as char),
                }
            } else {
                let s = std::str::from_utf8(&self.src[self.pos..])
                    .map_err(|_| "sequenza UTF-8 non valida nel JSON".to_string())?;
                let ch = s.chars().next().unwrap();
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err("stringa JSON non chiusa".into())
    }

    fn parse_u16_hex(&mut self) -> Result<u16, String> {
        let slice = self
            .src
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| "sequenza \\uXXXX incompleta".to_string())?;
        let s = std::str::from_utf8(slice).map_err(|_| "sequenza \\uXXXX non valida".to_string())?;
        let val = u16::from_str_radix(s, 16)
            .map_err(|_| format!("codice esadecimale \\u{s} non valido"))?;
        self.pos += 4;
        Ok(val)
    }

    fn parse_array(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        loop {
            self.skip_ws_and_comments()?;
            if self.src.get(self.pos) == Some(&b']') {
                self.pos += 1;
                return Ok(JsonVal::Array(items));
            }
            items.push(self.parse_value()?);
            self.skip_ws_and_comments()?;
            match self.src.get(self.pos) {
                Some(&b',') => {
                    self.pos += 1;
                }
                Some(&b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Array(items));
                }
                _ => return Err("attesa ',' o ']' nell'array JSON".into()),
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut entries = Vec::new();
        loop {
            self.skip_ws_and_comments()?;
            if self.src.get(self.pos) == Some(&b'}') {
                self.pos += 1;
                return Ok(JsonVal::Object(entries));
            }
            let key = self.parse_string()?;
            self.skip_ws_and_comments()?;
            if self.src.get(self.pos) != Some(&b':') {
                return Err("atteso ':' dopo chiave JSON".into());
            }
            self.pos += 1;
            let val = self.parse_value()?;
            entries.push((key, val));
            self.skip_ws_and_comments()?;
            match self.src.get(self.pos) {
                Some(&b',') => {
                    self.pos += 1;
                }
                Some(&b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Object(entries));
                }
                _ => return Err("attesa ',' o '}' nell'oggetto JSON".into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tema_con_header_compatibile_viene_importato_direttamente() {
        let mut originale = EditorTheme::telchar_slate();
        originale.id = "custom-slate".into();
        originale.name = "Custom Slate".into();
        let testo = originale.to_native_toml().unwrap();

        let res = import_and_normalize(&testo, "fallback").unwrap();
        assert_eq!(res.kind, ThemeImportKind::DirectCompatible);
        assert_eq!(res.theme, originale);
        assert!(res.canonical_toml.starts_with(THEME_SCHEMA_HEADER));
    }

    #[test]
    fn tema_toml_senza_header_viene_convertito_e_normalizzato() {
        let mut originale = EditorTheme::texstudio_dark();
        originale.id = "senza-header".into();
        originale.name = "Senza Header".into();
        let senza_header = toml::to_string_pretty(&originale).unwrap();
        assert!(!has_compatible_header(&senza_header));

        let res = import_and_normalize(&senza_header, "fallback").unwrap();
        assert_eq!(res.kind, ThemeImportKind::Converted);
        assert_eq!(res.theme, originale);
        assert!(has_compatible_header(&res.canonical_toml));
    }

    #[test]
    fn tema_vscode_jsonc_viene_convertito_in_tema_telchar() {
        let vscode_json = r##"
        {
            // Commento stile VS Code
            "name": "Nord Night",
            "type": "dark",
            "colors": {
                "editor.background": "#2E3440",
                "editor.foreground": "#D8DEE9",
                "editor.selectionBackground": "#434C5ECC",
                "editorLineNumber.foreground": "#4C566A",
            },
            "tokenColors": [
                {
                    "scope": ["comment", "punctuation.definition.comment"],
                    "settings": { "foreground": "#616E88" }
                },
                {
                    "scope": "keyword.control",
                    "settings": { "foreground": "#81A1C1" }
                },
                {
                    "scope": "string",
                    "settings": { "foreground": "#A3BE8C" }
                }
            ]
        }
        "##;

        let res = import_and_normalize(vscode_json, "nord").unwrap();
        assert_eq!(res.kind, ThemeImportKind::Converted);
        assert_eq!(res.theme.id, "nord-night");
        assert_eq!(res.theme.name, "Nord Night");
        assert_eq!(
            res.theme.surface.background,
            RgbColor::from_hex_str("#2E3440").unwrap()
        );
        assert_eq!(
            res.theme.syntax.comment,
            RgbColor::from_hex_str("#616E88").unwrap()
        );
        assert_eq!(
            res.theme.syntax.env_command,
            RgbColor::from_hex_str("#81A1C1").unwrap()
        );
        assert!(has_compatible_header(&res.canonical_toml));

        // Il file salvato su disco deve poi passare dal fast-path diretto.
        let riaperto = import_and_normalize(&res.canonical_toml, "nord").unwrap();
        assert_eq!(riaperto.kind, ThemeImportKind::DirectCompatible);
        assert_eq!(riaperto.theme, res.theme);
    }

    #[test]
    fn blocco_array_theme_stile_telchar_toml_viene_convertito() {
        let toml_forge = r##"
[[theme]]
id = "forge"
name = "Forge"

[theme.surface]
background = "#231B18"
foreground = "#E3D7CE"
selection = "#8F2D1977"
gutter_foreground = "#73635C"
border = "#372924"

[theme.syntax]
math_delimiter = "#29CCE8"
math_text = "#45D69E"
math_command = "#8FD649"
env_command = "#FF7838"
env_name = "#F5B841"
structure_command = "#FF6B66"
command = "#EB7BC8"
line_break = "#69A6FF"
special_char = "#B585FF"
braces = "#B5A49A"
comment = "#7D6B63"
"##;

        let res = import_and_normalize(toml_forge, "telchar").unwrap();
        assert_eq!(res.kind, ThemeImportKind::Converted);
        assert_eq!(res.theme.id, "forge");
        assert_eq!(res.theme.name, "Forge");
        assert_eq!(
            res.theme.surface.background,
            RgbColor::from_hex_str("#231B18").unwrap()
        );
        assert!(has_compatible_header(&res.canonical_toml));
    }

    #[test]
    fn slugify_normalizza_nomi_complessi() {
        assert_eq!(slugify_theme_id("  Monokai Pro (Filter Octagon)! "), "monokai-pro-filter-octagon");
        assert_eq!(slugify_theme_id("___"), "imported-theme");
    }
}

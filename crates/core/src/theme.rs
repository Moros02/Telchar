//! Modello agnostico dei temi dell'editor di testo (senza dipendenze dalla GUI).
//!
//! Ogni tema definisce le superfici dell'editor, i colori dei token sintattici LaTeX
//! e gli attributi tipografici (grassetto/corsivo) per ciascun token, serializzabili in TOML.

use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Intestazione di verifica dello schema nativo salvata sulla prima riga dei file tema `.toml`.
pub const THEME_SCHEMA_HEADER: &str = "# telchar-theme: v1";

/// Colore RGB a 8 bit per canale, indipendente dal toolkit grafico.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Costruisce un colore da un valore esadecimale `0xRRGGBB`.
    pub const fn from_hex_u32(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
        }
    }

    /// Converte da stringa esadecimale `#RRGGBB`, `RRGGBB`, `#RGB` o `#RRGGBBAA` (ignorando alpha).
    pub fn from_hex_str(s: &str) -> Result<Self, String> {
        let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
        match hex.len() {
            3 | 4 => {
                let mut chars = hex.chars();
                let r_c = chars.next().unwrap();
                let g_c = chars.next().unwrap();
                let b_c = chars.next().unwrap();
                let r = u8::from_str_radix(&format!("{r_c}{r_c}"), 16)
                    .map_err(|_| format!("componente rosso non valido in «{s}»"))?;
                let g = u8::from_str_radix(&format!("{g_c}{g_c}"), 16)
                    .map_err(|_| format!("componente verde non valido in «{s}»"))?;
                let b = u8::from_str_radix(&format!("{b_c}{b_c}"), 16)
                    .map_err(|_| format!("componente blu non valido in «{s}»"))?;
                Ok(Self { r, g, b })
            }
            6 | 8 => {
                let r = u8::from_str_radix(&hex[0..2], 16)
                    .map_err(|_| format!("componente rosso non valido in «{s}»"))?;
                let g = u8::from_str_radix(&hex[2..4], 16)
                    .map_err(|_| format!("componente verde non valido in «{s}»"))?;
                let b = u8::from_str_radix(&hex[4..6], 16)
                    .map_err(|_| format!("componente blu non valido in «{s}»"))?;
                Ok(Self { r, g, b })
            }
            _ => Err(format!("colore RGB esadecimale non valido: «{s}»")),
        }
    }

    pub fn to_hex_string(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Luminanza percepita (0.0 .. 255.0).
    pub fn perceived_luminance(self) -> f32 {
        0.299 * (self.r as f32) + 0.587 * (self.g as f32) + 0.114 * (self.b as f32)
    }
}

impl Serialize for RgbColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex_string())
    }
}

impl<'de> Deserialize<'de> for RgbColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RgbVisitor;

        impl<'de> Visitor<'de> for RgbVisitor {
            type Value = RgbColor;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("una stringa esadecimale #RRGGBB oppure una mappa { r, g, b }")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                RgbColor::from_hex_str(v).map_err(de::Error::custom)
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut r = None;
                let mut g = None;
                let mut b = None;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "r" => r = Some(map.next_value()?),
                        "g" => g = Some(map.next_value()?),
                        "b" => b = Some(map.next_value()?),
                        _ => {
                            let _: de::IgnoredAny = map.next_value()?;
                        }
                    }
                }
                Ok(RgbColor {
                    r: r.ok_or_else(|| de::Error::missing_field("r"))?,
                    g: g.ok_or_else(|| de::Error::missing_field("g"))?,
                    b: b.ok_or_else(|| de::Error::missing_field("b"))?,
                })
            }
        }

        deserializer.deserialize_any(RgbVisitor)
    }
}

/// Colore RGBA a 8 bit per canale (usato per la selezione del testo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Converte da stringa esadecimale `#RRGGBBAA`, `#RRGGBB`, `#RGBA` o `#RGB`.
    pub fn from_hex_str(s: &str) -> Result<Self, String> {
        let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
        match hex.len() {
            3 => {
                let rgb = RgbColor::from_hex_str(hex)?;
                Ok(Self {
                    r: rgb.r,
                    g: rgb.g,
                    b: rgb.b,
                    a: 0xFF,
                })
            }
            4 => {
                let rgb = RgbColor::from_hex_str(hex)?;
                let a_c = hex.chars().nth(3).unwrap();
                let a = u8::from_str_radix(&format!("{a_c}{a_c}"), 16)
                    .map_err(|_| format!("componente alpha non valido in «{s}»"))?;
                Ok(Self {
                    r: rgb.r,
                    g: rgb.g,
                    b: rgb.b,
                    a,
                })
            }
            6 => {
                let rgb = RgbColor::from_hex_str(hex)?;
                Ok(Self {
                    r: rgb.r,
                    g: rgb.g,
                    b: rgb.b,
                    a: 0xFF,
                })
            }
            8 => {
                let rgb = RgbColor::from_hex_str(&hex[0..6])?;
                let a = u8::from_str_radix(&hex[6..8], 16)
                    .map_err(|_| format!("componente alpha non valido in «{s}»"))?;
                Ok(Self {
                    r: rgb.r,
                    g: rgb.g,
                    b: rgb.b,
                    a,
                })
            }
            _ => Err(format!("colore RGBA esadecimale non valido: «{s}»")),
        }
    }

    pub fn to_hex_string(self) -> String {
        format!(
            "#{:02X}{:02X}{:02X}{:02X}",
            self.r, self.g, self.b, self.a
        )
    }
}

impl Serialize for RgbaColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex_string())
    }
}

impl<'de> Deserialize<'de> for RgbaColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RgbaVisitor;

        impl<'de> Visitor<'de> for RgbaVisitor {
            type Value = RgbaColor;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("una stringa esadecimale #RRGGBBAA oppure una mappa { r, g, b, a }")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                RgbaColor::from_hex_str(v).map_err(de::Error::custom)
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut r = None;
                let mut g = None;
                let mut b = None;
                let mut a = None;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "r" => r = Some(map.next_value()?),
                        "g" => g = Some(map.next_value()?),
                        "b" => b = Some(map.next_value()?),
                        "a" => a = Some(map.next_value()?),
                        _ => {
                            let _: de::IgnoredAny = map.next_value()?;
                        }
                    }
                }
                Ok(RgbaColor {
                    r: r.ok_or_else(|| de::Error::missing_field("r"))?,
                    g: g.ok_or_else(|| de::Error::missing_field("g"))?,
                    b: b.ok_or_else(|| de::Error::missing_field("b"))?,
                    a: a.unwrap_or(0xFF),
                })
            }
        }

        deserializer.deserialize_any(RgbaVisitor)
    }
}

/// Attributi tipografici di un token sintattico (compatibili con font monospace fisso).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct TokenStyleFlags {
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
}

impl TokenStyleFlags {
    pub const fn new(bold: bool, italic: bool) -> Self {
        Self { bold, italic }
    }
}

/// Stili tipografici (grassetto/corsivo) per ciascuna categoria di token LaTeX.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EditorSyntaxStyles {
    #[serde(default)]
    pub text: TokenStyleFlags,
    #[serde(default)]
    pub math_delimiter: TokenStyleFlags,
    #[serde(default)]
    pub math_text: TokenStyleFlags,
    #[serde(default)]
    pub math_command: TokenStyleFlags,
    #[serde(default)]
    pub env_command: TokenStyleFlags,
    #[serde(default)]
    pub env_name: TokenStyleFlags,
    #[serde(default)]
    pub structure_command: TokenStyleFlags,
    #[serde(default)]
    pub command: TokenStyleFlags,
    #[serde(default)]
    pub line_break: TokenStyleFlags,
    #[serde(default)]
    pub special_char: TokenStyleFlags,
    #[serde(default)]
    pub braces: TokenStyleFlags,
    #[serde(default)]
    pub comment: TokenStyleFlags,
}

/// Colori delle superfici della finestra di scrittura (sfondo, testo, selezione, gutter).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorSurfaceColors {
    pub background: RgbColor,
    pub foreground: RgbColor,
    pub selection: RgbaColor,
    pub gutter_foreground: RgbColor,
    pub border: RgbColor,
}

/// Colori dei token sintattici LaTeX sullo stampo di TeXstudio (senza sfondo matematico).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorSyntaxColors {
    /// Delimitatori matematici: `$`, `$$`, `\(`, `\)`, `\[`, `\]`.
    pub math_delimiter: RgbColor,
    /// Testo e simboli all'interno dell'ambiente matematico.
    pub math_text: RgbColor,
    /// Macro/comandi `\cmd` all'interno dell'ambiente matematico.
    pub math_command: RgbColor,
    /// Comandi di apertura/chiusura ambiente: `\begin`, `\end`.
    pub env_command: RgbColor,
    /// Nome dell'ambiente in `\begin{nome}` e `\end{nome}`.
    pub env_name: RgbColor,
    /// Comandi strutturali e di riferimento (`\section`, `\usepackage`, `\label`, `\ref`, `\cite`...).
    pub structure_command: RgbColor,
    /// Altri comandi LaTeX generici (`\textbf`, `\emph`, `\item`...).
    pub command: RgbColor,
    /// Interruzione di riga LaTeX (`\\` e `\\*`).
    pub line_break: RgbColor,
    /// Caratteri speciali e di allineamento (`&`, `~`, `#`, `^`, `_`, `\$`, `\%`...).
    pub special_char: RgbColor,
    /// Parentesi graffe e quadre (`{`, `}`, `[`, `]`).
    pub braces: RgbColor,
    /// Commenti (`% ...`).
    pub comment: RgbColor,
}

/// Tema completo dell'editor di testo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorTheme {
    pub id: String,
    pub name: String,
    pub surface: EditorSurfaceColors,
    pub syntax: EditorSyntaxColors,
    #[serde(default)]
    pub syntax_styles: EditorSyntaxStyles,
}

impl EditorTheme {
    /// Identificatore del tema predefinito all'avvio.
    pub const DEFAULT_ID: &'static str = "texstudio-classic";

    /// Tema predefinito chiaro ispirato al classico stile TeXstudio.
    pub fn texstudio_classic() -> Self {
        Self {
            id: "texstudio-classic".to_string(),
            name: "TeXstudio Classico".to_string(),
            surface: EditorSurfaceColors {
                background: RgbColor::from_hex_u32(0xFFFFFF),
                foreground: RgbColor::from_hex_u32(0x1A1A1A),
                selection: RgbaColor::new(0xB5, 0xD5, 0xFF, 0x99),
                gutter_foreground: RgbColor::from_hex_u32(0x6E7781),
                border: RgbColor::from_hex_u32(0xD0D7DE),
            },
            syntax: EditorSyntaxColors {
                math_delimiter: RgbColor::from_hex_u32(0xB00000),
                math_text: RgbColor::from_hex_u32(0x008000),
                math_command: RgbColor::from_hex_u32(0x006644),
                env_command: RgbColor::from_hex_u32(0x0000CC),
                env_name: RgbColor::from_hex_u32(0x0055AA),
                structure_command: RgbColor::from_hex_u32(0x800080),
                command: RgbColor::from_hex_u32(0x005580),
                line_break: RgbColor::from_hex_u32(0xD03000),
                special_char: RgbColor::from_hex_u32(0xC04000),
                braces: RgbColor::from_hex_u32(0x5C6370),
                comment: RgbColor::from_hex_u32(0x808080),
            },
            syntax_styles: EditorSyntaxStyles::default(),
        }
    }

    /// Tema predefinito scuro ad alto contrasto ispirato a TeXstudio Dark.
    pub fn texstudio_dark() -> Self {
        Self {
            id: "texstudio-dark".to_string(),
            name: "TeXstudio Scuro".to_string(),
            surface: EditorSurfaceColors {
                background: RgbColor::from_hex_u32(0x1E1F22),
                foreground: RgbColor::from_hex_u32(0xD4D4D4),
                selection: RgbaColor::new(0x26, 0x4F, 0x78, 0xAA),
                gutter_foreground: RgbColor::from_hex_u32(0x6E7681),
                border: RgbColor::from_hex_u32(0x3A3D42),
            },
            syntax: EditorSyntaxColors {
                math_delimiter: RgbColor::from_hex_u32(0xF44747),
                math_text: RgbColor::from_hex_u32(0x6A9955),
                math_command: RgbColor::from_hex_u32(0x4EC9B0),
                env_command: RgbColor::from_hex_u32(0x569CD6),
                env_name: RgbColor::from_hex_u32(0x4FC1FF),
                structure_command: RgbColor::from_hex_u32(0xC586C0),
                command: RgbColor::from_hex_u32(0x9CDCFE),
                line_break: RgbColor::from_hex_u32(0xFF8C42),
                special_char: RgbColor::from_hex_u32(0xCE9178),
                braces: RgbColor::from_hex_u32(0x808080),
                comment: RgbColor::from_hex_u32(0x6A737D),
            },
            syntax_styles: EditorSyntaxStyles::default(),
        }
    }

    /// Tema scuro ardesia armonizzato con la palette storica di Telchar.
    pub fn telchar_slate() -> Self {
        Self {
            id: "telchar-slate".to_string(),
            name: "Telchar Ardesia".to_string(),
            surface: EditorSurfaceColors {
                background: RgbColor::from_hex_u32(0x12354E),
                foreground: RgbColor::from_hex_u32(0xEBEFF5),
                selection: RgbaColor::new(0x42, 0x85, 0xC7, 0x73),
                gutter_foreground: RgbColor::from_hex_u32(0x7A9EB8),
                border: RgbColor::from_hex_u32(0x495D66),
            },
            syntax: EditorSyntaxColors {
                math_delimiter: RgbColor::from_hex_u32(0xFF7B72),
                math_text: RgbColor::from_hex_u32(0x7EE787),
                math_command: RgbColor::from_hex_u32(0x56D4DD),
                env_command: RgbColor::from_hex_u32(0x79C0FF),
                env_name: RgbColor::from_hex_u32(0xA5D6FF),
                structure_command: RgbColor::from_hex_u32(0xD2A8FF),
                command: RgbColor::from_hex_u32(0x9ECBFF),
                line_break: RgbColor::from_hex_u32(0xFFA657),
                special_char: RgbColor::from_hex_u32(0xF2CC60),
                braces: RgbColor::from_hex_u32(0x8B949E),
                comment: RgbColor::from_hex_u32(0x8B9BB0),
            },
            syntax_styles: EditorSyntaxStyles::default(),
        }
    }

    /// Elenco ordinato di tutti i temi predefiniti compilati nel programma.
    pub fn builtin_themes() -> Vec<EditorTheme> {
        vec![
            Self::texstudio_classic(),
            Self::texstudio_dark(),
            Self::telchar_slate(),
        ]
    }

    /// Tema predefinito di ripiego.
    pub fn default_theme() -> Self {
        Self::texstudio_classic()
    }

    /// Cerca tra i temi predefiniti per `id`.
    pub fn builtin_by_id(id: &str) -> Option<Self> {
        Self::builtin_themes().into_iter().find(|t| t.id == id)
    }

    /// Verifica se l'identificatore corrisponde a uno dei temi predefiniti compilati.
    pub fn is_builtin_id(id: &str) -> bool {
        Self::builtin_by_id(id).is_some()
    }

    /// Serializza il tema nel formato nativo TOML preceduto dalla riga di verifica schema.
    pub fn to_native_toml(&self) -> Result<String, String> {
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        Ok(format!("{THEME_SCHEMA_HEADER}\n{body}"))
    }

    /// Deserializza un tema dal formato nativo TOML.
    pub fn from_native_toml(testo: &str) -> Result<Self, String> {
        toml::from_str(testo).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tutti_i_temi_predefiniti_hanno_id_univoci() {
        let temi = EditorTheme::builtin_themes();
        assert!(temi.len() >= 3);
        for (i, a) in temi.iter().enumerate() {
            assert!(!a.id.is_empty());
            assert!(!a.name.is_empty());
            for b in temi.iter().skip(i + 1) {
                assert_ne!(a.id, b.id, "id tema duplicato: {}", a.id);
            }
        }
        assert!(EditorTheme::builtin_by_id(EditorTheme::DEFAULT_ID).is_some());
    }

    #[test]
    fn roundtrip_toml_tema_completo_con_stili() {
        let mut originale = EditorTheme::texstudio_classic();
        originale.syntax_styles.structure_command = TokenStyleFlags::new(true, false);
        originale.syntax_styles.comment = TokenStyleFlags::new(false, true);

        let serializzato = originale.to_native_toml().expect("serializzazione tema");
        assert!(serializzato.starts_with(THEME_SCHEMA_HEADER));
        let ripristinato: EditorTheme =
            toml::from_str(&serializzato).expect("deserializzazione tema");
        assert_eq!(originale, ripristinato);
    }

    #[test]
    fn retrocompatibilita_toml_v1_senza_syntax_styles() {
        let legacy = r##"# telchar-theme: v1
id = "legacy-test"
name = "Legacy Test"

[surface]
background = "#FFFFFF"
foreground = "#000000"
selection = "#B5D5FF99"
gutter_foreground = "#6E7781"
border = "#D0D7DE"

[syntax]
math_delimiter = "#B00000"
math_text = "#008000"
math_command = "#006644"
env_command = "#0000CC"
env_name = "#0055AA"
structure_command = "#800080"
command = "#005580"
line_break = "#D03000"
special_char = "#C04000"
braces = "#5C6370"
comment = "#808080"
"##;
        let parsed = EditorTheme::from_native_toml(legacy).expect("parsing tema legacy");
        assert_eq!(parsed.id, "legacy-test");
        assert_eq!(parsed.syntax_styles, EditorSyntaxStyles::default());
    }

    #[test]
    fn parsing_colore_hex_e_struct() {
        assert_eq!(
            RgbColor::from_hex_str("#12354E").unwrap(),
            RgbColor::new(0x12, 0x35, 0x4E)
        );
        assert_eq!(
            RgbColor::from_hex_str("#ABC").unwrap(),
            RgbColor::new(0xAA, 0xBB, 0xCC)
        );
        assert_eq!(
            RgbaColor::from_hex_str("#B5D5FF99").unwrap(),
            RgbaColor::new(0xB5, 0xD5, 0xFF, 0x99)
        );
    }
}

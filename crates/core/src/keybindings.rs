//! Modello dati puro per scorciatoie da tastiera (keybindings), catalogo azioni e ricerca.
//!
//! Nessuna dipendenza dalla GUI (`iced`) o da runtime asincroni: le combinazioni tasti sono
//! rappresentate in forma canonica serializzabile e risolte tramite [`KeybindingMap`].

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::str::FromStr;
use std::sync::OnceLock;

/// Modificatori supportati per una combinazione da tastiera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct KeyModifiersSpec {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyModifiersSpec {
    pub const NONE: Self = Self {
        ctrl: false,
        shift: false,
        alt: false,
    };

    pub const CTRL: Self = Self {
        ctrl: true,
        shift: false,
        alt: false,
    };

    pub const CTRL_SHIFT: Self = Self {
        ctrl: true,
        shift: true,
        alt: false,
    };

    pub const CTRL_ALT: Self = Self {
        ctrl: true,
        shift: false,
        alt: true,
    };

    pub const SHIFT: Self = Self {
        ctrl: false,
        shift: true,
        alt: false,
    };

    pub const ALT: Self = Self {
        ctrl: false,
        shift: false,
        alt: true,
    };
}

/// Combinazione canonica indipendente dal toolkit grafico (es. `"Ctrl+Shift+Z"`, `"Ctrl+Backspace"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyStrokeSpec {
    pub modifiers: KeyModifiersSpec,
    pub key: String,
}

impl KeyStrokeSpec {
    /// Crea una nuova combinazione normalizzandola in forma canonica.
    pub fn new(ctrl: bool, shift: bool, alt: bool, key: impl Into<String>) -> Self {
        Self {
            modifiers: KeyModifiersSpec { ctrl, shift, alt },
            key: key.into(),
        }
        .normalized()
    }

    /// Analizza una stringa come `"Ctrl+Shift+Z"`, `"Ctrl+Backspace"`, `"F5"` o `"Ctrl+/"`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("combinazione vuota".to_string());
        }

        // Gestisce il caso finale `++` (es. `"Ctrl++"`).
        let (prefix_part, trailing_plus) = if let Some(stripped) = trimmed.strip_suffix("++") {
            (stripped, true)
        } else if trimmed == "+" {
            ("", true)
        } else {
            (trimmed, false)
        };

        let mut modifiers = KeyModifiersSpec::default();
        let mut tokens: Vec<&str> = if prefix_part.is_empty() {
            Vec::new()
        } else {
            prefix_part.split('+').map(str::trim).collect()
        };

        if trailing_plus {
            tokens.push("+");
        }

        if tokens.is_empty() {
            return Err("nessun tasto principale specificato".to_string());
        }

        let key_token = tokens.pop().unwrap_or_default();
        if key_token.is_empty() {
            return Err("tasto principale mancante".to_string());
        }

        for m in tokens {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" | "super" | "meta" => {
                    modifiers.ctrl = true;
                }
                "shift" => {
                    modifiers.shift = true;
                }
                "alt" | "option" => {
                    modifiers.alt = true;
                }
                "" => return Err("modificatore vuoto nella combinazione".to_string()),
                altro => return Err(format!("modificatore sconosciuto «{altro}»")),
            }
        }

        let key = normalize_key_name(key_token)?;
        Ok(Self { modifiers, key })
    }

    /// Restituisce una copia della combinazione con il nome del tasto principale normalizzato.
    pub fn normalized(mut self) -> Self {
        if let Ok(canon) = normalize_key_name(&self.key) {
            self.key = canon;
        }
        self
    }
}

impl fmt::Display for KeyStrokeSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        if self.modifiers.ctrl {
            write!(f, "Ctrl")?;
            first = false;
        }
        if self.modifiers.shift {
            if !first {
                write!(f, "+")?;
            }
            write!(f, "Shift")?;
            first = false;
        }
        if self.modifiers.alt {
            if !first {
                write!(f, "+")?;
            }
            write!(f, "Alt")?;
            first = false;
        }
        if !first {
            write!(f, "+")?;
        }
        write!(f, "{}", self.key)
    }
}

impl FromStr for KeyStrokeSpec {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for KeyStrokeSpec {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for KeyStrokeSpec {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

fn normalize_key_name(raw: &str) -> Result<String, String> {
    let trimmed = if raw == " " { " " } else { raw.trim() };
    if trimmed.is_empty() && raw != " " {
        return Err("tasto principale vuoto".to_string());
    }

    let lower = trimmed.to_ascii_lowercase();
    let canon = match lower.as_str() {
        "backspace" | "back" => "Backspace".to_string(),
        "delete" | "del" => "Delete".to_string(),
        "enter" | "return" => "Enter".to_string(),
        "tab" => "Tab".to_string(),
        "escape" | "esc" => "Escape".to_string(),
        "space" | " " => "Space".to_string(),
        "up" | "arrowup" => "Up".to_string(),
        "down" | "arrowdown" => "Down".to_string(),
        "left" | "arrowleft" => "Left".to_string(),
        "right" | "arrowright" => "Right".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" | "pgup" => "PageUp".to_string(),
        "pagedown" | "pgdown" => "PageDown".to_string(),
        "insert" | "ins" => "Insert".to_string(),
        "slash" | "/" => "Slash".to_string(),
        "backslash" | "\\" => "Backslash".to_string(),
        "minus" | "-" | "subtract" => "Minus".to_string(),
        "equal" | "equals" | "=" | "plus" | "+" => "Equal".to_string(),
        "comma" | "," => "Comma".to_string(),
        "period" | "dot" | "." => "Period".to_string(),
        "semicolon" | ";" => "Semicolon".to_string(),
        "quote" | "apostrophe" | "'" => "Quote".to_string(),
        "grave" | "backquote" | "`" => "Grave".to_string(),
        "bracketleft" | "[" => "BracketLeft".to_string(),
        "bracketright" | "]" => "BracketRight".to_string(),
        _ => {
            if let Some(num_str) = lower.strip_prefix('f') {
                if !num_str.is_empty() && num_str.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = num_str.parse::<u8>() {
                        if (1..=24).contains(&n) {
                            return Ok(format!("F{n}"));
                        }
                    }
                }
            }

            let mut chars = trimmed.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                if c.is_ascii_alphabetic() {
                    return Ok(c.to_ascii_uppercase().to_string());
                }
                if c.is_ascii_digit() {
                    return Ok(c.to_string());
                }
                if c.is_alphabetic() {
                    return Ok(c.to_uppercase().collect());
                }
                if !c.is_control() && !c.is_whitespace() {
                    return Ok(c.to_string());
                }
                return Err(format!("carattere tasto non valido «{trimmed}»"));
            }

            if trimmed.contains('+') || trimmed.chars().any(char::is_whitespace) {
                return Err(format!("nome tasto non valido «{trimmed}»"));
            }

            // Preserva identificatori di tasti nominati (es. da eventi tastiera del toolkit).
            let mut out = String::with_capacity(trimmed.len());
            let mut chs = trimmed.chars();
            if let Some(first) = chs.next() {
                out.extend(first.to_uppercase());
                out.push_str(chs.as_str());
            }
            out
        }
    };

    Ok(canon)
}

/// Categorie funzionali per raggruppare le scorciatoie nella finestra di configurazione.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeybindingCategory {
    File,
    Modifica,
    Ricerca,
    Compilazione,
    Visualizzazione,
    PdfSyncTex,
    LspCompletamento,
    DizionariImpostazioni,
    Terminale,
}

impl KeybindingCategory {
    pub const ALL: [KeybindingCategory; 9] = [
        Self::File,
        Self::Modifica,
        Self::Ricerca,
        Self::Compilazione,
        Self::Visualizzazione,
        Self::PdfSyncTex,
        Self::LspCompletamento,
        Self::DizionariImpostazioni,
        Self::Terminale,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Modifica => "Modifica",
            Self::Ricerca => "Ricerca e navigazione",
            Self::Compilazione => "Compilazione",
            Self::Visualizzazione => "Visualizzazione",
            Self::PdfSyncTex => "PDF e SyncTeX",
            Self::LspCompletamento => "LSP e completamento",
            Self::DizionariImpostazioni => "Dizionari e impostazioni",
            Self::Terminale => "Terminale",
        }
    }
}

/// Dominio di esecuzione dell'azione associata a una scorciatoia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ActionDomain {
    AppCommand,
    EditorEdit,
}

/// Descrittore statico di un'azione configurabile dall'utente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindingDescriptor {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub category: KeybindingCategory,
    pub domain: ActionDomain,
    pub default_shortcut: Option<KeyStrokeSpec>,
}

fn def_stroke(ctrl: bool, shift: bool, alt: bool, key: &str) -> Option<KeyStrokeSpec> {
    Some(KeyStrokeSpec::new(ctrl, shift, alt, key))
}

fn build_descriptors() -> Vec<KeybindingDescriptor> {
    use ActionDomain::{AppCommand, EditorEdit};
    use KeybindingCategory::*;

    vec![
        // ----------------------------------------------------------------- File
        KeybindingDescriptor {
            id: "file.new",
            label: "Nuovo file",
            description: "Crea un nuovo documento LaTeX dal modello predefinito",
            category: File,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "N"),
        },
        KeybindingDescriptor {
            id: "file.open",
            label: "Apri file...",
            description: "Apre un file sorgente .tex dal disco",
            category: File,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "O"),
        },
        KeybindingDescriptor {
            id: "file.save",
            label: "Salva",
            description: "Salva il documento attivo su disco",
            category: File,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "S"),
        },
        KeybindingDescriptor {
            id: "file.save_as",
            label: "Salva con nome...",
            description: "Salva il documento attivo scegliendo percorso e nome",
            category: File,
            domain: AppCommand,
            default_shortcut: def_stroke(true, true, false, "S"),
        },
        KeybindingDescriptor {
            id: "file.close_tab",
            label: "Chiudi scheda",
            description: "Chiude la scheda attiva nell'editor",
            category: File,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "W"),
        },
        KeybindingDescriptor {
            id: "file.next_tab",
            label: "Scheda successiva",
            description: "Passa alla scheda successiva aperta",
            category: File,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "file.prev_tab",
            label: "Scheda precedente",
            description: "Passa alla scheda precedente aperta",
            category: File,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "file.reload_external",
            label: "Ricarica file da disco",
            description: "Ricarica il contenuto del file attivo dalle modifiche esterne su disco",
            category: File,
            domain: AppCommand,
            default_shortcut: None,
        },
        // ------------------------------------------------------------- Modifica
        KeybindingDescriptor {
            id: "edit.undo",
            label: "Annulla",
            description: "Annulla l'ultima modifica nel buffer attivo",
            category: Modifica,
            domain: EditorEdit,
            default_shortcut: def_stroke(true, false, false, "Z"),
        },
        KeybindingDescriptor {
            id: "edit.redo",
            label: "Ripeti",
            description: "Ripristina l'ultima modifica annullata",
            category: Modifica,
            domain: EditorEdit,
            default_shortcut: def_stroke(true, false, false, "Y"),
        },
        KeybindingDescriptor {
            id: "edit.delete_word_backward",
            label: "Cancella parola precedente",
            description: "Elimina la parola o il comando LaTeX a sinistra del cursore",
            category: Modifica,
            domain: EditorEdit,
            default_shortcut: def_stroke(true, false, false, "Backspace"),
        },
        KeybindingDescriptor {
            id: "edit.delete_word_forward",
            label: "Cancella parola successiva",
            description: "Elimina la parola o il comando LaTeX a destra del cursore",
            category: Modifica,
            domain: EditorEdit,
            default_shortcut: def_stroke(true, false, false, "Delete"),
        },
        KeybindingDescriptor {
            id: "edit.duplicate_line",
            label: "Duplica riga",
            description: "Duplica la riga corrente subito sotto il cursore",
            category: Modifica,
            domain: EditorEdit,
            default_shortcut: def_stroke(true, false, false, "D"),
        },
        KeybindingDescriptor {
            id: "edit.toggle_comment",
            label: "Commenta / Decommenta riga",
            description: "Aggiunge o rimuove il commento LaTeX (%) sulle righe selezionate",
            category: Modifica,
            domain: EditorEdit,
            default_shortcut: def_stroke(true, false, false, "Slash"),
        },
        KeybindingDescriptor {
            id: "edit.select_all",
            label: "Seleziona tutto",
            description: "Seleziona l'intero contenuto del documento attivo",
            category: Modifica,
            domain: EditorEdit,
            default_shortcut: def_stroke(true, false, false, "A"),
        },
        // -------------------------------------------------------------- Ricerca
        KeybindingDescriptor {
            id: "search.find",
            label: "Trova",
            description: "Apre la barra di ricerca nel documento corrente",
            category: Ricerca,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "F"),
        },
        KeybindingDescriptor {
            id: "search.replace",
            label: "Trova e sostituisci",
            description: "Apre la barra di ricerca e sostituzione nel documento corrente",
            category: Ricerca,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "H"),
        },
        KeybindingDescriptor {
            id: "search.find_next",
            label: "Trova successivo",
            description: "Passa all'occorrenza successiva del testo cercato",
            category: Ricerca,
            domain: AppCommand,
            default_shortcut: def_stroke(false, false, false, "F3"),
        },
        KeybindingDescriptor {
            id: "search.find_prev",
            label: "Trova precedente",
            description: "Torna all'occorrenza precedente del testo cercato",
            category: Ricerca,
            domain: AppCommand,
            default_shortcut: def_stroke(false, true, false, "F3"),
        },
        KeybindingDescriptor {
            id: "search.close",
            label: "Chiudi barra ricerca",
            description: "Chiude la barra di ricerca e sostituzione",
            category: Ricerca,
            domain: AppCommand,
            default_shortcut: None,
        },
        // --------------------------------------------------------- Compilazione
        KeybindingDescriptor {
            id: "build.compile",
            label: "Compila documento",
            description: "Salva i file modificati e avvia la compilazione LaTeX",
            category: Compilazione,
            domain: AppCommand,
            default_shortcut: def_stroke(false, false, false, "F5"),
        },
        KeybindingDescriptor {
            id: "build.cancel",
            label: "Interrompi compilazione",
            description: "Termina la compilazione LaTeX attualmente in corso",
            category: Compilazione,
            domain: AppCommand,
            default_shortcut: def_stroke(false, true, false, "F5"),
        },
        KeybindingDescriptor {
            id: "build.options",
            label: "Opzioni di compilazione...",
            description: "Apre la finestra di configurazione dei motori e meta-comandi di build",
            category: Compilazione,
            domain: AppCommand,
            default_shortcut: None,
        },
        // ------------------------------------------------------ Visualizzazione
        KeybindingDescriptor {
            id: "view.toggle_sidebar",
            label: "Mostra / Nascondi pannello laterale",
            description: "Attiva o nasconde la barra laterale (Struttura / File)",
            category: Visualizzazione,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "B"),
        },
        KeybindingDescriptor {
            id: "view.show_outline",
            label: "Mostra pannello Struttura (Outline)",
            description: "Apre il pannello laterale sulla struttura delle sezioni",
            category: Visualizzazione,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "view.show_files",
            label: "Mostra pannello File di progetto",
            description: "Apre il pannello laterale sull'elenco dei file del progetto",
            category: Visualizzazione,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "view.toggle_bottom_panel",
            label: "Mostra / Nascondi pannello inferiore",
            description: "Attiva o nasconde il pannello inferiore (Output / Problemi / Terminale)",
            category: Visualizzazione,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "J"),
        },
        KeybindingDescriptor {
            id: "view.show_output",
            label: "Mostra scheda Output",
            description: "Apre il pannello inferiore sulla scheda Output della compilazione",
            category: Visualizzazione,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "view.show_problems",
            label: "Mostra scheda Problemi",
            description: "Apre il pannello inferiore sull'elenco di errori e avvisi",
            category: Visualizzazione,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "view.show_terminal",
            label: "Mostra scheda Terminale",
            description: "Apre il pannello inferiore sul terminale integrato",
            category: Visualizzazione,
            domain: AppCommand,
            default_shortcut: None,
        },
        // -------------------------------------------------------- PDF e SyncTeX
        KeybindingDescriptor {
            id: "pdf.open",
            label: "Apri file PDF...",
            description: "Seleziona e apre un documento PDF nel visualizzatore integrato",
            category: PdfSyncTex,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "pdf.prev_page",
            label: "Pagina PDF precedente",
            description: "Scorre alla pagina precedente nel visualizzatore PDF",
            category: PdfSyncTex,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "pdf.next_page",
            label: "Pagina PDF successiva",
            description: "Scorre alla pagina successiva nel visualizzatore PDF",
            category: PdfSyncTex,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "pdf.zoom_in",
            label: "Ingrandisci PDF (Zoom +)",
            description: "Aumenta il livello di ingrandimento del visualizzatore PDF",
            category: PdfSyncTex,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "Equal"),
        },
        KeybindingDescriptor {
            id: "pdf.zoom_out",
            label: "Riduci PDF (Zoom -)",
            description: "Riduce il livello di ingrandimento del visualizzatore PDF",
            category: PdfSyncTex,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "Minus"),
        },
        KeybindingDescriptor {
            id: "pdf.zoom_reset",
            label: "Ripristina zoom PDF (100%)",
            description: "Reimposta lo zoom del PDF al 100%",
            category: PdfSyncTex,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "0"),
        },
        KeybindingDescriptor {
            id: "pdf.forward_search",
            label: "SyncTeX: Vai al PDF (Forward Search)",
            description: "Evidenzia nel PDF la posizione corrispondente al cursore nell'editor",
            category: PdfSyncTex,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, true, "J"),
        },
        // ------------------------------------------------- LSP e Completamento
        KeybindingDescriptor {
            id: "lsp.trigger_completion",
            label: "Attiva completamento automatico",
            description: "Apre il popup dei suggerimenti di completamento LaTeX al cursore",
            category: LspCompletamento,
            domain: AppCommand,
            default_shortcut: def_stroke(true, false, false, "Space"),
        },
        KeybindingDescriptor {
            id: "lsp.goto_definition",
            label: "Vai alla definizione",
            description: "Salta alla definizione di comando, label o file tramite LSP",
            category: LspCompletamento,
            domain: AppCommand,
            default_shortcut: def_stroke(false, false, false, "F12"),
        },
        KeybindingDescriptor {
            id: "lsp.toggle_syntax_warnings",
            label: "Attiva / Disattiva warning sintassi LSP",
            description: "Mostra o nasconde gli avvisi sintattici del language server",
            category: LspCompletamento,
            domain: AppCommand,
            default_shortcut: None,
        },
        // --------------------------------------------- Dizionari e Impostazioni
        KeybindingDescriptor {
            id: "options.keybindings",
            label: "Scorciatoie da tastiera...",
            description: "Apre la finestra per visualizzare e riassegnare le scorciatoie",
            category: DizionariImpostazioni,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "cwl.new_tcwl",
            label: "Nuovo dizionario .tcwl...",
            description: "Crea un nuovo dizionario personalizzato di completamento .tcwl",
            category: DizionariImpostazioni,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "cwl.reload",
            label: "Ricarica dizionari utente",
            description: "Ricarica da disco i dizionari .tcwl/.cwl personalizzati",
            category: DizionariImpostazioni,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "cwl.toggle_lock_scores",
            label: "Blocca / Sblocca pesi frecency",
            description: "Congela o riattiva l'aggiornamento automatico dei punteggi di utilizzo",
            category: DizionariImpostazioni,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "cwl.import_preset",
            label: "Importa preset dizionari...",
            description: "Importa una cartella di dizionari nella configurazione utente",
            category: DizionariImpostazioni,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "cwl.export_tcwl",
            label: "Esporta dizionari (.tcwl)...",
            description: "Esporta i dizionari personalizzati in formato nativo .tcwl",
            category: DizionariImpostazioni,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "cwl.export_cwl",
            label: "Esporta dizionari (.cwl)...",
            description: "Esporta i dizionari personalizzati in formato compatibile TeXstudio .cwl",
            category: DizionariImpostazioni,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "settings.import_theme",
            label: "Importa tema editor...",
            description: "Importa un file tema TOML o VS Code JSON",
            category: DizionariImpostazioni,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "settings.export_config",
            label: "Esporta configurazione...",
            description: "Esporta impostazioni globali, temi e dizionari utente",
            category: DizionariImpostazioni,
            domain: AppCommand,
            default_shortcut: None,
        },
        // ------------------------------------------------------------ Terminale
        KeybindingDescriptor {
            id: "terminal.toggle",
            label: "Avvia / Arresta terminale",
            description: "Avvia o termina la sessione del terminale integrato",
            category: Terminale,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "terminal.restart",
            label: "Riavvia terminale",
            description: "Riavvia la shell del terminale integrato",
            category: Terminale,
            domain: AppCommand,
            default_shortcut: None,
        },
        KeybindingDescriptor {
            id: "terminal.clear",
            label: "Pulisci output terminale",
            description: "Cancella il testo visualizzato nel terminale integrato",
            category: Terminale,
            domain: AppCommand,
            default_shortcut: None,
        },
    ]
}

static DESCRIPTORS: OnceLock<Vec<KeybindingDescriptor>> = OnceLock::new();

/// Restituisce il catalogo statico completo delle azioni configurabili.
pub fn all_descriptors() -> &'static [KeybindingDescriptor] {
    DESCRIPTORS.get_or_init(build_descriptors).as_slice()
}

/// Cerca un descrittore di azione tramite il suo identificativo univoco (es. `"file.new"`).
pub fn descriptor_by_id(id: &str) -> Option<&'static KeybindingDescriptor> {
    all_descriptors().iter().find(|d| d.id == id)
}

/// Mappa risolta e indicizzata tra combinazioni tasti e descrittori d'azione.
#[derive(Debug, Clone, Default)]
pub struct KeybindingMap {
    by_id: HashMap<&'static str, KeyStrokeSpec>,
    by_stroke: HashMap<KeyStrokeSpec, Vec<&'static KeybindingDescriptor>>,
}

impl KeybindingMap {
    /// Costruisce la mappa attiva fondendo i valori predefiniti del catalogo con gli override utente.
    ///
    /// Nella mappa `overrides`:
    /// - chiave assente -> eredita `default_shortcut`;
    /// - `Some(None)` -> scorciatoia rimossa esplicitamente;
    /// - `Some(Some(spec))` -> scorciatoia personalizzata assegnata dall'utente.
    pub fn from_overrides(overrides: &BTreeMap<String, Option<KeyStrokeSpec>>) -> Self {
        let mut by_id = HashMap::new();
        let mut by_stroke: HashMap<KeyStrokeSpec, Vec<&'static KeybindingDescriptor>> =
            HashMap::new();

        for desc in all_descriptors() {
            let effective = match overrides.get(desc.id) {
                Some(custom) => custom.as_ref().map(|s| s.clone().normalized()),
                None => desc.default_shortcut.clone(),
            };

            if let Some(stroke) = effective {
                by_stroke.entry(stroke.clone()).or_default().push(desc);
                by_id.insert(desc.id, stroke);
            }
        }

        Self { by_id, by_stroke }
    }

    /// Risolve una combinazione tasti nell'azione associata (se presente).
    pub fn lookup(&self, stroke: &KeyStrokeSpec) -> Option<&'static KeybindingDescriptor> {
        let norm = stroke.clone().normalized();
        self.by_stroke.get(&norm).and_then(|v| v.first().copied())
    }

    /// Restituisce la combinazione attualmente attiva per l'azione `id`.
    pub fn shortcut_for(&self, id: &str) -> Option<&KeyStrokeSpec> {
        self.by_id.get(id)
    }

    /// Indica se l'azione `id` ha una scorciatoia diversa dal suo valore predefinito.
    pub fn is_overridden(
        &self,
        id: &str,
        overrides: &BTreeMap<String, Option<KeyStrokeSpec>>,
    ) -> bool {
        match (descriptor_by_id(id), overrides.get(id)) {
            (Some(desc), Some(custom)) => {
                let norm_custom = custom.as_ref().map(|s| s.clone().normalized());
                norm_custom != desc.default_shortcut
            }
            _ => false,
        }
    }

    /// Restituisce tutte le altre azioni (diverse da `exclude_id`) che usano la stessa combinazione.
    pub fn find_conflicts(
        &self,
        exclude_id: &str,
        stroke: &KeyStrokeSpec,
    ) -> Vec<&'static KeybindingDescriptor> {
        let norm = stroke.clone().normalized();
        self.by_stroke
            .get(&norm)
            .map(|list| {
                list.iter()
                    .copied()
                    .filter(|d| d.id != exclude_id)
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Filtra il catalogo dei descrittori per categoria opzionale e query testuale case-insensitive.
///
/// La query viene confrontata con etichetta, descrizione, ID azione, nome categoria e scorciatoia
/// attualmente assegnata in `map`.
pub fn filter_descriptors(
    query: &str,
    category: Option<KeybindingCategory>,
    map: &KeybindingMap,
) -> Vec<&'static KeybindingDescriptor> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();

    all_descriptors()
        .iter()
        .filter(|desc| {
            if let Some(cat) = category {
                if desc.category != cat {
                    return false;
                }
            }
            if tokens.is_empty() {
                return true;
            }

            let label_l = desc.label.to_ascii_lowercase();
            let desc_l = desc.description.to_ascii_lowercase();
            let id_l = desc.id.to_ascii_lowercase();
            let cat_l = desc.category.label().to_ascii_lowercase();
            let shortcut_l = map
                .shortcut_for(desc.id)
                .map(|s| s.to_string().to_ascii_lowercase())
                .unwrap_or_default();

            tokens.iter().all(|tok| {
                label_l.contains(tok)
                    || desc_l.contains(tok)
                    || id_l.contains(tok)
                    || cat_l.contains(tok)
                    || shortcut_l.contains(tok)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalogo_id_univoci_e_nessun_conflitto_predefinito() {
        let mut ids = HashSet::new();
        let mut strokes = HashMap::new();

        for desc in all_descriptors() {
            assert!(ids.insert(desc.id), "ID duplicato: {}", desc.id);
            if let Some(ref stroke) = desc.default_shortcut {
                if let Some(prev_id) = strokes.insert(stroke.clone(), desc.id) {
                    panic!(
                        "Conflitto predefinito su {}: {} vs {}",
                        stroke, prev_id, desc.id
                    );
                }
            }
        }
    }

    #[test]
    fn parsing_e_normalizzazione_keystroke() {
        let s1 = KeyStrokeSpec::parse("ctrl+shift+z").unwrap();
        assert_eq!(s1.to_string(), "Ctrl+Shift+Z");

        let s2 = KeyStrokeSpec::parse("Control + Backspace").unwrap();
        assert_eq!(s2.to_string(), "Ctrl+Backspace");

        let s3 = KeyStrokeSpec::parse("ctrl+/").unwrap();
        assert_eq!(s3.to_string(), "Ctrl+Slash");

        let s4 = KeyStrokeSpec::parse("Ctrl++").unwrap();
        assert_eq!(s4.to_string(), "Ctrl+Equal");

        assert!(KeyStrokeSpec::parse("").is_err());
        assert!(KeyStrokeSpec::parse("Ctrl+").is_err());
        assert!(KeyStrokeSpec::parse("MetaAlt+K").is_err());
    }

    #[test]
    fn risoluzione_override_rimozione_e_conflitti() {
        let mut overrides = BTreeMap::new();
        // Rimuove Ctrl+N
        overrides.insert("file.new".to_string(), None);
        // Riassegna file.open a Ctrl+S (creando conflitto intenzionale con file.save)
        let ctrl_s = KeyStrokeSpec::parse("Ctrl+S").unwrap();
        overrides.insert("file.open".to_string(), Some(ctrl_s.clone()));

        let map = KeybindingMap::from_overrides(&overrides);
        assert!(map.shortcut_for("file.new").is_none());
        assert!(map.lookup(&KeyStrokeSpec::parse("Ctrl+N").unwrap()).is_none());
        assert!(map.is_overridden("file.new", &overrides));
        assert!(map.is_overridden("file.open", &overrides));
        assert!(!map.is_overridden("file.save", &overrides));

        let conflitti = map.find_conflicts("file.open", &ctrl_s);
        assert_eq!(conflitti.len(), 1);
        assert_eq!(conflitti[0].id, "file.save");
    }

    #[test]
    fn filtro_ricerca_per_testo_categoria_e_scorciatoia() {
        let map = KeybindingMap::from_overrides(&BTreeMap::new());
        let res_backspace = filter_descriptors("backspace", None, &map);
        assert_eq!(res_backspace.len(), 1);
        assert_eq!(res_backspace[0].id, "edit.delete_word_backward");

        let res_cat = filter_descriptors("", Some(KeybindingCategory::Modifica), &map);
        assert!(res_cat.len() >= 7);
        assert!(res_cat
            .iter()
            .all(|d| d.category == KeybindingCategory::Modifica));
    }
}

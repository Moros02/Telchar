//! Opzioni di compilazione stile TeXstudio, meta-comandi (`txs:///...`), comandi
//! definiti dall'utente (es. `pdflatex -synctex=1 "&%" %.tex`), espansione segnaposto
//! e risoluzione delle catene pipe (`cmd1 | cmd2`).
//!
//! Modulo puro in `telchar-core`: nessuna dipendenza dalla GUI o da processi OS.

use crate::profile::Engine;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

/// Meta-comandi configurabili nella schermata Opzioni -> Compilazione (stile TeXstudio).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MetaCommands {
    /// Es. `"txs:///compile | txs:///view"`
    pub compila_e_visualizza: String,
    /// Es. `"txs:///pdflatex"` oppure `"txs:///CompilazioneCustom"`
    pub compilatore_predefinito: String,
    /// Es. `"txs:///view-pdf"`
    pub visualizzatore_predefinito: String,
    /// Es. `"txs:///view-pdf-internal --embedded"`
    pub visualizzatore_pdf: String,
    /// Es. `"txs:///biber"` oppure `"txs:///bibtex"`
    pub bibliografia: String,
    /// Es. `"txs:///makeindex"`
    pub indice: String,
    /// Es. `"txs:///makeglossaries"`
    pub glossario: String,
    /// Es. `"txs:///latex | txs:///dvips | txs:///view-ps"`
    pub catena_ps: String,
}

impl Default for MetaCommands {
    fn default() -> Self {
        Self {
            compila_e_visualizza: "txs:///compile | txs:///view".to_string(),
            compilatore_predefinito: "txs:///pdflatex".to_string(),
            visualizzatore_predefinito: "txs:///view-pdf".to_string(),
            visualizzatore_pdf: "txs:///view-pdf-internal --embedded".to_string(),
            bibliografia: "txs:///biber".to_string(),
            indice: "txs:///makeindex".to_string(),
            glossario: "txs:///makeglossaries".to_string(),
            catena_ps: "txs:///latex | txs:///dvips | txs:///view-ps".to_string(),
        }
    }
}

/// Comando personalizzato definito dall'utente (es. `CompilazioneCustom` -> `pdflatex -synctex=1 "&%" %.tex`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserCommand {
    /// Identificativo univoco richiamabile come `txs:///<id>` (es. `"CompilazioneCustom"`).
    pub id: String,
    /// Riga di comando con segnaposto TeXstudio (`%`, `%.tex`, `"&%"`, `?ame`, ecc.).
    pub comando: String,
}

impl UserCommand {
    pub fn new(id: impl Into<String>, comando: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            comando: comando.into(),
        }
    }

    /// Preset rapido per compilazione veloce con preambolo precompilato `.fmt` (`"&%"`).
    pub fn preset_fmt_veloce() -> Self {
        Self {
            id: "CompilazioneCustom".to_string(),
            comando: r#"pdflatex -synctex=1 "&%" %.tex"#.to_string(),
        }
    }
}

/// Politica di visualizzazione dello standard output (stdout) nel pannello log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StdoutPolicy {
    #[default]
    SoloComandiUtente,
    Sempre,
    Mai,
}

impl StdoutPolicy {
    pub const ALL: [StdoutPolicy; 3] = [
        StdoutPolicy::SoloComandiUtente,
        StdoutPolicy::Sempre,
        StdoutPolicy::Mai,
    ];
}

impl fmt::Display for StdoutPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StdoutPolicy::SoloComandiUtente => {
                write!(f, "Solo per i comandi definiti dall'utente")
            }
            StdoutPolicy::Sempre => write!(f, "Sempre"),
            StdoutPolicy::Mai => write!(f, "Mai"),
        }
    }
}

/// Flag e parametri comportamentali della sezione "Opzioni di compilazione".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompilationFlags {
    pub controlla_bibliografia: bool,
    pub mostra_messaggi_avvio: bool,
    pub riusa_istanza_visualizzatore: bool,
    pub sostituisci_variabili_ambiente: bool,
    pub mostra_log_su_errore: bool,
    pub interpreta_commenti_magici: bool,
    pub modalita_interattiva_build: bool,
    pub mostra_stdout: StdoutPolicy,
    pub max_cicli_compilazione: u32,
}

impl Default for CompilationFlags {
    fn default() -> Self {
        Self {
            controlla_bibliografia: true,
            mostra_messaggi_avvio: true,
            riusa_istanza_visualizzatore: true,
            sostituisci_variabili_ambiente: false,
            mostra_log_su_errore: true,
            interpreta_commenti_magici: true,
            modalita_interattiva_build: false,
            mostra_stdout: StdoutPolicy::SoloComandiUtente,
            max_cicli_compilazione: 5,
        }
    }
}

/// Percorsi di ricerca aggiuntivi per log, PDF ed eseguibili (`$PATH`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdditionalSearchPaths {
    pub file_registro: String,
    pub file_pdf: String,
    pub comandi_path: String,
}

/// Configurazione completa della schermata Opzioni -> Compilazione.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildOptions {
    pub meta: MetaCommands,
    #[serde(rename = "user_command")]
    pub comandi_utente: Vec<UserCommand>,
    pub opzioni: CompilationFlags,
    pub percorsi_aggiuntivi: AdditionalSearchPaths,
}

impl BuildOptions {
    /// Elenco di opzioni predefinite per il menu a tendina del compilatore predefinito,
    /// includendo sia i motori standard sia eventuali comandi utente configurati.
    pub fn opzioni_compilatore_disponibili(&self) -> Vec<String> {
        let mut elenco = vec![
            "txs:///pdflatex".to_string(),
            "txs:///xelatex".to_string(),
            "txs:///lualatex".to_string(),
            "txs:///tectonic".to_string(),
            "txs:///latexmk".to_string(),
        ];
        for cmd in &self.comandi_utente {
            let id = cmd.id.trim();
            if !id.is_empty() {
                let uri = format!("txs:///{id}");
                if !elenco.contains(&uri) {
                    elenco.push(uri);
                }
            }
        }
        elenco
    }

    /// Deduce un `Engine` di Telchar se `compilatore_predefinito` punta a uno dei motori
    /// nativi (direttamente o tramite un comando utente che invoca quel binario).
    pub fn motore_dedotto(&self) -> Option<Engine> {
        let comp = self.meta.compilatore_predefinito.trim();
        match comp {
            "txs:///pdflatex" => Some(Engine::PdfLatex),
            "txs:///xelatex" => Some(Engine::XeLatex),
            "txs:///lualatex" => Some(Engine::LuaLatex),
            "txs:///tectonic" => Some(Engine::Tectonic),
            "txs:///latexmk" => Some(Engine::Latexmk),
            _ => {
                let ctx = CommandContext::new(PathBuf::from("main.tex"));
                let passi = risolvi_catena(comp, self, &ctx).ok()?;
                for passo in passi {
                    if let ResolvedStep::External { program, .. } = passo {
                        let nome = Path::new(&program)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&program)
                            .to_ascii_lowercase();
                        if let Some(eng) = Engine::from_name(&nome) {
                            return Some(eng);
                        }
                    }
                }
                None
            }
        }
    }

    /// Cerca un comando utente per identificativo (`id`).
    pub fn trova_comando_utente(&self, id: &str) -> Option<&UserCommand> {
        self.comandi_utente
            .iter()
            .find(|c| c.id.trim().eq_ignore_ascii_case(id.trim()))
    }
}

// ----------------------------------------------------------------------------- risoluzione comandi

/// Contesto del file corrente/radice usato per espandere i segnaposto TeXstudio (`%`, `%.tex`, `?ame`).
#[derive(Debug, Clone)]
pub struct CommandContext {
    /// File radice del progetto (es. `/progetto/main.tex`).
    pub root_file: PathBuf,
    /// File attualmente aperto nell'editor (se diverso dalla radice).
    pub current_file: Option<PathBuf>,
    /// Variabili d'ambiente esplicite (se vuote e `sostituisci_env == true`, si usa `std::env::var`).
    pub env: Vec<(String, String)>,
}

impl CommandContext {
    pub fn new(root_file: impl Into<PathBuf>) -> Self {
        Self {
            root_file: root_file.into(),
            current_file: None,
            env: Vec::new(),
        }
    }

    pub fn with_current(mut self, current: impl Into<PathBuf>) -> Self {
        self.current_file = Some(current.into());
        self
    }

    fn root_stem(&self) -> String {
        self.root_file
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("main")
            .to_string()
    }

    fn root_filename(&self) -> String {
        self.root_file
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("main.tex")
            .to_string()
    }

    fn root_dir_with_sep(&self) -> String {
        match self.root_file.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => {
                let mut s = dir.to_string_lossy().into_owned();
                if !s.ends_with('/') && !s.ends_with('\\') {
                    s.push(std::path::MAIN_SEPARATOR);
                }
                s
            }
            _ => String::new(),
        }
    }

    fn current_or_root(&self) -> &Path {
        self.current_file.as_deref().unwrap_or(&self.root_file)
    }

    fn current_stem(&self) -> String {
        self.current_or_root()
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("main")
            .to_string()
    }

    fn current_filename(&self) -> String {
        self.current_or_root()
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("main.tex")
            .to_string()
    }

    fn lookup_env(&self, name: &str) -> Option<String> {
        if let Some((_, v)) = self.env.iter().find(|(k, _)| k == name) {
            return Some(v.clone());
        }
        std::env::var(name).ok()
    }
}

/// Singolo passo eseguibile prodotto dalla risoluzione di un comando o di una catena `|`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedStep {
    /// Eseguibile esterno con argomenti gia' tokenizzati ed espansi.
    External {
        program: String,
        args: Vec<String>,
        is_user_command: bool,
        raw_expanded: String,
    },
    /// Apertura/aggiornamento del visualizzatore PDF interno di Telchar (`txs:///view` / `txs:///view-pdf`).
    InternalPdfView { embedded: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandResolveError {
    EmptyCommand,
    UnclosedQuote,
    CycleDetected(String),
    UnknownMetaCommand(String),
}

impl fmt::Display for CommandResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommandResolveError::EmptyCommand => write!(f, "comando vuoto"),
            CommandResolveError::UnclosedQuote => {
                write!(f, "virgolette non chiuse nella riga di comando")
            }
            CommandResolveError::CycleDetected(id) => {
                write!(f, "riferimento circolare rilevato per «{id}»")
            }
            CommandResolveError::UnknownMetaCommand(uri) => {
                write!(f, "meta-comando o comando utente sconosciuto: «{uri}»")
            }
        }
    }
}

impl std::error::Error for CommandResolveError {}

/// Espande i segnaposto stile TeXstudio (`%`, `%.tex`, `"&%"`, `?ame`, `?am`, `?a`, `?c:ame`, `?c:am`)
/// e, se `sostituisci_env` e' `true`, anche le variabili d'ambiente (`$VAR`, `${VAR}`, `%VAR%`).
pub fn espandi_segnaposto_comando(
    template: &str,
    ctx: &CommandContext,
    sostituisci_env: bool,
) -> String {
    let input = if sostituisci_env {
        espandi_variabili_ambiente(template, ctx)
    } else {
        template.to_string()
    };

    let root_stem = ctx.root_stem();
    let root_filename = ctx.root_filename();
    let root_dir = ctx.root_dir_with_sep();
    let curr_stem = ctx.current_stem();
    let curr_filename = ctx.current_filename();

    let mut out = String::with_capacity(input.len() + 32);
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        // Segnaposto TeXstudio con prefisso `?`
        if chars[i] == '?' {
            let rest: String = chars[i..].iter().collect();
            if rest.starts_with("?c:ame") {
                out.push_str(&curr_filename);
                i += 6;
                continue;
            }
            if rest.starts_with("?c:am") {
                out.push_str(&curr_stem);
                i += 5;
                continue;
            }
            if rest.starts_with("?c:me") {
                out.push_str(&curr_filename);
                i += 5;
                continue;
            }
            if rest.starts_with("?c:m") {
                out.push_str(&curr_stem);
                i += 4;
                continue;
            }
            if rest.starts_with("?ame") {
                out.push_str(&root_filename);
                i += 4;
                continue;
            }
            if rest.starts_with("?am") {
                out.push_str(&root_stem);
                i += 3;
                continue;
            }
            if rest.starts_with("?a") {
                out.push_str(&root_dir);
                i += 2;
                continue;
            }
        }

        // Segnaposto `%` (incluso `"&%"` -> `"&main"`, `%.tex` -> `main.tex`, `%.pdf` -> `main.pdf`)
        if chars[i] == '%' {
            if i + 1 < chars.len() && chars[i + 1] == '%' {
                out.push('%');
                i += 2;
                continue;
            }
            out.push_str(&root_stem);
            i += 1;
            continue;
        }

        out.push(chars[i]);
        i += 1;
    }

    out
}

fn espandi_variabili_ambiente(input: &str, ctx: &CommandContext) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() {
            if chars[i + 1] == '{' {
                if let Some(end) = chars[i + 2..].iter().position(|&c| c == '}') {
                    let var_name: String = chars[i + 2..i + 2 + end].iter().collect();
                    if let Some(val) = ctx.lookup_env(&var_name) {
                        out.push_str(&val);
                    }
                    i += 3 + end;
                    continue;
                }
            } else if chars[i + 1].is_ascii_alphabetic() || chars[i + 1] == '_' {
                let mut end = i + 1;
                while end < chars.len()
                    && (chars[end].is_ascii_alphanumeric() || chars[end] == '_')
                {
                    end += 1;
                }
                let var_name: String = chars[i + 1..end].iter().collect();
                if let Some(val) = ctx.lookup_env(&var_name) {
                    out.push_str(&val);
                }
                i = end;
                continue;
            }
        }
        // Sintassi Windows `%VAR%` (solo se identificativo valido racchiuso tra due `%` senza spazi)
        if chars[i] == '%' && i + 2 < chars.len() && chars[i + 1].is_ascii_alphabetic() {
            let mut end = i + 1;
            while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                end += 1;
            }
            if end < chars.len() && chars[end] == '%' {
                let var_name: String = chars[i + 1..end].iter().collect();
                if let Some(val) = ctx.lookup_env(&var_name) {
                    out.push_str(&val);
                    i = end + 1;
                    continue;
                }
            }
        }

        out.push(chars[i]);
        i += 1;
    }

    out
}

/// Divide una riga di comando in `(programma, argomenti)` rispettando virgolette doppie `"..."`,
/// singole `'...'` e sequenze di escape `\"` / `\'` (necessario per comandi complessi come
/// `latexmk -pdflatex="pdflatex -synctex=1 \"&%\" -interaction=nonstopmode" %.tex`).
pub fn tokenizza_comando(cmd_line: &str) -> Result<(String, Vec<String>), CommandResolveError> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;

    let chars: Vec<char> = cmd_line.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) => {
                if c == '\\' && i + 1 < chars.len() && (chars[i + 1] == q || chars[i + 1] == '\\')
                {
                    current.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if c == q {
                    quote = None;
                } else {
                    current.push(c);
                }
                i += 1;
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                    in_token = true;
                    i += 1;
                } else if c.is_whitespace() {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                    i += 1;
                } else {
                    current.push(c);
                    in_token = true;
                    i += 1;
                }
            }
        }
    }

    if quote.is_some() {
        return Err(CommandResolveError::UnclosedQuote);
    }

    if in_token {
        tokens.push(current);
    }

    if tokens.is_empty() {
        return Err(CommandResolveError::EmptyCommand);
    }

    let program = tokens.remove(0);
    Ok((program, tokens))
}

/// Divide una catena di comandi separati da `|` ignorando eventuali `|` racchiusi tra virgolette.
pub fn dividi_catena_pipe(expr: &str) -> Vec<String> {
    let mut parti = Vec::new();
    let mut corrente = String::new();
    let mut quote: Option<char> = None;
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) => {
                if c == '\\' && i + 1 < chars.len() && (chars[i + 1] == q || chars[i + 1] == '\\')
                {
                    corrente.push(c);
                    corrente.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if c == q {
                    quote = None;
                }
                corrente.push(c);
                i += 1;
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                    corrente.push(c);
                    i += 1;
                } else if c == '|' {
                    let trimmed = corrente.trim().to_string();
                    if !trimmed.is_empty() {
                        parti.push(trimmed);
                    }
                    corrente.clear();
                    i += 1;
                } else {
                    corrente.push(c);
                    i += 1;
                }
            }
        }
    }

    let trimmed = corrente.trim().to_string();
    if !trimmed.is_empty() {
        parti.push(trimmed);
    }
    parti
}

/// Risolve un'espressione di compilazione (meta-comando `txs:///...`, catena con `|`, oppure
/// comando utente/esterno diretto come `pdflatex -synctex=1 "&%" %.tex`) in una sequenza
/// ordinata di [`ResolvedStep`].
pub fn risolvi_catena(
    expr: &str,
    options: &BuildOptions,
    ctx: &CommandContext,
) -> Result<Vec<ResolvedStep>, CommandResolveError> {
    let mut visitati = HashSet::new();
    risolvi_catena_ricorsiva(expr, options, ctx, false, &mut visitati)
}

/// Risolve direttamente un [`UserCommand`] definito dall'utente marcando i passi esterni come
/// comandi utente (`is_user_command = true`).
pub fn risolvi_comando_utente(
    cmd: &UserCommand,
    options: &BuildOptions,
    ctx: &CommandContext,
) -> Result<Vec<ResolvedStep>, CommandResolveError> {
    let mut visitati = HashSet::new();
    if !cmd.id.trim().is_empty() {
        visitati.insert(format!("txs:///{}", cmd.id.trim().to_ascii_lowercase()));
    }
    risolvi_catena_ricorsiva(&cmd.comando, options, ctx, true, &mut visitati)
}

fn risolvi_catena_ricorsiva(
    expr: &str,
    options: &BuildOptions,
    ctx: &CommandContext,
    is_user_command: bool,
    visitati: &mut HashSet<String>,
) -> Result<Vec<ResolvedStep>, CommandResolveError> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err(CommandResolveError::EmptyCommand);
    }

    let segmenti = dividi_catena_pipe(trimmed);
    let mut passi = Vec::new();

    for segmento in segmenti {
        if let Some(uri_rest) = segmento.strip_prefix("txs:///") {
            let mut parti_uri = uri_rest.splitn(2, char::is_whitespace);
            let nome = parti_uri.next().unwrap_or("").trim();
            let args_extra = parti_uri.next().unwrap_or("").trim();
            let chiave_ciclo = format!("txs:///{}", nome.to_ascii_lowercase());

            if !visitati.insert(chiave_ciclo.clone()) {
                return Err(CommandResolveError::CycleDetected(format!("txs:///{nome}")));
            }

            let risolti = match nome {
                "compile" => risolvi_catena_ricorsiva(
                    &options.meta.compilatore_predefinito,
                    options,
                    ctx,
                    is_user_command,
                    visitati,
                )?,
                "view" => risolvi_catena_ricorsiva(
                    &options.meta.visualizzatore_predefinito,
                    options,
                    ctx,
                    is_user_command,
                    visitati,
                )?,
                "view-pdf" => risolvi_catena_ricorsiva(
                    &options.meta.visualizzatore_pdf,
                    options,
                    ctx,
                    is_user_command,
                    visitati,
                )?,
                "view-pdf-internal" => {
                    let embedded = args_extra.contains("--embedded") || args_extra.is_empty();
                    vec![ResolvedStep::InternalPdfView { embedded }]
                }
                "bibliography" => risolvi_catena_ricorsiva(
                    &options.meta.bibliografia,
                    options,
                    ctx,
                    is_user_command,
                    visitati,
                )?,
                "index" => risolvi_catena_ricorsiva(
                    &options.meta.indice,
                    options,
                    ctx,
                    is_user_command,
                    visitati,
                )?,
                "glossary" => risolvi_catena_ricorsiva(
                    &options.meta.glossario,
                    options,
                    ctx,
                    is_user_command,
                    visitati,
                )?,
                "ps-chain" => risolvi_catena_ricorsiva(
                    &options.meta.catena_ps,
                    options,
                    ctx,
                    is_user_command,
                    visitati,
                )?,
                "pdflatex" => vec![costruisci_passo_esterno(
                    &format!("pdflatex -synctex=1 -interaction=nonstopmode -file-line-error {args_extra} %.tex"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "xelatex" => vec![costruisci_passo_esterno(
                    &format!("xelatex -synctex=1 -interaction=nonstopmode -file-line-error {args_extra} %.tex"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "lualatex" => vec![costruisci_passo_esterno(
                    &format!("lualatex -synctex=1 -interaction=nonstopmode -file-line-error {args_extra} %.tex"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "tectonic" => vec![costruisci_passo_esterno(
                    &format!("tectonic -X compile --synctex {args_extra} %.tex"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "latexmk" => vec![costruisci_passo_esterno(
                    &format!("latexmk -pdf -synctex=1 -interaction=nonstopmode -file-line-error {args_extra} %.tex"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "biber" => vec![costruisci_passo_esterno(
                    &format!("biber {args_extra} %"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "bibtex" => vec![costruisci_passo_esterno(
                    &format!("bibtex {args_extra} %"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "makeindex" => vec![costruisci_passo_esterno(
                    &format!("makeindex {args_extra} %.idx"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "makeglossaries" => vec![costruisci_passo_esterno(
                    &format!("makeglossaries {args_extra} %"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "latex" => vec![costruisci_passo_esterno(
                    &format!("latex -interaction=nonstopmode {args_extra} %.tex"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "dvips" => vec![costruisci_passo_esterno(
                    &format!("dvips {args_extra} %.dvi"),
                    options,
                    ctx,
                    is_user_command,
                )?],
                "view-ps" => vec![ResolvedStep::InternalPdfView { embedded: true }],
                other => {
                    if let Some(user_cmd) = options.trova_comando_utente(other) {
                        let cmd_completo = if args_extra.is_empty() {
                            user_cmd.comando.clone()
                        } else {
                            format!("{} {args_extra}", user_cmd.comando)
                        };
                        risolvi_catena_ricorsiva(&cmd_completo, options, ctx, true, visitati)?
                    } else {
                        visitati.remove(&chiave_ciclo);
                        return Err(CommandResolveError::UnknownMetaCommand(format!(
                            "txs:///{other}"
                        )));
                    }
                }
            };

            visitati.remove(&chiave_ciclo);
            passi.extend(risolti);
        } else {
            passi.push(costruisci_passo_esterno(
                &segmento,
                options,
                ctx,
                is_user_command,
            )?);
        }
    }

    Ok(passi)
}

fn costruisci_passo_esterno(
    template: &str,
    options: &BuildOptions,
    ctx: &CommandContext,
    is_user_command: bool,
) -> Result<ResolvedStep, CommandResolveError> {
    let espanso = espandi_segnaposto_comando(
        template,
        ctx,
        options.opzioni.sostituisci_variabili_ambiente,
    );
    let (program, args) = tokenizza_comando(&espanso)?;
    Ok(ResolvedStep::External {
        program,
        args,
        is_user_command,
        raw_expanded: espanso,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn espande_comando_fmt_precompilato_stile_texstudio() {
        let ctx = CommandContext::new("/progetti/tesi/main.tex");
        let cmd = r#"pdflatex -synctex=1 "&%" %.tex"#;
        let espanso = espandi_segnaposto_comando(cmd, &ctx, false);
        assert_eq!(espanso, r#"pdflatex -synctex=1 "&main" main.tex"#);

        let (prog, args) = tokenizza_comando(&espanso).unwrap();
        assert_eq!(prog, "pdflatex");
        assert_eq!(args, vec!["-synctex=1", "&main", "main.tex"]);
    }

    #[test]
    fn espande_comando_latexmk_con_virgolette_annidate_dello_screenshot() {
        let ctx = CommandContext::new("C:\\tesi\\elaborato.tex");
        let cmd = r#"latexmk -pdf -silent -pdflatex="pdflatex -synctex=1 \"&%\" -interaction=nonstopmode" %.tex"#;
        let espanso = espandi_segnaposto_comando(cmd, &ctx, false);
        let (prog, args) = tokenizza_comando(&espanso).unwrap();
        assert_eq!(prog, "latexmk");
        assert_eq!(
            args,
            vec![
                "-pdf",
                "-silent",
                r#"-pdflatex=pdflatex -synctex=1 "&elaborato" -interaction=nonstopmode"#,
                "elaborato.tex",
            ]
        );
    }

    #[test]
    fn risolve_catena_compila_e_visualizza_con_comando_utente() {
        let mut opts = BuildOptions::default();
        opts.comandi_utente.push(UserCommand::preset_fmt_veloce());
        opts.meta.compilatore_predefinito = "txs:///CompilazioneCustom".to_string();

        let ctx = CommandContext::new("/progetto/main.tex");
        let passi = risolvi_catena(&opts.meta.compila_e_visualizza, &opts, &ctx).unwrap();

        assert_eq!(passi.len(), 2);
        assert_eq!(
            passi[0],
            ResolvedStep::External {
                program: "pdflatex".to_string(),
                args: vec![
                    "-synctex=1".to_string(),
                    "&main".to_string(),
                    "main.tex".to_string(),
                ],
                is_user_command: true,
                raw_expanded: r#"pdflatex -synctex=1 "&main" main.tex"#.to_string(),
            }
        );
        assert_eq!(passi[1], ResolvedStep::InternalPdfView { embedded: true });
    }

    #[test]
    fn rileva_ciclo_nei_meta_comandi_senza_overflow() {
        let mut opts = BuildOptions::default();
        opts.comandi_utente
            .push(UserCommand::new("LoopA", "txs:///LoopB"));
        opts.comandi_utente
            .push(UserCommand::new("LoopB", "txs:///LoopA"));

        let ctx = CommandContext::new("main.tex");
        let err = risolvi_catena("txs:///LoopA", &opts, &ctx).unwrap_err();
        assert!(matches!(err, CommandResolveError::CycleDetected(_)));
    }

    #[test]
    fn sostituisce_variabili_ambiente_solo_se_abilitato() {
        let mut ctx = CommandContext::new("main.tex");
        ctx.env
            .push(("TEX_FMT_PREFIX".to_string(), "preambolo".to_string()));

        let tpl = r#"pdflatex -synctex=1 "&$TEX_FMT_PREFIX" %.tex"#;
        assert_eq!(
            espandi_segnaposto_comando(tpl, &ctx, false),
            r#"pdflatex -synctex=1 "&$TEX_FMT_PREFIX" main.tex"#
        );
        assert_eq!(
            espandi_segnaposto_comando(tpl, &ctx, true),
            r#"pdflatex -synctex=1 "&preambolo" main.tex"#
        );
    }

    #[test]
    fn motore_dedotto_riconosce_motore_da_meta_o_comando_utente() {
        let mut opts = BuildOptions::default();
        assert_eq!(opts.motore_dedotto(), Some(Engine::PdfLatex));

        opts.meta.compilatore_predefinito = "txs:///xelatex".to_string();
        assert_eq!(opts.motore_dedotto(), Some(Engine::XeLatex));

        opts.comandi_utente.push(UserCommand::new(
            "LuaVeloce",
            r#"lualatex --fmt=% %.tex"#,
        ));
        opts.meta.compilatore_predefinito = "txs:///LuaVeloce".to_string();
        assert_eq!(opts.motore_dedotto(), Some(Engine::LuaLatex));
    }

    #[test]
    fn modalita_interattiva_build_ha_default_false() {
        let flags = CompilationFlags::default();
        assert!(!flags.modalita_interattiva_build);

        let parsed: BuildOptions = toml::from_str("").unwrap();
        assert!(!parsed.opzioni.modalita_interattiva_build);
    }
}

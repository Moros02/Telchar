//! Fusione deterministica di dizionari locali, candidati dell'LSP e dati utente, con ranking a
//! 4 fasce. Funzione pura: nessun I/O, nessun orologio (l'istante corrente e' un parametro).
//!
//! Fasce, nell'ordine: `Supersede` (ordine di `supersede.tcwl`), `PrefixMatch`, `SubstringMatch`
//! (punteggio totale decrescente, poi nome piu' corto, poi ordine alfabetico), `LspFallback`
//! (presenti solo nell'LSP).

use super::parser::{command_key, DictEntry, PESO_PREDEFINITO};
use super::user_config::{FrequentEntry, ScoresConfig};
use crate::completion::{CompletionCandidate, CompletionCategory};
use crate::syntax::{CommandArgContext, DocumentZone, SyntaxContext};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Bonus quando zona o ambiente coincidono esattamente con la restrizione della voce.
pub const BONUS_CONTESTO: f32 = 20.0;
/// Tetto del bonus frecency.
pub const FRECENCY_MAX: f32 = 30.0;
/// Punteggio dei candidati presenti solo nell'LSP.
const SCORE_LSP: f32 = 5.0;
/// Idem, per le macro interne (contengono `@`).
const SCORE_LSP_INTERNO: f32 = 1.0;
/// Peso del decadimento quando manca l'ultimo uso (vecchio formato `scores.tcwl`).
const PESO_SENZA_DATA: f32 = 0.3;

const ORA: u64 = 3_600;
const GIORNO: u64 = 24 * ORA;
const SETTIMANA: u64 = 7 * GIORNO;
const MESE: u64 = 30 * GIORNO;

/// Peso di decadimento in base ai secondi trascorsi dall'ultimo uso: <= 1 ora 1.0, <= 24 ore 0.6,
/// <= 7 giorni 0.3, > 30 giorni 0.1. Tra 7 e 30 giorni la specifica non dice nulla: si usa 0.2
/// (a meta' tra i due estremi) per evitare un salto da 0.3 a 0.1.
pub fn frecency_weight(elapsed_secs: u64) -> f32 {
    if elapsed_secs <= ORA {
        1.0
    } else if elapsed_secs <= GIORNO {
        0.6
    } else if elapsed_secs <= SETTIMANA {
        0.3
    } else if elapsed_secs <= MESE {
        0.2
    } else {
        0.1
    }
}

/// `min(30, contatore * peso(now - ultimo_uso))`. Orologio indietro (ultimo uso nel futuro) =
/// tempo trascorso zero. Senza data (solo contatore) si usa un peso neutro.
pub fn frecency_bonus(entry: &FrequentEntry, now: u64) -> f32 {
    let peso = match entry.last_used {
        Some(ultimo) => frecency_weight(now.saturating_sub(ultimo)),
        None => PESO_SENZA_DATA,
    };
    (entry.count as f32 * peso).min(FRECENCY_MAX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RankTier {
    Supersede,
    PrefixMatch,
    SubstringMatch,
    LspFallback,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RankedCandidate {
    pub candidate: CompletionCandidate,
    pub tier: RankTier,
    pub score: f32,
    /// Chiave canonica (`\frac`) o testo dell'argomento (`eq:pitagora`).
    pub key: String,
    /// Caratteri di cui portare il cursore a sinistra dopo l'inserimento (0 per candidati LSP
    /// e argomenti).
    pub cursor_back: usize,
}

/// Elementi del progetto per il completamento degli argomenti (estratti dal CST, Fase 2): servono
/// anche quando l'LSP non e' attivo.
#[derive(Debug, Clone, Default)]
pub struct LocalSources {
    pub labels: Vec<String>,
    pub citations: Vec<String>,
    pub files: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RankOptions {
    /// Secondi Unix correnti, per la frecency.
    pub now: u64,
    /// Richiesta esplicita (Ctrl+Spazio): in un commento il popup si apre comunque.
    pub explicit: bool,
    /// Se `true` le voci con zona/ambiente incompatibile sono nascoste; se `false` restano
    /// visibili ma senza bonus. `#p` fuori dal preambolo e' nascosto sempre.
    pub strict_context: bool,
    pub max_results: Option<usize>,
}

impl Default for RankOptions {
    fn default() -> Self {
        Self {
            now: 0,
            explicit: false,
            strict_context: true,
            max_results: None,
        }
    }
}

pub struct RankInput<'a> {
    /// Testo digitato dall'inizio del token (con o senza `\` iniziale per i comandi).
    pub prefix: &'a str,
    pub context: &'a SyntaxContext,
    /// Voci dei dizionari caricati (base + pacchetti), nell'ordine di caricamento.
    pub entries: &'a [DictEntry],
    pub lsp: &'a [CompletionCandidate],
    /// Chiavi di `supersede.tcwl` nell'ordine delle righe.
    pub supersede: &'a [String],
    pub scores: &'a ScoresConfig,
    pub sources: &'a LocalSources,
    pub options: &'a RankOptions,
}

// ------------------------------------------------------------------------------ argomenti

/// Che cosa si completa dentro l'argomento di un comando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgKind {
    Reference,
    Citation,
    File,
    Environment,
    Package,
}

const COMANDI_RIFERIMENTO: &[&str] = &[
    "ref", "eqref", "pageref", "autoref", "cref", "Cref", "vref", "nameref",
];
const COMANDI_CITAZIONE: &[&str] = &[
    "cite", "citep", "citet", "citeauthor", "citeyear", "parencite", "textcite", "autocite",
    "footcite", "nocite", "fullcite",
];
const COMANDI_FILE: &[&str] = &[
    "input", "include", "includegraphics", "bibliography", "addbibresource", "lstinputlisting",
];
const COMANDI_PACCHETTO: &[&str] = &["usepackage", "RequirePackage", "documentclass"];

/// Tipo di completamento dell'argomento in cui si trova il cursore; `None` = argomento generico,
/// quindi si completano comandi come nel testo normale. Conta solo il primo argomento
/// obbligatorio (vedi `CommandArgContext::arg_index`).
pub fn arg_kind(arg: &CommandArgContext) -> Option<ArgKind> {
    if arg.arg_index != 0 {
        return None;
    }
    let c = arg.command.trim_start_matches('\\');
    if COMANDI_RIFERIMENTO.contains(&c) {
        Some(ArgKind::Reference)
    } else if COMANDI_CITAZIONE.contains(&c) {
        Some(ArgKind::Citation)
    } else if COMANDI_FILE.contains(&c) {
        Some(ArgKind::File)
    } else if COMANDI_PACCHETTO.contains(&c) {
        Some(ArgKind::Package)
    } else if c == "begin" || c == "end" {
        Some(ArgKind::Environment)
    } else {
        None
    }
}

/// `\eqref` preferisce le label `eq:`.
fn prefisso_label_preferito(comando: &str) -> Option<&'static str> {
    (comando == "eqref").then_some("eq:")
}

// ------------------------------------------------------------------------------ ambienti

/// Dove ha senso scrivere `\begin{nome}`. La classificazione e' incorporata (e non letta dalle
/// flag dei dizionari) perche' le flag di zona dei `.cwl` esterni non sono coerenti sugli
/// ambienti: `#m` puo' voler dire "ambiente matematico" oppure "valido solo in matematica".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvKind {
    /// Solo dentro la matematica: `cases`, `pmatrix`, `Bmatrix`, `aligned`, `split`, `array`...
    MathOnly,
    /// Apre la matematica a partire dal testo: `equation`, `align`, `gather`... Non si annida.
    DisplayMath,
    /// Solo in modalita' testo: `itemize`, `figure`, `tabular`, `center`...
    TextOnly,
    /// Sconosciuto o valido ovunque.
    Any,
}

/// Classe di un ambiente dal nome (asterisco finale ignorato; maiuscole significative:
/// `Bmatrix` e `bmatrix` sono ambienti diversi).
pub fn env_kind(nome: &str) -> EnvKind {
    let base = nome.strip_suffix('*').unwrap_or(nome);
    match base {
        "cases" | "dcases" | "rcases" | "drcases" | "aligned" | "alignedat" | "gathered"
        | "multlined" | "split" | "subarray" | "array" | "matrix" | "pmatrix" | "bmatrix"
        | "Bmatrix" | "vmatrix" | "Vmatrix" | "smallmatrix" | "psmallmatrix" | "bsmallmatrix"
        | "Bsmallmatrix" | "vsmallmatrix" | "Vsmallmatrix" | "lgathered" | "rgathered" => {
            EnvKind::MathOnly
        }
        "equation" | "align" | "alignat" | "flalign" | "gather" | "multline" | "eqnarray"
        | "displaymath" | "math" | "dmath" | "dseries" | "dgroup" | "subequations" => {
            EnvKind::DisplayMath
        }
        "itemize" | "enumerate" | "description" | "figure" | "table" | "tabular" | "tabularx"
        | "longtable" | "center" | "flushleft" | "flushright" | "quote" | "quotation" | "verse"
        | "verbatim" | "abstract" | "document" | "minipage" | "thebibliography" | "frame"
        | "lstlisting" | "tikzpicture" | "wrapfigure" | "titlepage" => EnvKind::TextOnly,
        _ => EnvKind::Any,
    }
}

/// Si puo' proporre `\begin{nome}` nella zona data? Commenti e modalita' non stretta: sempre.
fn env_ammesso(kind: EnvKind, zona: DocumentZone, strict: bool) -> bool {
    if !strict || zona == DocumentZone::Comment {
        return true;
    }
    match zona {
        DocumentZone::Math => matches!(kind, EnvKind::MathOnly | EnvKind::Any),
        DocumentZone::BodyText | DocumentZone::Preamble => kind != EnvKind::MathOnly,
        DocumentZone::Comment => true,
    }
}

/// Bonus per gli ambienti che "appartengono" alla zona corrente.
fn bonus_env(nome: &str, zona: DocumentZone, zone_voce: Option<DocumentZone>) -> f32 {
    match (env_kind(nome), zona) {
        (EnvKind::MathOnly, DocumentZone::Math) => BONUS_CONTESTO,
        (EnvKind::Any, z) if z != DocumentZone::Comment && zone_voce == Some(z) => BONUS_CONTESTO,
        _ => 0.0,
    }
}

// ------------------------------------------------------------------------------ interni

/// Candidato in lavorazione.
struct Voce {
    key: String,
    /// Testo su cui si confronta il prefisso (minuscolo, senza backslash per i comandi).
    nome: String,
    candidate: CompletionCandidate,
    cursor_back: usize,
    score: f32,
    solo_lsp: bool,
}

impl Voce {
    fn lunghezza(&self) -> usize {
        self.nome.chars().count()
    }

    fn in_fascia(self, tier: RankTier) -> RankedCandidate {
        RankedCandidate {
            candidate: self.candidate,
            tier,
            score: self.score,
            key: self.key,
            cursor_back: self.cursor_back,
        }
    }
}

fn nome_comando(testo: &str) -> String {
    testo.trim_start_matches('\\').to_lowercase()
}

/// Chiave canonica di un candidato LSP di tipo comando (anche se l'etichetta non ha `\`).
fn chiave_lsp(c: &CompletionCandidate) -> String {
    if c.label.starts_with('\\') {
        command_key(&c.label)
    } else {
        command_key(&format!("\\{}", c.label.trim()))
    }
}

/// Una voce per chiave, quella di peso maggiore (a parita' la prima), nell'ordine di prima vista.
fn voci_uniche(voci: &[DictEntry]) -> Vec<&DictEntry> {
    let mut ordine: Vec<&DictEntry> = Vec::new();
    let mut posizione: HashMap<&str, usize> = HashMap::new();
    for e in voci {
        match posizione.get(e.key.as_str()) {
            Some(&i) => {
                if e.weight > ordine[i].weight {
                    ordine[i] = e;
                }
            }
            None => {
                posizione.insert(e.key.as_str(), ordine.len());
                ordine.push(e);
            }
        }
    }
    ordine
}

fn voce_compatibile(e: &DictEntry, ctx: &SyntaxContext, strict: bool) -> bool {
    if ctx.zone == DocumentZone::Comment {
        return true;
    }
    if e.zones.preamble_only() && ctx.zone != DocumentZone::Preamble {
        return false;
    }
    if strict {
        if !e.zones.contains(ctx.zone) {
            return false;
        }
        if let Some(env) = &e.env {
            let dentro = ctx
                .active_env
                .as_deref()
                .is_some_and(|attivo| attivo.eq_ignore_ascii_case(env));
            if !dentro {
                return false;
            }
        }
    }
    true
}

fn bonus_contesto(e: &DictEntry, ctx: &SyntaxContext) -> f32 {
    if ctx.zone == DocumentZone::Comment {
        return 0.0;
    }
    let env_coincide = e
        .env
        .as_deref()
        .zip(ctx.active_env.as_deref())
        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    if env_coincide || e.zones.single() == Some(ctx.zone) {
        BONUS_CONTESTO
    } else {
        0.0
    }
}

fn bonus_frecency(scores: &ScoresConfig, chiave: &str, now: u64) -> f32 {
    scores
        .frequent_for(chiave)
        .map_or(0.0, |f| frecency_bonus(&f, now))
}

/// Divide per fascia (prefisso / sottostringa / LSP) e ordina. I candidati che non contengono il
/// prefisso sono scartati.
fn ordina(voci: Vec<Voce>, prefisso: &str) -> Vec<RankedCandidate> {
    let mut gruppo: Vec<(RankTier, bool, Voce)> = Vec::new();
    for v in voci {
        let inizia = v.nome.starts_with(prefisso);
        if !inizia && !v.nome.contains(prefisso) {
            continue;
        }
        let tier = if v.solo_lsp {
            RankTier::LspFallback
        } else if inizia {
            RankTier::PrefixMatch
        } else {
            RankTier::SubstringMatch
        };
        gruppo.push((tier, inizia, v));
    }
    gruppo.sort_by(|a, b| {
        a.0.cmp(&b.0)
            // Nella fascia LSP prima chi inizia con il prefisso.
            .then_with(|| {
                if a.0 == RankTier::LspFallback {
                    b.1.cmp(&a.1)
                } else {
                    Ordering::Equal
                }
            })
            .then_with(|| b.2.score.total_cmp(&a.2.score))
            .then_with(|| a.2.lunghezza().cmp(&b.2.lunghezza()))
            .then_with(|| a.2.nome.cmp(&b.2.nome))
    });
    gruppo
        .into_iter()
        .map(|(tier, _, v)| v.in_fascia(tier))
        .collect()
}

fn tronca(mut risultati: Vec<RankedCandidate>, massimo: Option<usize>) -> Vec<RankedCandidate> {
    if let Some(n) = massimo {
        risultati.truncate(n);
    }
    risultati
}

// ------------------------------------------------------------------------------ comandi

fn candidato_locale(e: &DictEntry, lsp: Option<&CompletionCandidate>) -> CompletionCandidate {
    CompletionCandidate {
        label: e.label.clone(),
        insert_text: e.insert_text.clone(),
        detail: lsp
            .and_then(|c| c.detail.clone())
            .or_else(|| e.package.clone()),
        category: CompletionCategory::Command,
        replace_from: lsp.and_then(|c| c.replace_from),
    }
}

fn rank_commands(input: &RankInput<'_>) -> Vec<RankedCandidate> {
    let ctx = input.context;
    let opzioni = input.options;
    let prefisso = nome_comando(input.prefix);

    // Candidati LSP di tipo comando, una volta per chiave, in ordine di arrivo.
    let mut lsp_ordine: Vec<(String, &CompletionCandidate)> = Vec::new();
    let mut lsp_visti: HashSet<String> = HashSet::new();
    for c in input.lsp {
        if !matches!(
            c.category,
            CompletionCategory::Command | CompletionCategory::Other
        ) {
            continue;
        }
        let chiave = chiave_lsp(c);
        if lsp_visti.insert(chiave.clone()) {
            lsp_ordine.push((chiave, c));
        }
    }
    let lsp_per_chiave: HashMap<&str, &CompletionCandidate> =
        lsp_ordine.iter().map(|(k, c)| (k.as_str(), *c)).collect();

    let nascosta = |chiave: &str| input.scores.override_for(chiave) == Some(0);

    let mut voci: Vec<Voce> = Vec::new();
    // Chiavi note a dizionario o LSP, anche se poi filtrate dal contesto: un candidato LSP
    // omonimo di una voce filtrata non deve rientrare dalla finestra.
    let mut note: HashSet<String> = HashSet::new();

    for e in voci_uniche(input.entries) {
        note.insert(e.key.clone());
        if e.defines_env.is_some() || nascosta(&e.key) {
            continue;
        }
        if !voce_compatibile(e, ctx, opzioni.strict_context) {
            continue;
        }
        let base = input
            .scores
            .override_for(&e.key)
            .map_or(e.weight as f32, f32::from);
        let score = base
            + bonus_frecency(input.scores, &e.key, opzioni.now)
            + bonus_contesto(e, ctx);
        voci.push(Voce {
            key: e.key.clone(),
            nome: nome_comando(&e.key),
            candidate: candidato_locale(e, lsp_per_chiave.get(e.key.as_str()).copied()),
            cursor_back: e.cursor_back,
            score,
            solo_lsp: false,
        });
    }

    // Digitando `\begin` si propongono anche i blocchi completi (`\begin{cases}` + `\end{cases}`)
    // degli ambienti noti, filtrati per zona: in matematica `cases`, `Bmatrix`, `pmatrix`...
    if prefisso.starts_with("begin") {
        let mut visti_env: HashSet<String> = HashSet::new();
        for e in voci_uniche(input.entries) {
            let Some(env) = &e.defines_env else {
                continue;
            };
            if !e.key.starts_with("\\begin{") || nascosta(&e.key) {
                continue;
            }
            if !visti_env.insert(env.clone())
                || !env_ammesso(env_kind(env), ctx.zone, opzioni.strict_context)
            {
                continue;
            }
            let apertura = format!("\\begin{{{env}}}");
            let chiusura = format!("\n\\end{{{env}}}");
            let score = input
                .scores
                .override_for(&e.key)
                .map_or(e.weight as f32, f32::from)
                + bonus_frecency(input.scores, &e.key, opzioni.now)
                + bonus_env(env, ctx.zone, e.zones.single());
            voci.push(Voce {
                key: e.key.clone(),
                nome: nome_comando(&e.key),
                candidate: CompletionCandidate {
                    label: apertura.clone(),
                    insert_text: format!("{apertura}\n{chiusura}"),
                    detail: e.package.clone(),
                    category: CompletionCategory::Command,
                    replace_from: None,
                },
                cursor_back: chiusura.chars().count(),
                score,
                solo_lsp: false,
            });
        }
    }

    for (chiave, c) in &lsp_ordine {
        if note.contains(chiave) {
            continue;
        }
        note.insert(chiave.clone());
        if nascosta(chiave) {
            continue;
        }
        let score = input.scores.override_for(chiave).map_or(
            if chiave.contains('@') {
                SCORE_LSP_INTERNO
            } else {
                SCORE_LSP
            },
            f32::from,
        );
        voci.push(Voce {
            key: chiave.clone(),
            nome: nome_comando(chiave),
            candidate: (*c).clone(),
            cursor_back: 0,
            score,
            solo_lsp: true,
        });
    }

    // Fascia 1: supersede.tcwl, nell'ordine delle righe.
    let mut fascia1: Vec<RankedCandidate> = Vec::new();
    let mut gia: HashSet<&str> = HashSet::new();
    for chiave in input.supersede {
        if !gia.insert(chiave.as_str()) {
            continue;
        }
        if !prefisso.is_empty() && !nome_comando(chiave).starts_with(&prefisso) {
            continue;
        }
        if let Some(i) = voci.iter().position(|v| &v.key == chiave) {
            fascia1.push(voci.remove(i).in_fascia(RankTier::Supersede));
        } else if !note.contains(chiave) && !nascosta(chiave) {
            // Comando che esiste solo nella lista dell'utente: lo si propone cosi' com'e'.
            fascia1.push(RankedCandidate {
                candidate: CompletionCandidate {
                    label: chiave.clone(),
                    insert_text: chiave.clone(),
                    detail: None,
                    category: CompletionCategory::Command,
                    replace_from: None,
                },
                tier: RankTier::Supersede,
                score: f32::from(PESO_PREDEFINITO),
                key: chiave.clone(),
                cursor_back: 0,
            });
        }
    }

    fascia1.extend(ordina(voci, &prefisso));
    tronca(fascia1, opzioni.max_results)
}

// ------------------------------------------------------------------------------ argomenti

fn rank_argument(input: &RankInput<'_>, tipo: ArgKind, comando: &str) -> Vec<RankedCandidate> {
    let ctx = input.context;
    let opzioni = input.options;
    let prefisso = input.prefix.to_lowercase();

    // (nome, punteggio, chiave per la frecency)
    let mut locali: Vec<(String, f32, String)> = Vec::new();
    let base = f32::from(PESO_PREDEFINITO);
    let categoria = match tipo {
        ArgKind::Reference => {
            let preferito = prefisso_label_preferito(comando);
            for l in &input.sources.labels {
                let bonus = match preferito {
                    Some(p) if l.to_lowercase().starts_with(p) => BONUS_CONTESTO,
                    _ => 0.0,
                };
                locali.push((l.clone(), base + bonus, String::new()));
            }
            CompletionCategory::Label
        }
        ArgKind::Citation => {
            locali.extend(
                input
                    .sources
                    .citations
                    .iter()
                    .map(|c| (c.clone(), base, String::new())),
            );
            CompletionCategory::Citation
        }
        ArgKind::File => {
            locali.extend(
                input
                    .sources
                    .files
                    .iter()
                    .map(|f| (f.clone(), base, String::new())),
            );
            CompletionCategory::File
        }
        ArgKind::Environment => {
            // `\end{` propone sempre gli ambienti aperti: nessun filtro di zona.
            let filtra = comando != "end";
            for e in voci_uniche(input.entries) {
                if let Some(env) = &e.defines_env {
                    if filtra
                        && !env_ammesso(env_kind(env), ctx.zone, opzioni.strict_context)
                    {
                        continue;
                    }
                    let bonus = if filtra {
                        bonus_env(env, ctx.zone, e.zones.single())
                    } else {
                        0.0
                    };
                    locali.push((env.clone(), f32::from(e.weight) + bonus, e.key.clone()));
                }
            }
            // `\end{` propone prima di tutto l'ambiente aperto.
            if comando == "end" {
                if let Some(attivo) = &ctx.active_env {
                    match locali.iter_mut().find(|(n, _, _)| n == attivo) {
                        Some(voce) => voce.1 += 5.0 * BONUS_CONTESTO,
                        None => locali.push((attivo.clone(), 100.0, String::new())),
                    }
                }
            }
            CompletionCategory::Environment
        }
        ArgKind::Package => CompletionCategory::Package,
    };

    // Candidati LSP non-comando, per nome.
    let mut lsp_ordine: Vec<&CompletionCandidate> = Vec::new();
    let mut lsp_per_nome: HashMap<&str, &CompletionCandidate> = HashMap::new();
    for c in input.lsp {
        if c.category == CompletionCategory::Command || c.label.starts_with('\\') {
            continue;
        }
        let nome = c.label.trim();
        if tipo == ArgKind::Environment
            && comando != "end"
            && !env_ammesso(env_kind(nome), ctx.zone, opzioni.strict_context)
        {
            continue;
        }
        if !lsp_per_nome.contains_key(nome) {
            lsp_per_nome.insert(nome, c);
            lsp_ordine.push(c);
        }
    }

    let mut voci: Vec<Voce> = Vec::new();
    let mut visti: HashSet<String> = HashSet::new();
    for (nome, punteggio, chiave) in locali {
        if !visti.insert(nome.clone()) {
            continue;
        }
        let frecency = if chiave.is_empty() {
            0.0
        } else {
            bonus_frecency(input.scores, &chiave, opzioni.now)
        };
        let lsp = lsp_per_nome.get(nome.as_str()).copied();
        voci.push(Voce {
            key: nome.clone(),
            nome: nome.to_lowercase(),
            candidate: CompletionCandidate {
                label: nome.clone(),
                insert_text: nome,
                detail: lsp.and_then(|c| c.detail.clone()),
                category: categoria,
                replace_from: lsp.and_then(|c| c.replace_from),
            },
            cursor_back: 0,
            score: punteggio + frecency,
            solo_lsp: false,
        });
    }
    for c in lsp_ordine {
        let nome = c.label.trim().to_string();
        if !visti.insert(nome.clone()) {
            continue;
        }
        let score = if nome.contains('@') {
            SCORE_LSP_INTERNO
        } else {
            SCORE_LSP
        };
        voci.push(Voce {
            key: nome.clone(),
            nome: nome.to_lowercase(),
            candidate: c.clone(),
            cursor_back: 0,
            score,
            solo_lsp: true,
        });
    }

    tronca(ordina(voci, &prefisso), opzioni.max_results)
}

// ------------------------------------------------------------------------------ ingresso

/// Fonde dizionari locali, candidati LSP, `supersede.tcwl` e `scores.tcwl` in un elenco ordinato.
///
/// - In un commento il risultato e' vuoto, salvo richiesta esplicita (`options.explicit`).
/// - Dentro l'argomento di `\ref`, `\cite`, `\input`, `\begin`... si propongono gli elementi
///   pertinenti (label, chiavi, file, ambienti, pacchetti) e non i comandi.
/// - Altrimenti si propongono comandi: dizionari e LSP con la stessa chiave si fondono
///   (firma, punteggio e inserimento del dizionario; dettaglio e intervallo di sostituzione
///   dell'LSP); le voci `#env:` e `#p`/`#m`/`#n` incompatibili col contesto sono filtrate.
pub fn merge_and_rank(input: &RankInput<'_>) -> Vec<RankedCandidate> {
    if input.context.zone == DocumentZone::Comment && !input.options.explicit {
        return Vec::new();
    }
    match input.context.inside_arg.as_ref() {
        Some(arg) => match arg_kind(arg) {
            Some(tipo) => {
                let comando = arg.command.trim_start_matches('\\').to_string();
                rank_argument(input, tipo, &comando)
            }
            None => rank_commands(input),
        },
        None => rank_commands(input),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cwl::parser::parse_cwl;

    const CWL: &str = "\
\\usepackage{package}#p@95
\\section{title}#n@95
\\subsection{title}#n@90
\\sectionmark{code}#n@30
\\frac{num}{den}#m@90
\\alpha#m
\\hline#env:tabular@90
\\textbf{text}
\\internalmacro#*
\\begin{env}
\\begin{tabular}{cols}
\\begin{itemize}
\\begin{equation}#n
\\begin{cases}#m
\\begin{Bmatrix}#m
\\begin{pmatrix}#m
\\begin{figure}#n
";

    fn dizionario() -> Vec<DictEntry> {
        parse_cwl(CWL, Some("latex-core")).entries
    }

    fn lsp(label: &str, category: CompletionCategory) -> CompletionCandidate {
        CompletionCandidate {
            label: label.to_string(),
            insert_text: label.to_string(),
            detail: None,
            category,
            replace_from: None,
        }
    }

    fn calcola(
        prefisso: &str,
        ctx: &SyntaxContext,
        lsp_candidati: &[CompletionCandidate],
        supersede: &[String],
        scores: &ScoresConfig,
        opzioni: &RankOptions,
    ) -> Vec<RankedCandidate> {
        let voci = dizionario();
        let sorgenti = LocalSources::default();
        merge_and_rank(&RankInput {
            prefix: prefisso,
            context: ctx,
            entries: &voci,
            lsp: lsp_candidati,
            supersede,
            scores,
            sources: &sorgenti,
            options: opzioni,
        })
    }

    fn semplice(prefisso: &str, ctx: &SyntaxContext) -> Vec<RankedCandidate> {
        calcola(
            prefisso,
            ctx,
            &[],
            &[],
            &ScoresConfig::default(),
            &RankOptions::default(),
        )
    }

    fn chiavi(r: &[RankedCandidate]) -> Vec<&str> {
        r.iter().map(|c| c.key.as_str()).collect()
    }

    fn corpo() -> SyntaxContext {
        SyntaxContext::in_zone(DocumentZone::BodyText)
    }

    #[test]
    fn pesi_di_decadimento_della_frecency() {
        assert_eq!(frecency_weight(0), 1.0);
        assert_eq!(frecency_weight(3_600), 1.0);
        assert_eq!(frecency_weight(3_601), 0.6);
        assert_eq!(frecency_weight(86_400), 0.6);
        assert_eq!(frecency_weight(86_401), 0.3);
        assert_eq!(frecency_weight(7 * 86_400), 0.3);
        assert_eq!(frecency_weight(7 * 86_400 + 1), 0.2);
        assert_eq!(frecency_weight(30 * 86_400), 0.2);
        assert_eq!(frecency_weight(30 * 86_400 + 1), 0.1);
    }

    #[test]
    fn bonus_frecency_con_tetto_e_orologio_indietro() {
        let uso = |count, last_used| FrequentEntry { count, last_used };
        assert_eq!(frecency_bonus(&uso(5, Some(1_000)), 1_100), 5.0);
        assert_eq!(frecency_bonus(&uso(1_000, Some(1_000)), 1_100), FRECENCY_MAX);
        // ultimo uso nel futuro: tempo trascorso zero
        assert_eq!(frecency_bonus(&uso(4, Some(5_000)), 1_000), 4.0);
        // solo contatore: peso neutro
        assert!((frecency_bonus(&uso(10, None), 9_999_999) - 3.0).abs() < 1e-5);
        assert!((frecency_bonus(&uso(10, Some(0)), 100 * 86_400) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn prefisso_prima_di_sottostringa_e_punteggio_poi_lunghezza() {
        let r = semplice("\\sec", &corpo());
        // \section (95) prima di \sectionmark (30): stesso prefisso, punteggio diverso.
        // \subsection contiene "sec" ma non inizia con "sec": fascia 3.
        assert_eq!(chiavi(&r), vec!["\\section", "\\sectionmark", "\\subsection"]);
        assert_eq!(r[0].tier, RankTier::PrefixMatch);
        assert_eq!(r[2].tier, RankTier::SubstringMatch);
    }

    #[test]
    fn parita_di_punteggio_lunghezza_e_poi_alfabetico() {
        let voci = parse_cwl("\\bb#n@50\n\\a#n@50\n\\ab#n@50\n\\ac#n@50\n", None).entries;
        let r = merge_and_rank(&RankInput {
            prefix: "",
            context: &corpo(),
            entries: &voci,
            lsp: &[],
            supersede: &[],
            scores: &ScoresConfig::default(),
            sources: &LocalSources::default(),
            options: &RankOptions::default(),
        });
        assert_eq!(chiavi(&r), vec!["\\a", "\\ab", "\\ac", "\\bb"]);
    }

    #[test]
    fn supersede_scavalca_il_ranking_e_rispetta_l_ordine_delle_righe() {
        let supersede = vec!["\\sectionmark".to_string(), "\\section".to_string()];
        let r = calcola(
            "\\sec",
            &corpo(),
            &[],
            &supersede,
            &ScoresConfig::default(),
            &RankOptions::default(),
        );
        assert_eq!(chiavi(&r), vec!["\\sectionmark", "\\section", "\\subsection"]);
        assert_eq!(r[0].tier, RankTier::Supersede);
        assert_eq!(r[1].tier, RankTier::Supersede);
        assert_eq!(r[2].tier, RankTier::SubstringMatch);
    }

    #[test]
    fn supersede_rispetta_prefisso_e_contesto() {
        let supersede = vec!["\\frac".to_string(), "\\section".to_string()];
        // `\frac` e' `#m`: in corpo del testo (strict) e' filtrato anche dalla fascia 1.
        let r = calcola(
            "",
            &corpo(),
            &[],
            &supersede,
            &ScoresConfig::default(),
            &RankOptions::default(),
        );
        assert_eq!(r[0].key, "\\section");
        assert!(!chiavi(&r).contains(&"\\frac"));
        // Il prefisso esclude le voci che non iniziano con esso.
        let r = calcola(
            "\\sub",
            &corpo(),
            &[],
            &supersede,
            &ScoresConfig::default(),
            &RankOptions::default(),
        );
        assert_eq!(chiavi(&r), vec!["\\subsection"]);
        assert_eq!(r[0].tier, RankTier::PrefixMatch);
    }

    #[test]
    fn supersede_di_un_comando_sconosciuto_lo_propone_cosi_com_e() {
        let supersede = vec!["\\miomacro".to_string()];
        let r = calcola(
            "\\mio",
            &corpo(),
            &[],
            &supersede,
            &ScoresConfig::default(),
            &RankOptions::default(),
        );
        assert_eq!(chiavi(&r), vec!["\\miomacro"]);
        assert_eq!(r[0].candidate.insert_text, "\\miomacro");
        assert_eq!(r[0].tier, RankTier::Supersede);
    }

    #[test]
    fn filtro_per_zona_in_modo_stretto() {
        let preambolo = SyntaxContext::in_zone(DocumentZone::Preamble);
        let matematica = SyntaxContext::in_zone(DocumentZone::Math);

        assert!(chiavi(&semplice("\\usep", &preambolo)).contains(&"\\usepackage"));
        assert!(!chiavi(&semplice("\\usep", &corpo())).contains(&"\\usepackage"));
        assert!(!chiavi(&semplice("\\usep", &matematica)).contains(&"\\usepackage"));

        assert!(chiavi(&semplice("\\fr", &matematica)).contains(&"\\frac"));
        assert!(!chiavi(&semplice("\\fr", &corpo())).contains(&"\\frac"));
        // `\section` e' `#n`: non ha senso dentro la matematica.
        assert!(!chiavi(&semplice("\\sec", &matematica)).contains(&"\\section"));
        // Senza restrizione: sempre.
        assert!(chiavi(&semplice("\\textb", &matematica)).contains(&"\\textbf"));
    }

    #[test]
    fn filtro_non_stretto_mostra_tutto_tranne_il_preambolo() {
        let opzioni = RankOptions {
            strict_context: false,
            ..RankOptions::default()
        };
        let r = calcola("\\fr", &corpo(), &[], &[], &ScoresConfig::default(), &opzioni);
        assert!(chiavi(&r).contains(&"\\frac"));
        let r = calcola("\\usep", &corpo(), &[], &[], &ScoresConfig::default(), &opzioni);
        assert!(!chiavi(&r).contains(&"\\usepackage"));
    }

    #[test]
    fn ambiente_valido_e_promosso_solo_dentro() {
        let tabella = corpo().with_env("tabular");
        let r = semplice("\\hl", &tabella);
        assert_eq!(chiavi(&r), vec!["\\hline"]);
        assert_eq!(r[0].score, 90.0 + BONUS_CONTESTO);
        assert!(semplice("\\hl", &corpo()).is_empty());
        assert!(semplice("\\hl", &corpo().with_env("itemize")).is_empty());
        // maiuscole nell'ambiente
        assert_eq!(semplice("\\hl", &corpo().with_env("Tabular")).len(), 1);
    }

    #[test]
    fn bonus_di_zona_solo_se_la_restrizione_coincide() {
        let matematica = SyntaxContext::in_zone(DocumentZone::Math);
        let r = semplice("\\fr", &matematica);
        assert_eq!(r[0].score, 90.0 + BONUS_CONTESTO);
        let r = semplice("\\textb", &matematica);
        assert_eq!(r[0].score, 50.0); // `\textbf{text}` non ha flag: peso predefinito
    }

    #[test]
    fn commenti_chiusi_salvo_richiesta_esplicita() {
        let commento = SyntaxContext::in_zone(DocumentZone::Comment);
        assert!(semplice("\\sec", &commento).is_empty());
        let esplicito = RankOptions {
            explicit: true,
            ..RankOptions::default()
        };
        let r = calcola("\\fr", &commento, &[], &[], &ScoresConfig::default(), &esplicito);
        assert_eq!(chiavi(&r), vec!["\\frac"]);
        assert_eq!(r[0].score, 90.0); // nessun filtro e nessun bonus nei commenti
    }

    #[test]
    fn override_forza_il_punteggio_e_zero_nasconde() {
        let scores = ScoresConfig::parse("[override]\n\\sectionmark = 100\n\\subsection = 0\n");
        let r = calcola(
            "\\sec",
            &corpo(),
            &[],
            &[],
            &scores,
            &RankOptions::default(),
        );
        assert_eq!(chiavi(&r), vec!["\\sectionmark", "\\section"]);
        assert_eq!(r[0].score, 100.0 + BONUS_CONTESTO);
    }

    #[test]
    fn la_frecency_alza_il_punteggio_senza_superare_il_tetto() {
        let mut scores = ScoresConfig::parse("[frequent]\n");
        for _ in 0..50 {
            scores.record_use("\\sectionmark", 1_000_000);
        }
        let opzioni = RankOptions {
            now: 1_000_100,
            ..RankOptions::default()
        };
        let r = calcola("\\sec", &corpo(), &[], &[], &scores, &opzioni);
        // 30 (peso) + 30 (tetto frecency) + 20 (contesto) = 80: resta sotto \section (115).
        assert_eq!(chiavi(&r), vec!["\\section", "\\sectionmark", "\\subsection"]);
        assert_eq!(r[1].score, 30.0 + FRECENCY_MAX + BONUS_CONTESTO);
    }

    #[test]
    fn la_frecency_ribalta_due_voci_vicine() {
        let voci = parse_cwl("\\aa#n@60\n\\ab#n@70\n", None).entries;
        let mut scores = ScoresConfig::default();
        for _ in 0..20 {
            scores.record_use("\\aa", 500);
        }
        let opzioni = RankOptions {
            now: 600,
            ..RankOptions::default()
        };
        let r = merge_and_rank(&RankInput {
            prefix: "\\a",
            context: &corpo(),
            entries: &voci,
            lsp: &[],
            supersede: &[],
            scores: &scores,
            sources: &LocalSources::default(),
            options: &opzioni,
        });
        assert_eq!(chiavi(&r), vec!["\\aa", "\\ab"]);
        assert_eq!(r[0].score, 60.0 + 20.0 + BONUS_CONTESTO);
    }

    #[test]
    fn fusione_con_l_lsp_il_dizionario_prevale_e_l_lsp_aggiunge_i_dettagli() {
        let mut dal_server = lsp("section", CompletionCategory::Command);
        dal_server.detail = Some("Sezione".into());
        dal_server.replace_from = Some(3);
        let solo_lsp = lsp("\\sectionfoo", CompletionCategory::Command);
        let interna = lsp("\\sec@internal", CompletionCategory::Command);
        let r = calcola(
            "\\sec",
            &corpo(),
            &[dal_server, solo_lsp, interna],
            &[],
            &ScoresConfig::default(),
            &RankOptions::default(),
        );
        assert_eq!(r[0].key, "\\section");
        assert_eq!(r[0].candidate.label, "\\section{title}");
        assert_eq!(r[0].candidate.insert_text, "\\section{}");
        assert_eq!(r[0].candidate.detail.as_deref(), Some("Sezione"));
        assert_eq!(r[0].candidate.replace_from, Some(3));
        assert_eq!(r[0].cursor_back, 1);
        assert_eq!(r[0].score, 95.0 + BONUS_CONTESTO);

        let fascia4: Vec<(&str, f32)> = r
            .iter()
            .filter(|c| c.tier == RankTier::LspFallback)
            .map(|c| (c.key.as_str(), c.score))
            .collect();
        assert_eq!(fascia4, vec![("\\sectionfoo", 5.0), ("\\sec@internal", 1.0)]);
        // Le voci LSP vengono dopo tutte le altre fasce.
        assert_eq!(r.last().map(|c| c.tier), Some(RankTier::LspFallback));
    }

    #[test]
    fn il_dizionario_funziona_senza_lsp() {
        let r = semplice("\\fr", &SyntaxContext::in_zone(DocumentZone::Math));
        assert_eq!(chiavi(&r), vec!["\\frac"]);
        assert_eq!(r[0].candidate.detail.as_deref(), Some("latex-core"));
    }

    #[test]
    fn candidato_lsp_omonimo_di_una_voce_filtrata_non_rientra() {
        let r = calcola(
            "\\usep",
            &corpo(),
            &[lsp("\\usepackage", CompletionCategory::Command)],
            &[],
            &ScoresConfig::default(),
            &RankOptions::default(),
        );
        assert!(r.is_empty());
    }

    #[test]
    fn override_zero_nasconde_anche_i_candidati_lsp() {
        let scores = ScoresConfig::parse("[override]\n\\brutto = 0\n");
        let r = calcola(
            "\\br",
            &corpo(),
            &[
                lsp("\\brutto", CompletionCategory::Command),
                lsp("\\bello", CompletionCategory::Command),
            ],
            &[],
            &scores,
            &RankOptions::default(),
        );
        assert!(r.is_empty());
        let r = calcola(
            "\\b",
            &corpo(),
            &[
                lsp("\\brutto", CompletionCategory::Command),
                lsp("\\bello", CompletionCategory::Command),
            ],
            &[],
            &scores,
            &RankOptions::default(),
        );
        assert!(chiavi(&r).contains(&"\\bello"));
        assert!(!chiavi(&r).contains(&"\\brutto"));
    }

    #[test]
    fn le_dichiarazioni_di_ambiente_non_sono_comandi() {
        let r = semplice("\\beg", &corpo());
        assert_eq!(chiavi(&r), vec!["\\begin"]);
        assert_eq!(r[0].candidate.insert_text, "\\begin{}");
    }

    #[test]
    fn limite_ai_risultati() {
        let opzioni = RankOptions {
            max_results: Some(1),
            ..RankOptions::default()
        };
        let r = calcola("\\sec", &corpo(), &[], &[], &ScoresConfig::default(), &opzioni);
        assert_eq!(r.len(), 1);
    }

    // -------------------------------------------------------------- argomenti

    fn argomento(
        comando: &str,
        prefisso: &str,
        ctx: SyntaxContext,
        sorgenti: &LocalSources,
        lsp_candidati: &[CompletionCandidate],
    ) -> Vec<RankedCandidate> {
        let voci = dizionario();
        let ctx = SyntaxContext {
            inside_arg: Some(CommandArgContext {
                command: comando.to_string(),
                arg_index: 0,
            }),
            ..ctx
        };
        merge_and_rank(&RankInput {
            prefix: prefisso,
            context: &ctx,
            entries: &voci,
            lsp: lsp_candidati,
            supersede: &["\\section".to_string()],
            scores: &ScoresConfig::default(),
            sources: sorgenti,
            options: &RankOptions::default(),
        })
    }

    #[test]
    fn tipo_di_argomento() {
        let arg = |c: &str, i| CommandArgContext {
            command: c.to_string(),
            arg_index: i,
        };
        assert_eq!(arg_kind(&arg("ref", 0)), Some(ArgKind::Reference));
        assert_eq!(arg_kind(&arg("\\eqref", 0)), Some(ArgKind::Reference));
        assert_eq!(arg_kind(&arg("cite", 0)), Some(ArgKind::Citation));
        assert_eq!(arg_kind(&arg("input", 0)), Some(ArgKind::File));
        assert_eq!(arg_kind(&arg("usepackage", 0)), Some(ArgKind::Package));
        assert_eq!(arg_kind(&arg("begin", 0)), Some(ArgKind::Environment));
        assert_eq!(arg_kind(&arg("end", 0)), Some(ArgKind::Environment));
        // `\begin{tabular}{cols}`: il secondo argomento non e' un ambiente.
        assert_eq!(arg_kind(&arg("begin", 1)), None);
        assert_eq!(arg_kind(&arg("textbf", 0)), None);
    }

    #[test]
    fn eqref_preferisce_le_label_eq() {
        let sorgenti = LocalSources {
            labels: vec!["fig:uno".into(), "eq:pitagora".into(), "sec:intro".into()],
            ..LocalSources::default()
        };
        let r = argomento("eqref", "", corpo(), &sorgenti, &[]);
        assert_eq!(chiavi(&r)[0], "eq:pitagora");
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].candidate.category, CompletionCategory::Label);
        // `\ref` le propone tutte senza preferenza: a parita' di punteggio, nome piu' corto prima.
        let r = argomento("ref", "", corpo(), &sorgenti, &[]);
        assert_eq!(chiavi(&r), vec!["fig:uno", "sec:intro", "eq:pitagora"]);
    }

    #[test]
    fn dentro_un_riferimento_non_si_propongono_comandi() {
        let r = argomento("ref", "sec", corpo(), &LocalSources::default(), &[
            lsp("\\section", CompletionCategory::Command),
        ]);
        assert!(r.is_empty());
    }

    #[test]
    fn citazioni_e_file_dalle_sorgenti_locali() {
        let sorgenti = LocalSources {
            citations: vec!["rossi2020".into(), "bianchi21".into()],
            files: vec!["capitoli/intro.tex".into()],
            ..LocalSources::default()
        };
        let r = argomento("cite", "ro", corpo(), &sorgenti, &[]);
        assert_eq!(chiavi(&r), vec!["rossi2020"]);
        assert_eq!(r[0].candidate.category, CompletionCategory::Citation);
        let r = argomento("input", "cap", corpo(), &sorgenti, &[]);
        assert_eq!(chiavi(&r), vec!["capitoli/intro.tex"]);
    }

    #[test]
    fn lsp_negli_argomenti_si_fonde_e_ricade_in_fascia_4() {
        let sorgenti = LocalSources {
            citations: vec!["rossi2020".into()],
            ..LocalSources::default()
        };
        let mut dal_server = lsp("rossi2020", CompletionCategory::Citation);
        dal_server.detail = Some("Rossi 2020".into());
        dal_server.replace_from = Some(6);
        let solo_lsp = lsp("rosa1999", CompletionCategory::Citation);
        let r = argomento("cite", "ro", corpo(), &sorgenti, &[dal_server, solo_lsp]);
        assert_eq!(chiavi(&r), vec!["rossi2020", "rosa1999"]);
        assert_eq!(r[0].tier, RankTier::PrefixMatch);
        assert_eq!(r[0].candidate.detail.as_deref(), Some("Rossi 2020"));
        assert_eq!(r[0].candidate.replace_from, Some(6));
        assert_eq!(r[1].tier, RankTier::LspFallback);
        assert_eq!(r[1].score, 5.0);
    }

    #[test]
    fn nomi_di_ambiente_dai_dizionari() {
        let r = argomento("begin", "", corpo(), &LocalSources::default(), &[]);
        let nomi = chiavi(&r);
        assert!(nomi.contains(&"tabular"));
        assert!(nomi.contains(&"itemize"));
        assert!(nomi.contains(&"equation"));
        assert!(!nomi.contains(&"\\begin"));
        let r = argomento("begin", "tab", corpo(), &LocalSources::default(), &[]);
        assert_eq!(chiavi(&r), vec!["tabular"]);
        assert_eq!(r[0].candidate.category, CompletionCategory::Environment);
        assert_eq!(r[0].candidate.insert_text, "tabular");
    }

    #[test]
    fn end_propone_per_primo_l_ambiente_aperto() {
        let r = argomento(
            "end",
            "",
            corpo().with_env("itemize"),
            &LocalSources::default(),
            &[],
        );
        assert_eq!(chiavi(&r)[0], "itemize");
        // Anche se nessun dizionario lo conosce.
        let r = argomento(
            "end",
            "",
            corpo().with_env("miotheorem"),
            &LocalSources::default(),
            &[],
        );
        assert_eq!(chiavi(&r)[0], "miotheorem");
    }

    #[test]
    fn pacchetti_solo_dall_lsp() {
        let r = argomento(
            "usepackage",
            "am",
            SyntaxContext::in_zone(DocumentZone::Preamble),
            &LocalSources::default(),
            &[
                lsp("amsmath", CompletionCategory::Package),
                lsp("\\amsfoo", CompletionCategory::Command),
            ],
        );
        assert_eq!(chiavi(&r), vec!["amsmath"]);
        assert_eq!(r[0].tier, RankTier::LspFallback);
    }

    #[test]
    fn argomento_generico_completa_comandi() {
        let ctx = corpo().with_arg("textbf", 0);
        let r = merge_and_rank(&RankInput {
            prefix: "\\fr",
            context: &SyntaxContext {
                zone: DocumentZone::Math,
                ..ctx
            },
            entries: &dizionario(),
            lsp: &[],
            supersede: &[],
            scores: &ScoresConfig::default(),
            sources: &LocalSources::default(),
            options: &RankOptions::default(),
        });
        assert_eq!(chiavi(&r), vec!["\\frac"]);
    }

    #[test]
    fn commento_chiude_anche_gli_argomenti() {
        let ctx = SyntaxContext::in_zone(DocumentZone::Comment).with_arg("ref", 0);
        let r = merge_and_rank(&RankInput {
            prefix: "",
            context: &ctx,
            entries: &[],
            lsp: &[],
            supersede: &[],
            scores: &ScoresConfig::default(),
            sources: &LocalSources {
                labels: vec!["a".into()],
                ..LocalSources::default()
            },
            options: &RankOptions::default(),
        });
        assert!(r.is_empty());
    }

    // -------------------------------------------------------------- ambienti e zona

    fn matematica() -> SyntaxContext {
        SyntaxContext::in_zone(DocumentZone::Math).with_env("equation")
    }

    #[test]
    fn classi_di_ambiente() {
        assert_eq!(env_kind("cases"), EnvKind::MathOnly);
        assert_eq!(env_kind("Bmatrix"), EnvKind::MathOnly);
        assert_eq!(env_kind("align*"), EnvKind::DisplayMath);
        assert_eq!(env_kind("itemize"), EnvKind::TextOnly);
        assert_eq!(env_kind("miotheorem"), EnvKind::Any);
    }

    #[test]
    fn in_matematica_si_propongono_cases_e_matrici() {
        let r = argomento("begin", "", matematica(), &LocalSources::default(), &[]);
        let nomi = chiavi(&r);
        for atteso in ["cases", "Bmatrix", "pmatrix"] {
            assert!(nomi.contains(&atteso), "manca {atteso}: {nomi:?}");
        }
        // Ambienti testuali e display non si annidano nella matematica.
        for escluso in ["itemize", "figure", "tabular", "equation"] {
            assert!(!nomi.contains(&escluso), "{escluso} non va proposto: {nomi:?}");
        }
        let r = argomento("begin", "ca", matematica(), &LocalSources::default(), &[]);
        assert_eq!(chiavi(&r), vec!["cases"]);
        assert_eq!(r[0].score, 50.0 + BONUS_CONTESTO);
    }

    #[test]
    fn in_matematica_il_prefisso_b_trova_bmatrix_e_bmatrix_maiuscola() {
        let r = argomento("begin", "bm", matematica(), &LocalSources::default(), &[]);
        assert_eq!(chiavi(&r), vec!["Bmatrix"]);
    }

    #[test]
    fn fuori_dalla_matematica_gli_ambienti_matematici_non_si_propongono() {
        let r = argomento("begin", "", corpo(), &LocalSources::default(), &[]);
        let nomi = chiavi(&r);
        assert!(!nomi.contains(&"cases"));
        assert!(!nomi.contains(&"pmatrix"));
        assert!(nomi.contains(&"equation"));
        assert!(nomi.contains(&"itemize"));
    }

    #[test]
    fn candidati_lsp_di_ambiente_filtrati_per_zona() {
        let lsp_amb = [
            lsp("cases", CompletionCategory::Environment),
            lsp("itemize", CompletionCategory::Environment),
        ];
        let r = argomento("begin", "", matematica(), &LocalSources::default(), &lsp_amb);
        let nomi = chiavi(&r);
        assert!(nomi.contains(&"cases"));
        assert!(!nomi.contains(&"itemize"));
    }

    #[test]
    fn end_non_filtra_per_zona() {
        // Dentro `equation` (zona matematica) `\end{` deve poter chiudere `equation`.
        let r = argomento("end", "", matematica(), &LocalSources::default(), &[]);
        assert_eq!(chiavi(&r)[0], "equation");
    }

    #[test]
    fn modalita_non_stretta_non_filtra_gli_ambienti() {
        let ctx = SyntaxContext {
            inside_arg: Some(CommandArgContext {
                command: "begin".into(),
                arg_index: 0,
            }),
            ..matematica()
        };
        let opzioni = RankOptions {
            strict_context: false,
            ..RankOptions::default()
        };
        let voci = dizionario();
        let r = merge_and_rank(&RankInput {
            prefix: "",
            context: &ctx,
            entries: &voci,
            lsp: &[],
            supersede: &[],
            scores: &ScoresConfig::default(),
            sources: &LocalSources::default(),
            options: &opzioni,
        });
        assert!(chiavi(&r).contains(&"itemize"));
    }

    #[test]
    fn digitando_begin_si_propongono_i_blocchi_degli_ambienti_matematici() {
        let r = calcola(
            "\\begin",
            &matematica(),
            &[],
            &["\\begin".to_string()],
            &ScoresConfig::default(),
            &RankOptions::default(),
        );
        let k = chiavi(&r);
        assert_eq!(k[0], "\\begin");
        assert!(k.contains(&"\\begin{cases}"));
        assert!(k.contains(&"\\begin{Bmatrix}"));
        assert!(!k.contains(&"\\begin{itemize}"));
        let cases = r.iter().find(|c| c.key == "\\begin{cases}").unwrap();
        assert_eq!(cases.candidate.label, "\\begin{cases}");
        assert_eq!(cases.candidate.insert_text, "\\begin{cases}\n\n\\end{cases}");
        // Cursore sulla riga vuota in mezzo: si torna indietro di `\n\end{cases}`.
        assert_eq!(cases.cursor_back, "\n\\end{cases}".chars().count());
    }

    #[test]
    fn con_un_prefisso_corto_i_blocchi_non_inondano_l_elenco() {
        let r = calcola(
            "\\beg",
            &matematica(),
            &[],
            &[],
            &ScoresConfig::default(),
            &RankOptions::default(),
        );
        assert_eq!(chiavi(&r), vec!["\\begin"]);
    }

    #[test]
    fn nel_corpo_i_blocchi_matematici_non_compaiono() {
        let r = calcola(
            "\\begin",
            &corpo(),
            &[],
            &[],
            &ScoresConfig::default(),
            &RankOptions::default(),
        );
        let k = chiavi(&r);
        assert!(k.contains(&"\\begin{equation}"));
        assert!(!k.contains(&"\\begin{cases}"));
    }
}

//! Integrazione LSP e completamento contestuale: sincronizzazione dei documenti con debounce,
//! Outline, fusione delle diagnostiche, ranking a 4 fasce (dizionari `.tcwl` + CST + `texlab`
//! + `supersede.tcwl` + `scores.tcwl`) e Go to Definition.

use crate::app::{CompletionState, LspEventMsg, LspSlot, Message, ServerId, Telchar};
use crate::editor::metriche;
use crate::editor::sintassi::offset_cursore_byte;
use iced::futures::stream::{self, Stream};
use iced::widget::text_editor::{Action, Edit, Motion};
use iced::{Point, Task};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use telchar_core::cwl::{
    arg_kind, merge_and_rank, now_unix_secs, LocalSources, RankInput, RankOptions, RankedCandidate,
};
use telchar_core::{
    merge_diagnostics, normalize_path, CompletionCandidate, CompletionCategory, Diagnostic,
    DiagnosticSource, DocumentZone, SyntaxContext, ToolPaths,
};
use telchar_lsp::{
    ltex_spec, texlab_spec, EventReceiver, LspClient, LspEvent, LspRequest, Position, TextChange,
    LTEX_LINGUA_PREDEFINITA,
};

/// Attesa dopo l'ultima modifica prima di inviare `didChange`.
const DEBOUNCE_MS: u64 = 280;
/// Attesa prima di scrivere `scores.tcwl` su disco dopo l'accettazione di un candidato.
const DEBOUNCE_SCORES_MS: u64 = 500;
/// Riavvii automatici consentiti dopo la caduta del server.
const MAX_RIAVVII: u8 = 3;
/// Larghezza assunta per l'editor finche' lo `scrollable` non ha notificato la sua area.
const LARGHEZZA_PREDEFINITA: f32 = 800.0;

/// Comandi dopo i quali `{` apre il completamento (ambienti, chiavi, label, file, pacchetti).
/// `\label` non c'e' di proposito: si scrive un nome nuovo, non se ne sceglie uno esistente.
const COMANDI_CON_ARGOMENTO: &[&str] = &[
    "begin",
    "end",
    "cite",
    "citep",
    "citet",
    "citeauthor",
    "citeyear",
    "parencite",
    "textcite",
    "autocite",
    "footcite",
    "nocite",
    "ref",
    "eqref",
    "pageref",
    "autoref",
    "cref",
    "Cref",
    "vref",
    "input",
    "include",
    "includegraphics",
    "usepackage",
    "documentclass",
    "bibliography",
    "bibliographystyle",
    "pagestyle",
    "thispagestyle",
];

/// Comandi di ripiego (quando il candidato arriva solo dall'LSP senza segnaposto `.tcwl`)
/// che richiedono un argomento `{}` inserito automaticamente all'accettazione.
const COMANDI_UN_ARGOMENTO: &[&str] = &[
    "section",
    "subsection",
    "subsubsection",
    "chapter",
    "part",
    "paragraph",
    "subparagraph",
    "begin",
    "end",
    "textbf",
    "textit",
    "emph",
    "underline",
    "texttt",
    "textsc",
    "textrm",
    "textsf",
    "text",
    "mathrm",
    "mathbf",
    "mathit",
    "mathcal",
    "mathbb",
    "mathfrak",
    "sqrt",
    "cite",
    "citep",
    "citet",
    "parencite",
    "textcite",
    "autocite",
    "ref",
    "eqref",
    "pageref",
    "autoref",
    "cref",
    "Cref",
    "label",
    "caption",
    "footnote",
    "usepackage",
    "documentclass",
];

/// Comandi di ripiego che richiedono due argomenti `{}{}` inseriti automaticamente.
const COMANDI_DUE_ARGOMENTI: &[&str] = &[
    "frac",
    "dfrac",
    "tfrac",
    "binom",
    "href",
    "newcommand",
    "renewcommand",
];

/// Percorso usato presso texlab per un buffer nuovo non ancora salvato, cosi' il completamento
/// funziona dal primo istante. Sta in una cartella dedicata (non direttamente in `temp`) perche'
/// la sua cartella diventa il `rootUri` e texlab la scansiona.
pub(crate) fn percorso_senza_titolo() -> PathBuf {
    let cartella = std::env::temp_dir().join("telchar_senza_titolo");
    let _ = std::fs::create_dir_all(&cartella);
    cartella.join("senza_titolo.tex")
}

fn flusso_eventi(id: ServerId, rx: EventReceiver) -> impl Stream<Item = (ServerId, LspEvent)> {
    stream::unfold(rx, move |mut rx| async move { rx.recv().await.map(|e| ((id, e), rx)) })
}

/// Server da avviare: texlab sempre; ltex-ls solo se `Settings.paths.ltex` e' configurato.
fn server_configurati(paths: &ToolPaths) -> Vec<ServerId> {
    let mut v = vec![ServerId::Texlab];
    if paths.ltex.is_some() {
        v.push(ServerId::Ltex);
    }
    v
}

// ------------------------------------------------------------------ funzioni pure

/// Percorso relativo a `base` (separatori `/`); se non e' sotto `base` resta com'e'.
#[allow(dead_code)]
fn relativo_a(base: Option<&Path>, path: &Path) -> String {
    let relativo = match base {
        Some(b) => path.strip_prefix(b).unwrap_or(path),
        None => path,
    };
    relativo.to_string_lossy().replace('\\', "/")
}

/// Caratteri che possono comparire nel testo gia' digitato di un comando, una chiave o un percorso.
fn e_carattere_token(c: char) -> bool {
    c.is_alphanumeric() || "_-:.@*/+".contains(c)
}

/// `linea[..col]` con `col` riportata a un confine di carattere.
fn prima_del_cursore(linea: &str, col: usize) -> &str {
    let mut c = col.min(linea.len());
    while !linea.is_char_boundary(c) {
        c -= 1;
    }
    &linea[..c]
}

/// Dove inizia il token che precede il cursore (incluso l'eventuale `\`). Ripiego quando il
/// server non indica l'intervallo da sostituire.
fn inizio_token(linea: &str, col: usize) -> usize {
    let prima = prima_del_cursore(linea, col);
    let mut inizio = prima.len();
    for (i, c) in prima.char_indices().rev() {
        if e_carattere_token(c) {
            inizio = i;
        } else {
            if c == '\\' {
                inizio = i;
            }
            break;
        }
    }
    inizio
}

/// Il testo digitato dall'inizio del token e' ancora un prefisso plausibile?
fn prefisso_valido(prefisso: &str) -> bool {
    let senza = prefisso.strip_prefix('\\').unwrap_or(prefisso);
    senza.chars().all(e_carattere_token)
}

/// `prima` e' la riga fino al `{` escluso: apre il completamento se termina con `\cite`, `\ref`,
/// `\begin`, `\input`... (anche con argomenti opzionali `[...]` o asterisco).
fn trigger_dopo_graffa(prima: &str) -> bool {
    let mut p = prima;
    while p.ends_with(']') {
        match p.rfind('[') {
            Some(i) => p = &p[..i],
            None => return false,
        }
    }
    let p = p.strip_suffix('*').unwrap_or(p);
    COMANDI_CON_ARGOMENTO
        .iter()
        .any(|c| p.ends_with(&format!("\\{c}")))
}

/// `true` se il cursore si trova dentro un comando (`\sec...`) oppure dentro l'argomento `{...}`
/// di un comando riconosciuto (`\cite{ros...`, `\begin{fig...`, `\ref{eq...`), utile per
/// riattivare il completamento quando si torna indietro su un comando gia' scritto.
fn contesto_completamento_attivo(linea: &str, col: usize) -> bool {
    let prima = prima_del_cursore(linea, col);
    let inizio = inizio_token(linea, col);
    let token = &prima[inizio..];
    if token.starts_with('\\') && token.len() > 1 {
        return true;
    }
    match prima[..inizio].strip_suffix('{') {
        Some(senza_graffa) => trigger_dopo_graffa(senza_graffa),
        None => false,
    }
}

/// `true` se subito prima di `da_col` c'e' `\cmd{` con `cmd` tra i comandi con argomento
/// completabile (es. `\begin{`, `\cite{`).
fn dentro_argomento_graffa(linea: &str, da_col: usize) -> bool {
    match prima_del_cursore(linea, da_col).strip_suffix('{') {
        Some(senza_graffa) => trigger_dopo_graffa(senza_graffa),
        None => false,
    }
}

/// `true` se subito prima di `da_col` c'e' `\begin{` o `\end{`.
fn dentro_argomento_ambiente(linea: &str, da_col: usize) -> bool {
    match prima_del_cursore(linea, da_col).strip_suffix('{') {
        Some(senza_graffa) => {
            let p = senza_graffa.strip_suffix('*').unwrap_or(senza_graffa);
            p.ends_with("\\begin") || p.ends_with("\\end")
        }
        None => false,
    }
}

/// Dopo il cursore c'e' gia' la `}` che chiude l'argomento? Si salta quanto resta del token e le
/// eventuali altre chiavi separate da virgola (`\cite{ro|, b}` e' gia' chiuso).
fn graffa_gia_chiusa(dopo: &str) -> bool {
    dopo.trim_start_matches(|c: char| e_carattere_token(c) || c == ',' || c == ' ')
        .starts_with('}')
}

/// Filtra i candidati gia' ordinati dal ranker quando il prefisso cambia durante la digitazione
/// con popup aperto (mantenendo prima chi inizia con il prefisso).
fn filtra_visibili(candidati: &[RankedCandidate], prefisso: &str) -> Vec<usize> {
    let norm = prefisso.trim_start_matches('\\').to_lowercase();
    if norm.is_empty() {
        return (0..candidati.len()).collect();
    }
    let mut prefissi = Vec::new();
    let mut sottostringhe = Vec::new();
    for (i, ranked) in candidati.iter().enumerate() {
        let label_norm = ranked
            .candidate
            .label
            .trim_start_matches('\\')
            .to_lowercase();
        if label_norm.starts_with(&norm) {
            prefissi.push(i);
        } else if label_norm.contains(&norm) {
            sottostringhe.push(i);
        }
    }
    prefissi.extend(sottostringhe);
    prefissi
}

/// Testo finale da inserire, di quanti caratteri portare il cursore a sinistra dopo l'incolla
/// (per metterlo dentro le graffe) e se conviene riaprire subito il completamento
/// (`\begin{|}` -> ambienti, `\cite{|}` -> chiavi). Non duplica graffe o backslash gia' presenti.
fn prepara_inserimento(
    candidato: &CompletionCandidate,
    cursor_back_dizionario: usize,
    linea: &str,
    da_col: usize,
    col_cursore: usize,
) -> (String, usize, bool) {
    let mut testo = candidato.insert_text.clone();
    let prima_di_da = prima_del_cursore(linea, da_col);
    let parte_da_backslash = linea
        .get(da_col..)
        .is_some_and(|resto| resto.starts_with('\\'));

    if candidato.category == CompletionCategory::Command {
        if prima_di_da.ends_with('\\') && testo.starts_with('\\') {
            // L'intervallo del server parte dopo il backslash gia' digitato.
            testo = testo.trim_start_matches('\\').to_string();
        } else if parte_da_backslash && !testo.starts_with('\\') {
            testo.insert(0, '\\');
        }
    }

    let dopo_cursore = linea.get(col_cursore..).unwrap_or("");

    // Dentro `\begin{...}`, `\cite{...}`: si chiude la `}` solo se manca.
    if dentro_argomento_graffa(linea, da_col) {
        if !testo.ends_with('}') && !graffa_gia_chiusa(dopo_cursore) {
            testo.push('}');
        }
        return (testo, 0, false);
    }

    // Se il dizionario `.tcwl` ha gia' generato segnaposto e `cursor_back` (es. `\frac{}{}`),
    // li si usa direttamente evitando di duplicare `{}` se presenti dopo il cursore.
    if candidato.category == CompletionCategory::Command && cursor_back_dizionario > 0 {
        if dopo_cursore.starts_with('{') {
            if let Some(prima_graffa) = testo.find('{') {
                testo.truncate(prima_graffa);
            }
            return (testo, 0, false);
        }
        let base = testo
            .split('{')
            .next()
            .unwrap_or(&testo)
            .trim_start_matches('\\');
        let riapri = COMANDI_CON_ARGOMENTO.contains(&base);
        return (testo, cursor_back_dizionario, riapri);
    }

    // Ripiego per candidati LSP privi di segnaposto `.tcwl`: si aggiungono `{}` / `{}{}`.
    if candidato.category == CompletionCategory::Command
        && !testo.contains('{')
        && !dopo_cursore.starts_with('{')
    {
        let base = testo.trim_start_matches('\\').to_string();
        if COMANDI_DUE_ARGOMENTI.contains(&base.as_str()) {
            testo.push_str("{}{}");
            return (testo, 3, false);
        }
        if COMANDI_UN_ARGOMENTO.contains(&base.as_str()) {
            let riapri = COMANDI_CON_ARGOMENTO.contains(&base.as_str());
            testo.push_str("{}");
            return (testo, 1, riapri);
        }
    }

    (testo, 0, false)
}

impl Telchar {
    // -------------------------------------------------------------- avvio

    /// Avvia i server configurati e collega i loro flussi di eventi al ciclo di iced.
    pub(crate) fn avvia_lsp(paths: &ToolPaths) -> (Vec<LspSlot>, Task<Message>) {
        let mut slot = Vec::new();
        let mut compiti = Vec::new();
        for id in server_configurati(paths) {
            let (s, t) = Self::avvia_server(id, paths);
            slot.push(s);
            compiti.push(t);
        }
        (slot, Task::batch(compiti))
    }

    pub(crate) fn avvia_server(id: ServerId, paths: &ToolPaths) -> (LspSlot, Task<Message>) {
        let spec = match id {
            ServerId::Texlab => texlab_spec(paths.texlab.as_deref()),
            ServerId::Ltex => ltex_spec(paths.ltex.as_deref(), LTEX_LINGUA_PREDEFINITA),
        };
        let (client, rx) = LspClient::spawn(spec, None);
        let task = Task::run(flusso_eventi(id, rx), |(id, e)| {
            Message::Lsp(LspEventMsg::Evento(id, e))
        });
        (LspSlot { id, client }, task)
    }

    pub(crate) fn texlab_attivo(&self) -> bool {
        self.lsp.iter().any(|s| s.id == ServerId::Texlab)
    }

    /// Sincronizzazione (`didOpen/didChange/didSave/didClose`) a tutti i server; completamento,
    /// definizione e simboli solo a texlab (ltex-ls fornisce solo diagnostiche).
    pub(crate) fn lsp_invia(&self, richiesta: LspRequest) {
        let solo_texlab = matches!(
            richiesta,
            LspRequest::Completion { .. }
                | LspRequest::Definition { .. }
                | LspRequest::DocumentSymbols { .. }
        );
        for slot in &self.lsp {
            if !solo_texlab || slot.id == ServerId::Texlab {
                slot.client.send(richiesta.clone());
            }
        }
    }

    fn lsp_invia_a(&self, server: ServerId, richiesta: LspRequest) {
        if let Some(slot) = self.lsp.iter().find(|s| s.id == server) {
            slot.client.send(richiesta);
        }
    }

    pub(crate) fn aggiorna_stato_lsp(&mut self) {
        self.lsp_stato = if self.lsp_stati.is_empty() {
            "LSP: -".to_string()
        } else {
            let nomi: Vec<String> = self.lsp_stati.values().cloned().collect();
            format!("LSP: {}", nomi.join(" | "))
        };
    }

    /// Sostituisce l'intero testo di un documento gia' aperto (ricarica esterna di una scheda
    /// non attiva).
    pub(crate) fn lsp_invia_testo(&mut self, path: &Path, testo: String) {
        if !self.lsp_aperti.contains(path) {
            return;
        }
        self.lsp_version += 1;
        self.lsp_invia(LspRequest::DidChange {
            path: path.to_path_buf(),
            version: self.lsp_version,
            changes: vec![TextChange {
                range: None,
                text: testo,
            }],
        });
    }

    /// Garantisce che esista un documento aperto presso texlab anche se il file non e' ancora
    /// stato salvato (percorso temporaneo fino al primo salvataggio).
    fn assicura_doc_lsp(&mut self) -> Option<PathBuf> {
        if let Some(path) = &self.lsp_doc {
            return Some(path.clone());
        }
        if self.lsp.is_empty() {
            return None;
        }
        let path = self
            .file_corrente
            .clone()
            .unwrap_or_else(percorso_senza_titolo);
        let testo = self.contenuto.text();
        self.lsp_apri_documento(path.clone(), testo);
        Some(path)
    }

    pub(crate) fn update_lsp(&mut self, messaggio: LspEventMsg) -> Task<Message> {
        match messaggio {
            LspEventMsg::Evento(server, evento) => self.evento_lsp(server, evento),
            LspEventMsg::DebounceScaduto(token) => {
                if token == self.lsp_edit_token {
                    self.lsp_flush();
                    self.lsp_richiedi_simboli();
                }
                Task::none()
            }
            LspEventMsg::SalvaScores(token) => {
                self.cwl.salva_scores_se_corrente(token);
                Task::none()
            }
        }
    }

    /// Il percorso con cui una diagnostica va mostrata: assoluto e normalizzato; `None` per il
    /// documento senza nome (il suo percorso e' un file temporaneo).
    fn file_per_diagnostica(&self, path: &Path) -> Option<PathBuf> {
        if path == percorso_senza_titolo() {
            None
        } else {
            Some(normalize_path(path))
        }
    }

    fn evento_lsp(&mut self, server: ServerId, evento: LspEvent) -> Task<Message> {
        match evento {
            LspEvent::Ready { server: nome } => {
                self.lsp_stati.insert(server, nome);
                self.aggiorna_stato_lsp();
                Task::none()
            }
            LspEvent::Unavailable { reason } => {
                self.lsp.retain(|s| s.id != server);
                self.lsp_stati
                    .insert(server, format!("{} non disponibile", server.nome()));
                self.aggiorna_stato_lsp();
                self.stato = format!("{}: {reason}", server.nome());
                Task::none()
            }
            LspEvent::Diagnostics { path, diagnostics } => {
                let file = self.file_per_diagnostica(&path);
                let mut diagnostics = diagnostics;
                for d in &mut diagnostics {
                    d.file = file.clone();
                    if server == ServerId::Ltex {
                        d.source = DiagnosticSource::Spelling;
                    }
                }
                if diagnostics.is_empty() {
                    self.lsp_diagnostics.remove(&(server, path));
                } else {
                    self.lsp_diagnostics.insert((server, path), diagnostics);
                }
                self.ricalcola_diagnostiche();
                Task::none()
            }
            LspEvent::Symbols { req_id, items } => {
                // Risposte superate (I5): conta solo l'ultima richiesta.
                if req_id == self.lsp_req_simboli {
                    self.outline = items;
                }
                Task::none()
            }
            LspEvent::Completion { req_id, items } => {
                self.completamento_ricevuto(req_id, items);
                Task::none()
            }
            LspEvent::Definition { req_id, targets } => {
                if req_id != self.lsp_req_definizione {
                    return Task::none();
                }
                match targets.into_iter().next() {
                    // Buffer senza nome: la destinazione e' il file temporaneo, non esiste su disco.
                    Some(d)
                        if self.file_corrente.is_none()
                            && self.lsp_doc.as_deref() == Some(d.file.as_path()) =>
                    {
                        self.vai_a_riga(d.line)
                    }
                    Some(destinazione) => self.vai_a_sorgente(destinazione),
                    None => {
                        self.stato = "Nessuna definizione trovata".into();
                        Task::none()
                    }
                }
            }
            LspEvent::ServerExited { server: nome, restart } => {
                self.lsp.retain(|s| s.id != server);
                // Le diagnostiche di un server caduto non sono piu' affidabili.
                self.lsp_diagnostics.retain(|(s, _), _| *s != server);
                self.ricalcola_diagnostiche();
                let riavvii = self.lsp_riavvii.entry(server).or_insert(0);
                if restart && *riavvii < MAX_RIAVVII {
                    *riavvii += 1;
                    let n = *riavvii;
                    self.lsp_stati
                        .insert(server, format!("{nome} riavviato ({n}/{MAX_RIAVVII})"));
                    self.aggiorna_stato_lsp();
                    let paths = self.impostazioni.paths.clone();
                    let (slot, task) = Self::avvia_server(server, &paths);
                    self.lsp.push(slot);
                    // Il nuovo server non conosce i documenti: si riaprono tutti.
                    let aperti: Vec<PathBuf> = self.lsp_aperti.iter().cloned().collect();
                    for path in aperti {
                        if let Some(testo) = self.testo_per_percorso(&path) {
                            self.lsp_version += 1;
                            self.lsp_invia_a(
                                server,
                                LspRequest::DidOpen {
                                    path,
                                    text: testo,
                                    version: self.lsp_version,
                                },
                            );
                        }
                    }
                    if server == ServerId::Texlab {
                        self.lsp_richiedi_simboli();
                    }
                    task
                } else {
                    self.lsp_stati.insert(server, format!("{nome} terminato"));
                    self.aggiorna_stato_lsp();
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }

    // -------------------------------------------------------------- sincronizzazione

    /// Apre il documento presso i server (se gia' aperto, lo risincronizza per intero), lo rende
    /// il documento attivo e chiede l'Outline. Gli altri documenti restano aperti: le schede.
    pub(crate) fn lsp_apri_documento(&mut self, path: PathBuf, testo: String) {
        self.lsp_version += 1;
        let richiesta = if self.lsp_aperti.insert(path.clone()) {
            LspRequest::DidOpen {
                path: path.clone(),
                text: testo,
                version: self.lsp_version,
            }
        } else {
            LspRequest::DidChange {
                path: path.clone(),
                version: self.lsp_version,
                changes: vec![TextChange {
                    range: None,
                    text: testo,
                }],
            }
        };
        self.lsp_invia(richiesta);
        self.lsp_sporco = false;
        self.lsp_edit_token += 1;
        self.lsp_doc = Some(path);
        self.lsp_richiedi_simboli();
    }

    /// Rende attivo presso i server il documento della scheda attiva (aprendolo se serve).
    pub(crate) fn lsp_sincronizza_attiva(&mut self) {
        if self.lsp.is_empty() {
            return;
        }
        let path = self
            .file_corrente
            .clone()
            .unwrap_or_else(percorso_senza_titolo);
        if self.lsp_aperti.contains(&path) {
            self.lsp_sporco = false;
            self.lsp_edit_token += 1;
            self.lsp_doc = Some(path);
            self.lsp_richiedi_simboli();
        } else {
            let testo = self.contenuto.text();
            self.lsp_apri_documento(path, testo);
        }
    }

    /// Chiude `path` presso i server (chiusura di una scheda) e ne scarta le diagnostiche.
    pub(crate) fn lsp_chiudi_path(&mut self, path: &Path) {
        if self.lsp_aperti.remove(path) {
            self.lsp_invia(LspRequest::DidClose {
                path: path.to_path_buf(),
            });
            self.lsp_diagnostics.retain(|(_, p), _| p != path);
            self.ricalcola_diagnostiche();
        }
        if self.lsp_doc.as_deref() == Some(path) {
            self.lsp_doc = None;
            self.lsp_sporco = false;
            self.outline.clear();
            self.completamento = None;
        }
    }

    /// Segna il documento come modificato e programma l'invio di `didChange` dopo il debounce.
    pub(crate) fn lsp_programma_debounce(&mut self) -> Task<Message> {
        if self.assicura_doc_lsp().is_none() {
            return Task::none();
        }
        self.lsp_sporco = true;
        self.lsp_edit_token += 1;
        let token = self.lsp_edit_token;
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(DEBOUNCE_MS)).await;
                token
            },
            |t| Message::Lsp(LspEventMsg::DebounceScaduto(t)),
        )
    }

    /// Invia subito `didChange` (sync completa) se ci sono modifiche non inviate.
    pub(crate) fn lsp_flush(&mut self) {
        if !self.lsp_sporco {
            return;
        }
        let Some(path) = self.lsp_doc.clone() else {
            return;
        };
        self.lsp_sporco = false;
        self.lsp_version += 1;
        let richiesta = LspRequest::DidChange {
            path,
            version: self.lsp_version,
            changes: vec![TextChange {
                range: None,
                text: self.contenuto.text(),
            }],
        };
        self.lsp_invia(richiesta);
    }

    /// Dopo un salvataggio: `didSave` se il documento e' gia' aperto, altrimenti lo si apre
    /// (primo salvataggio di un file senza nome, o "salva con nome"); in quel caso il documento
    /// temporaneo del buffer senza nome si chiude.
    pub(crate) fn lsp_dopo_salvataggio(&mut self, path: &Path) {
        if self.lsp_aperti.contains(path) {
            if self.lsp_doc.as_deref() == Some(path) {
                self.lsp_flush();
            }
            self.lsp_invia(LspRequest::DidSave {
                path: path.to_path_buf(),
            });
        } else {
            self.lsp_chiudi_path(&percorso_senza_titolo());
            let testo = self.contenuto.text();
            self.lsp_apri_documento(path.to_path_buf(), testo);
        }
    }

    pub(crate) fn lsp_richiedi_simboli(&mut self) {
        let Some(path) = self.lsp_doc.clone() else {
            return;
        };
        self.lsp_next_req += 1;
        self.lsp_req_simboli = self.lsp_next_req;
        self.lsp_invia(LspRequest::DocumentSymbols {
            req_id: self.lsp_req_simboli,
            path,
        });
    }

    // -------------------------------------------------------------- diagnostiche

    /// Cartella rispetto a cui sono espressi i percorsi relativi delle diagnostiche.
    pub(crate) fn cartella_base(&self) -> Option<PathBuf> {
        self.radice_build
            .as_deref()
            .and_then(Path::parent)
            .or_else(|| self.file_corrente.as_deref().and_then(Path::parent))
            .map(Path::to_path_buf)
    }

    /// Ricostruisce la vista unificata: errori della build per primi, poi le diagnostiche live
    /// (texlab e ortografia). `Diagnostic.file` e' gia' assoluto e normalizzato.
    pub(crate) fn ricalcola_diagnostiche(&mut self) {
        let live: Vec<Diagnostic> = self
            .lsp_diagnostics
            .values()
            .flat_map(|v| v.iter().cloned())
            .collect();
        self.diagnostics = merge_diagnostics(&self.build_diagnostics, &live);
    }

    // -------------------------------------------------------------- Go to Definition

    pub(crate) fn vai_a_definizione(&mut self) -> Task<Message> {
        self.chiudi_menu();
        if !self.texlab_attivo() {
            self.stato = "Definizione: LSP non disponibile".into();
            return Task::none();
        }
        let Some(path) = self.assicura_doc_lsp() else {
            return Task::none();
        };
        self.lsp_flush();
        self.lsp_next_req += 1;
        self.lsp_req_definizione = self.lsp_next_req;
        let (riga, colonna) = self.contenuto.cursor_position();
        self.lsp_invia(LspRequest::Definition {
            req_id: self.lsp_req_definizione,
            path,
            at: Position {
                line: riga,
                column: colonna,
            },
        });
        self.stato = "Ricerca della definizione...".into();
        Task::none()
    }

    // -------------------------------------------------------------- completamento

    /// `(riga 0-based, colonna in byte, testo della riga)` del cursore.
    fn linea_cursore(&self) -> (usize, usize, String) {
        let (riga, colonna) = self.contenuto.cursor_position();
        let testo = self.contenuto.text();
        let linea = testo.split('\n').nth(riga).unwrap_or("").to_string();
        (riga, colonna, linea)
    }

    /// Ricava il [`SyntaxContext`] al cursore interrogando l'albero incrementale `tree-sitter`.
    fn contesto_sintattico_cursore(&self) -> SyntaxContext {
        let offset = offset_cursore_byte(&self.contenuto);
        self.syntax.context_at(offset)
    }

    /// Fonde dizionari `.tcwl` (base + pacchetti dichiarati), sorgenti locali del CST (`\label`,
    /// `active_env`), candidati dell'LSP, `supersede.tcwl` e `scores.tcwl` tramite il ranker
    /// deterministico a 4 fasce.
    fn ranka_candidati_contestuali(
        &mut self,
        contesto: &SyntaxContext,
        candidati_lsp: &[CompletionCandidate],
        prefisso: &str,
        esplicito: bool,
    ) -> Vec<RankedCandidate> {
        let pacchetti = self.syntax.extract_packages();
        let voci = self.cwl.voci_attive(&pacchetti);
        let sorgenti = LocalSources {
            labels: self.syntax.extract_labels(),
            citations: Vec::new(),
            files: Vec::new(),
        };
        let opzioni = RankOptions {
            now: now_unix_secs(),
            explicit: esplicito,
            strict_context: true,
            max_results: None,
        };

        merge_and_rank(&RankInput {
            prefix: prefisso,
            context: contesto,
            entries: &voci,
            lsp: candidati_lsp,
            supersede: &self.cwl.supersede,
            scores: &self.cwl.scores,
            sources: &sorgenti,
            options: &opzioni,
        })
    }

    /// Stima della posizione del cursore (angolo in basso a sinistra) nel contenuto dello
    /// `scrollable` dell'editor. Vale quanto `metriche`: solo font monospace a dimensione fissa.
    fn ancora_popup(&self, riga: usize, colonna: usize) -> Point {
        let n_righe = self.contenuto.line_count().max(1);
        let larghezza = self
            .editor_viewport
            .as_ref()
            .map(|vp| vp.bounds().width)
            .unwrap_or(LARGHEZZA_PREDEFINITA);
        let colonne = metriche::colonne(larghezza, n_righe);
        let testo = self.contenuto.text();
        let righe_prima: usize = testo
            .lines()
            .take(riga)
            .map(|l| metriche::righe_visuali(l, colonne))
            .sum();
        let linea = testo.split('\n').nth(riga).unwrap_or("");
        let prefisso = prima_del_cursore(linea, colonna);
        let riga_nel_blocco = metriche::righe_visuali(prefisso, colonne).saturating_sub(1);
        let colonna_visuale = prefisso.chars().count() % colonne;

        let x = metriche::larghezza_gutter(n_righe)
            + metriche::SPAZIO_GUTTER
            + metriche::PADDING_EDITOR
            + colonna_visuale as f32 * metriche::LARGHEZZA_CARATTERE;
        let y = metriche::PADDING_EDITOR
            + (righe_prima + riga_nel_blocco + 1) as f32 * metriche::ALTEZZA_RIGA;
        Point::new(x, y)
    }

    /// Chiede i candidati al cursore. `esplicito` = richiesto dall'utente (Ctrl+Spazio): in caso
    /// di impossibilita' lo dice nella barra di stato.
    pub(crate) fn richiedi_completamento(&mut self, esplicito: bool) {
        self.richiedi_completamento_con_trigger(esplicito, None);
    }

    fn richiedi_completamento_con_trigger(&mut self, esplicito: bool, trigger_char: Option<char>) {
        let contesto = self.contesto_sintattico_cursore();

        // Nei commenti `%...` il completamento automatico e' soppresso; resta disponibile su Ctrl+Spazio.
        if contesto.zone == DocumentZone::Comment && !esplicito {
            self.completamento = None;
            return;
        }

        // Calcola subito i candidati locali (dizionari `.tcwl` + CST + `supersede` + `scores`):
        // garantisce risposta istantanea a 0 ms e funzionamento completo anche quando `texlab`
        // e' assente o `Unavailable`.
        let (riga, colonna, linea) = self.linea_cursore();
        let da_colonna = inizio_token(&linea, colonna).min(colonna);
        if let Some(prefisso) = linea
            .get(da_colonna..colonna)
            .filter(|p| prefisso_valido(p))
        {
            let locali = self.ranka_candidati_contestuali(&contesto, &[], prefisso, esplicito);
            if !locali.is_empty() {
                let visibili = (0..locali.len()).collect();
                self.completamento = Some(CompletionState {
                    candidati: locali,
                    visibili,
                    selezione: 0,
                    riga,
                    da_colonna,
                    ancora: self.ancora_popup(riga, colonna),
                });
            }
        }

        if !self.texlab_attivo() {
            if esplicito && self.completamento.is_none() {
                self.stato = "Completamento: nessun suggerimento (texlab non disponibile)".into();
            }
            return;
        }
        let Some(path) = self.assicura_doc_lsp() else {
            return;
        };
        // Il server deve vedere il testo aggiornato prima della richiesta (stesso canale: ordine garantito).
        self.lsp_flush();
        self.lsp_next_req += 1;
        self.lsp_req_completamento = self.lsp_next_req;
        let (riga, colonna) = self.contenuto.cursor_position();
        self.lsp_invia(LspRequest::Completion {
            req_id: self.lsp_req_completamento,
            path,
            at: Position {
                line: riga,
                column: colonna,
            },
            trigger_char,
        });
    }

    fn completamento_ricevuto(&mut self, req_id: u64, candidati_lsp: Vec<CompletionCandidate>) {
        if req_id != self.lsp_req_completamento {
            return;
        }
        let contesto = self.contesto_sintattico_cursore();
        let era_aperto = self.completamento.is_some();

        if contesto.zone == DocumentZone::Comment && !era_aperto {
            self.completamento = None;
            return;
        }

        // Il cursore puo' essere avanzato mentre il server rispondeva: il prefisso si ricalcola ora.
        let (riga, colonna, linea) = self.linea_cursore();
        let da_colonna = candidati_lsp
            .iter()
            .find_map(|c| c.replace_from)
            .unwrap_or_else(|| inizio_token(&linea, colonna))
            .min(colonna);
        let Some(prefisso) = linea
            .get(da_colonna..colonna)
            .filter(|p| prefisso_valido(p))
        else {
            self.completamento = None;
            return;
        };

        let candidati =
            self.ranka_candidati_contestuali(&contesto, &candidati_lsp, prefisso, era_aperto);
        if candidati.is_empty() {
            self.completamento = None;
            return;
        }
        let visibili = (0..candidati.len()).collect();
        self.completamento = Some(CompletionState {
            candidati,
            visibili,
            selezione: 0,
            riga,
            da_colonna,
            ancora: self.ancora_popup(riga, colonna),
        });
    }

    /// Dopo ogni azione dell'editor: aggiorna/chiude il popup aperto, apre quello automatico
    /// su `\` e su `{` dopo `\cite`, `\ref`, `\begin`, `\input`..., e lo riattiva se si
    /// continua a digitare dentro un comando gia' esistente.
    pub(crate) fn completamento_dopo_azione(&mut self, inserito: Option<char>) {
        if self.completamento.is_some() {
            self.completamento_aggiorna();
        }
        let contesto = self.contesto_sintattico_cursore();
        if contesto.zone == DocumentZone::Comment {
            return;
        }

        match inserito {
            Some('\\') => self.richiedi_completamento_con_trigger(false, Some('\\')),
            Some('{') => {
                let argomento_completabile = contesto
                    .inside_arg
                    .as_ref()
                    .and_then(arg_kind)
                    .is_some();
                let (_, colonna, linea) = self.linea_cursore();
                let prima = prima_del_cursore(&linea, colonna);
                let prima = prima.strip_suffix('{').unwrap_or(prima);
                if argomento_completabile || trigger_dopo_graffa(prima) {
                    self.richiedi_completamento_con_trigger(false, Some('{'));
                }
            }
            Some(c) if e_carattere_token(c) && self.completamento.is_none() => {
                let argomento_completabile = contesto
                    .inside_arg
                    .as_ref()
                    .and_then(arg_kind)
                    .is_some();
                let (_, colonna, linea) = self.linea_cursore();
                if argomento_completabile || contesto_completamento_attivo(&linea, colonna) {
                    self.richiedi_completamento_con_trigger(false, None);
                }
            }
            _ => {}
        }
    }

    /// Rifiltra i candidati sul testo digitato; chiude il popup se il cursore esce dal token
    /// o entra in un commento.
    fn completamento_aggiorna(&mut self) {
        let Some(mut stato) = self.completamento.take() else {
            return;
        };
        let contesto = self.contesto_sintattico_cursore();
        if contesto.zone == DocumentZone::Comment {
            return;
        }
        let (riga, colonna, linea) = self.linea_cursore();
        if riga != stato.riga || colonna < stato.da_colonna {
            return;
        }
        let Some(prefisso) = linea
            .get(stato.da_colonna..colonna)
            .filter(|p| prefisso_valido(p))
        else {
            return;
        };

        // Quando l'LSP non e' attivo il ricalcolo locale in memoria e' istantaneo e riordina
        // dinamicamente `Supersede` / `PrefixMatch` / `SubstringMatch` al cambiare del prefisso.
        if !self.texlab_attivo() {
            let locali = self.ranka_candidati_contestuali(&contesto, &[], prefisso, false);
            if locali.is_empty() {
                return;
            }
            stato.visibili = (0..locali.len()).collect();
            stato.candidati = locali;
        } else {
            let visibili = filtra_visibili(&stato.candidati, prefisso);
            if visibili.is_empty() {
                return;
            }
            stato.visibili = visibili;
        }
        stato.selezione = 0;
        stato.ancora = self.ancora_popup(riga, colonna);
        self.completamento = Some(stato);
    }

    pub(crate) fn completamento_sposta(&mut self, delta: i32) {
        if let Some(c) = self.completamento.as_mut() {
            let n = c.visibili.len() as i32;
            if n > 0 {
                c.selezione = (c.selezione as i32 + delta).rem_euclid(n) as usize;
            }
        }
    }

    /// Clic su una voce del popup: le voci usano `mouse_area` e non tolgono il fuoco all'editor.
    pub(crate) fn completamento_seleziona(&mut self, posizione: usize) -> Task<Message> {
        if let Some(c) = self.completamento.as_mut() {
            c.selezione = posizione.min(c.visibili.len().saturating_sub(1));
        }
        self.completamento_accetta()
    }

    /// Sostituisce il testo digitato con il candidato selezionato, inserendo eventuali `{}`
    /// e posizionando il cursore all'interno dell'argomento, e aggiorna `scores.tcwl`.
    pub(crate) fn completamento_accetta(&mut self) -> Task<Message> {
        let Some(stato) = self.completamento.take() else {
            return Task::none();
        };
        let Some(ranked) = stato
            .visibili
            .get(stato.selezione)
            .and_then(|&i| stato.candidati.get(i))
            .cloned()
        else {
            return Task::none();
        };
        let (riga, colonna, linea) = self.linea_cursore();
        let mut da_col = ranked
            .candidate
            .replace_from
            .unwrap_or(stato.da_colonna)
            .min(colonna);
        while !linea.is_char_boundary(da_col) {
            da_col -= 1;
        }
        if riga != stato.riga {
            return Task::none();
        }
        let digitato = linea.get(da_col..colonna).unwrap_or("");
        let da_cancellare = digitato.chars().count();
        let (testo, sposta_sx, riapri) = prepara_inserimento(
            &ranked.candidate,
            ranked.cursor_back,
            &linea,
            da_col,
            colonna,
        );

        // Registra l'utilizzo in `scores.tcwl` (`[frequent]`).
        let chiave_freq = if ranked.key.starts_with('\\') {
            Some(ranked.key.clone())
        } else if dentro_argomento_ambiente(&linea, da_col) {
            Some(format!("\\begin{{{}}}", ranked.key))
        } else {
            None
        };
        let task_scores = match chiave_freq.and_then(|k| self.cwl.registra_uso(&k)) {
            Some(token) => Task::perform(
                async move {
                    tokio::time::sleep(Duration::from_millis(DEBOUNCE_SCORES_MS)).await;
                    token
                },
                |t| Message::Lsp(LspEventMsg::SalvaScores(t)),
            ),
            None => Task::none(),
        };

        for _ in 0..da_cancellare {
            crate::editor::sintassi::esegui_azione_con_sintassi(
                &mut self.syntax,
                &mut self.contenuto,
                Action::Edit(Edit::Backspace),
            );
        }
        crate::editor::sintassi::esegui_azione_con_sintassi(
            &mut self.syntax,
            &mut self.contenuto,
            Action::Edit(Edit::Paste(Arc::new(testo))),
        );
        for _ in 0..sposta_sx {
            self.contenuto.perform(Action::Move(Motion::Left));
        }
        self.modificato = true;
        let debounce = self.lsp_programma_debounce();
        if riapri && sposta_sx > 0 {
            // `\begin{|}` -> ambienti, `\cite{|}` -> chiavi.
            self.richiedi_completamento_con_trigger(false, Some('{'));
        }
        Task::batch([self.segui_cursore(), debounce, task_scores])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(label: &str, insert: &str, category: CompletionCategory) -> CompletionCandidate {
        CompletionCandidate {
            label: label.to_string(),
            insert_text: insert.to_string(),
            detail: None,
            category,
            replace_from: None,
        }
    }

    fn comando(nome: &str) -> CompletionCandidate {
        cand(nome, nome, CompletionCategory::Command)
    }

    #[test]
    fn percorso_relativo_alla_base() {
        assert_eq!(
            relativo_a(Some(Path::new("/a/b")), Path::new("/a/b/c/d.tex")),
            "c/d.tex"
        );
        assert_eq!(relativo_a(Some(Path::new("/x")), Path::new("/a/d.tex")), "/a/d.tex");
        assert_eq!(relativo_a(None, Path::new("d.tex")), "d.tex");
        assert_eq!(relativo_a(Some(Path::new("")), Path::new("d.tex")), "d.tex");
    }

    #[test]
    fn inizio_del_token() {
        assert_eq!(inizio_token("\\sec", 4), 0);
        assert_eq!(inizio_token("testo \\sec", 10), 6);
        assert_eq!(inizio_token("ab {fo", 6), 4);
        assert_eq!(inizio_token("x\\", 2), 1);
        assert_eq!(inizio_token("ab ", 3), 3);
        assert_eq!(inizio_token("", 0), 0);
        assert_eq!(inizio_token("\\cite{fig:a-1", 13), 6);
    }

    #[test]
    fn inizio_del_token_con_unicode() {
        // `è` occupa 2 byte: la colonna 1 cade dentro il carattere e si riporta a 0.
        assert_eq!(inizio_token("è", 1), 0);
        assert_eq!(inizio_token("è\\a", 4), 2);
    }

    #[test]
    fn prefissi_validi_e_non() {
        assert!(prefisso_valido(""));
        assert!(prefisso_valido("\\"));
        assert!(prefisso_valido("\\sec"));
        assert!(prefisso_valido("fig:a-1"));
        assert!(prefisso_valido("refs/a.bib"));
        assert!(!prefisso_valido("a b"));
        assert!(!prefisso_valido("a{"));
        assert!(!prefisso_valido("a,b"));
        assert!(!prefisso_valido("ab\\c"));
    }

    #[test]
    fn graffa_dopo_i_comandi_giusti() {
        assert!(trigger_dopo_graffa("come in \\cite"));
        assert!(trigger_dopo_graffa("\\ref"));
        assert!(trigger_dopo_graffa("\\eqref"));
        assert!(trigger_dopo_graffa("\\input"));
        assert!(trigger_dopo_graffa("\\begin"));
        assert!(trigger_dopo_graffa("\\end"));
        assert!(trigger_dopo_graffa("\\cite[p.~3]"));
        assert!(trigger_dopo_graffa("\\cite[a][b]"));
        assert!(trigger_dopo_graffa("\\cite*"));
        assert!(trigger_dopo_graffa("\\Cref"));
    }

    #[test]
    fn graffa_dopo_altri_comandi_non_apre() {
        assert!(!trigger_dopo_graffa("\\textbf"));
        assert!(!trigger_dopo_graffa("\\section"));
        assert!(!trigger_dopo_graffa("\\label"));
        assert!(!trigger_dopo_graffa("cite"));
        assert!(!trigger_dopo_graffa("\\citex"));
        assert!(!trigger_dopo_graffa("\\blend"));
        assert!(!trigger_dopo_graffa("]"));
        assert!(!trigger_dopo_graffa(""));
    }

    #[test]
    fn confine_di_carattere_nel_prefisso() {
        assert_eq!(prima_del_cursore("aèb", 2), "a");
        assert_eq!(prima_del_cursore("aèb", 3), "aè");
        assert_eq!(prima_del_cursore("ab", 99), "ab");
    }

    #[test]
    fn contesto_attivo_su_comandi_e_argomenti() {
        assert!(contesto_completamento_attivo("\\sec", 4));
        assert!(contesto_completamento_attivo("testo \\textb", 12));
        assert!(contesto_completamento_attivo("\\begin{fig", 10));
        assert!(contesto_completamento_attivo("\\cite{ros", 9));
        assert!(!contesto_completamento_attivo("\\", 1));
        assert!(!contesto_completamento_attivo("testo", 5));
        assert!(!contesto_completamento_attivo("\\textbf{ab", 10));
        assert!(!contesto_completamento_attivo("\\cite{a,ro", 10));
    }

    #[test]
    fn argomento_gia_chiuso_dopo_il_cursore() {
        assert!(graffa_gia_chiusa("}"));
        assert!(graffa_gia_chiusa("zi}"));
        assert!(graffa_gia_chiusa(", altra}"));
        assert!(!graffa_gia_chiusa(""));
        assert!(!graffa_gia_chiusa(" testo"));
        assert!(!graffa_gia_chiusa("\\textbf{x}"));
    }

    #[test]
    fn inserimento_comando_con_un_argomento() {
        let c = comando("section");
        let (t, sx, riapri) = prepara_inserimento(&c, 0, "\\sec", 0, 4);
        assert_eq!((t.as_str(), sx, riapri), ("\\section{}", 1, false));
    }

    #[test]
    fn inserimento_comando_con_due_argomenti() {
        let c = comando("frac");
        let (t, sx, _) = prepara_inserimento(&c, 0, "x = \\fr", 4, 7);
        assert_eq!((t.as_str(), sx), ("\\frac{}{}", 3));
    }

    #[test]
    fn inserimento_da_dizionario_con_cursor_back() {
        let c = cand("\\frac{num}{den}", "\\frac{}{}", CompletionCategory::Command);
        let (t, sx, riapri) = prepara_inserimento(&c, 3, "x = \\fr", 4, 7);
        assert_eq!((t.as_str(), sx, riapri), ("\\frac{}{}", 3, false));

        let beg = cand("\\begin{env}", "\\begin{}", CompletionCategory::Command);
        let (t, sx, riapri) = prepara_inserimento(&beg, 1, "\\beg", 0, 4);
        assert_eq!((t.as_str(), sx, riapri), ("\\begin{}", 1, true));
    }

    #[test]
    fn inserimento_begin_riapre_gli_ambienti() {
        let c = comando("begin");
        let (t, sx, riapri) = prepara_inserimento(&c, 0, "\\beg", 0, 4);
        assert_eq!((t.as_str(), sx, riapri), ("\\begin{}", 1, true));
    }

    #[test]
    fn inserimento_comando_senza_argomenti_noti() {
        let (t, sx, riapri) = prepara_inserimento(&comando("alpha"), 0, "\\al", 0, 3);
        assert_eq!((t.as_str(), sx, riapri), ("\\alpha", 0, false));
    }

    #[test]
    fn inserimento_non_duplica_la_graffa_aperta() {
        let (t, sx, _) = prepara_inserimento(&comando("section"), 0, "\\sec{x}", 0, 4);
        assert_eq!((t.as_str(), sx), ("\\section", 0));

        let c_dict = cand("\\section{title}", "\\section{}", CompletionCategory::Command);
        let (t, sx, _) = prepara_inserimento(&c_dict, 1, "\\sec{x}", 0, 4);
        assert_eq!((t.as_str(), sx), ("\\section", 0));
    }

    #[test]
    fn inserimento_non_duplica_il_backslash() {
        // L'intervallo del server parte dopo il `\` gia' digitato e il testo lo riporta.
        let c = cand("\\section", "\\section", CompletionCategory::Command);
        let (t, sx, _) = prepara_inserimento(&c, 0, "\\sec", 1, 4);
        assert_eq!((t.as_str(), sx), ("section{}", 1));
        // Intervallo dal backslash e testo senza: lo si rimette.
        let (t, _, _) = prepara_inserimento(&comando("alpha"), 0, "\\al", 0, 3);
        assert_eq!(t, "\\alpha");
    }

    #[test]
    fn inserimento_chiave_chiude_la_graffa_solo_se_manca() {
        let chiave = cand("rossi2020", "rossi2020", CompletionCategory::Citation);
        let (t, sx, _) = prepara_inserimento(&chiave, 0, "\\cite{ros", 6, 9);
        assert_eq!((t.as_str(), sx), ("rossi2020}", 0));
        let (t, _, _) = prepara_inserimento(&chiave, 0, "\\cite{ros}", 6, 9);
        assert_eq!(t, "rossi2020");
        let (t, _, _) = prepara_inserimento(&chiave, 0, "\\cite{ro, b}", 6, 8);
        assert_eq!(t, "rossi2020");
    }

    #[test]
    fn inserimento_ambiente_dentro_begin() {
        let amb = cand("figure", "figure", CompletionCategory::Environment);
        let (t, sx, _) = prepara_inserimento(&amb, 0, "\\begin{fi", 7, 9);
        assert_eq!((t.as_str(), sx), ("figure}", 0));
        // Dopo `\begin{}` con cursore dentro, la `}` esiste gia'.
        let (t, _, _) = prepara_inserimento(&amb, 0, "\\begin{fi}", 7, 9);
        assert_eq!(t, "figure");
    }

    #[test]
    fn percorso_del_buffer_senza_nome() {
        let p = percorso_senza_titolo();
        assert!(p.ends_with("senza_titolo.tex"));
        assert!(p.parent().is_some_and(Path::is_dir));
    }
}
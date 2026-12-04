//! Integrazione LSP: sincronizzazione dei documenti con debounce, Outline, fusione delle
//! diagnostiche, completamento e Go to Definition. Il crate `telchar-lsp` non conosce la GUI:
//! qui si traducono i suoi eventi in stato dell'app.

use crate::app::{CompletionState, LspEventMsg, Message, Telchar};
use crate::editor::metriche;
use iced::futures::stream::{self, Stream};
use iced::widget::text_editor::{Action, Edit};
use iced::{Point, Task};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use telchar_core::{
    filter_candidates, merge_diagnostics, CompletionCandidate, CompletionCategory, Diagnostic,
};
use telchar_lsp::{
    EventReceiver, LspClient, LspEvent, LspRequest, LspServerSpec, Position, TextChange,
};

/// Attesa dopo l'ultima modifica prima di inviare `didChange`.
const DEBOUNCE_MS: u64 = 280;
/// Riavvii automatici consentiti dopo la caduta del server.
const MAX_RIAVVII: u8 = 3;
/// Larghezza assunta per l'editor finche' lo `scrollable` non ha notificato la sua area.
const LARGHEZZA_PREDEFINITA: f32 = 800.0;

/// Comandi dopo i quali `{` apre il completamento (chiavi, label, file).
const COMANDI_CON_ARGOMENTO: [&str; 22] = [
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
    "bibliography",
];

fn flusso_eventi(rx: EventReceiver) -> impl Stream<Item = LspEvent> {
    stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|e| (e, rx)) })
}

// ------------------------------------------------------------------ funzioni pure

/// Percorso relativo a `base` (separatori `/`); se non e' sotto `base` resta com'e'.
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
/// `\input`... (anche con argomenti opzionali `[...]` o asterisco).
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

impl Telchar {
    // -------------------------------------------------------------- avvio

    /// Avvia il client LSP (texlab) e collega lo stream dei suoi eventi al ciclo di iced.
    pub(crate) fn avvia_lsp() -> (Option<LspClient>, Task<Message>) {
        let (client, rx) = LspClient::spawn(LspServerSpec::texlab(), None);
        let task = Task::run(flusso_eventi(rx), |e| Message::Lsp(LspEventMsg::Evento(e)));
        (Some(client), task)
    }

    pub(crate) fn lsp_invia(&self, richiesta: LspRequest) {
        if let Some(client) = &self.lsp {
            client.send(richiesta);
        }
    }

    pub(crate) fn update_lsp(&mut self, messaggio: LspEventMsg) -> Task<Message> {
        match messaggio {
            LspEventMsg::Evento(evento) => self.evento_lsp(evento),
            LspEventMsg::DebounceScaduto(token) => {
                if token == self.lsp_edit_token {
                    self.lsp_flush();
                    self.lsp_richiedi_simboli();
                }
                Task::none()
            }
        }
    }

    fn evento_lsp(&mut self, evento: LspEvent) -> Task<Message> {
        match evento {
            LspEvent::Ready { server } => {
                self.lsp_stato = format!("LSP: {server}");
                Task::none()
            }
            LspEvent::Unavailable { reason } => {
                self.lsp = None;
                self.lsp_stato = "LSP: non disponibile".into();
                self.stato = format!("LSP: {reason}");
                Task::none()
            }
            LspEvent::Diagnostics { path, diagnostics } => {
                if diagnostics.is_empty() {
                    self.lsp_diagnostics.remove(&path);
                } else {
                    self.lsp_diagnostics.insert(path, diagnostics);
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
                    Some(destinazione) => self.vai_a_sorgente(destinazione),
                    None => {
                        self.stato = "Nessuna definizione trovata".into();
                        Task::none()
                    }
                }
            }
            LspEvent::ServerExited { server, restart } => {
                self.lsp = None;
                if restart && self.lsp_riavvii < MAX_RIAVVII {
                    self.lsp_riavvii += 1;
                    self.lsp_stato = format!("LSP: {server} riavviato ({}/{MAX_RIAVVII})", self.lsp_riavvii);
                    let (client, task) = Self::avvia_lsp();
                    self.lsp = client;
                    // Il nuovo server non conosce il documento: lo si riapre.
                    if let Some(path) = self.lsp_doc.take() {
                        let testo = self.contenuto.text();
                        self.lsp_apri_documento(path, testo);
                    }
                    task
                } else {
                    self.lsp_stato = format!("LSP: {server} terminato");
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }

    // -------------------------------------------------------------- sincronizzazione

    /// Apre il documento presso il server (chiudendo il precedente) e chiede l'Outline.
    pub(crate) fn lsp_apri_documento(&mut self, path: PathBuf, testo: String) {
        self.lsp_chiudi_documento();
        self.lsp_version = 1;
        self.lsp_sporco = false;
        self.lsp_edit_token += 1;
        self.lsp_doc = Some(path.clone());
        self.lsp_invia(LspRequest::DidOpen {
            path,
            text: testo,
            version: self.lsp_version,
        });
        self.lsp_richiedi_simboli();
    }

    pub(crate) fn lsp_chiudi_documento(&mut self) {
        if let Some(vecchio) = self.lsp_doc.take() {
            self.lsp_invia(LspRequest::DidClose {
                path: vecchio.clone(),
            });
            self.lsp_diagnostics.remove(&vecchio);
            self.outline.clear();
            self.completamento = None;
            self.ricalcola_diagnostiche();
        }
    }

    /// Segna il documento come modificato e programma l'invio di `didChange` dopo il debounce.
    pub(crate) fn lsp_programma_debounce(&mut self) -> Task<Message> {
        if self.lsp_doc.is_none() {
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
    /// (primo salvataggio di un file senza nome, o "salva con nome").
    pub(crate) fn lsp_dopo_salvataggio(&mut self, path: &Path) {
        let stesso = self.lsp_doc.as_deref() == Some(path);
        if stesso {
            self.lsp_flush();
            self.lsp_invia(LspRequest::DidSave {
                path: path.to_path_buf(),
            });
        } else {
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

    /// Ricostruisce la vista unificata: errori della build per primi, poi gli avvisi live.
    pub(crate) fn ricalcola_diagnostiche(&mut self) {
        let base = self.cartella_base();
        let mut live: Vec<Diagnostic> = Vec::new();
        for (path, diagnostiche) in &self.lsp_diagnostics {
            let relativo = relativo_a(base.as_deref(), path);
            for d in diagnostiche {
                let mut d = d.clone();
                d.file = Some(relativo.clone());
                live.push(d);
            }
        }
        self.diagnostics = merge_diagnostics(&self.build_diagnostics, &live);
    }

    // -------------------------------------------------------------- Go to Definition

    pub(crate) fn vai_a_definizione(&mut self) -> Task<Message> {
        self.chiudi_menu();
        let Some(path) = self.lsp_doc.clone() else {
            self.stato = "Definizione: salva il file prima".into();
            return Task::none();
        };
        if self.lsp.is_none() {
            self.stato = "Definizione: LSP non disponibile".into();
            return Task::none();
        }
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
        let Some(path) = self.lsp_doc.clone() else {
            if esplicito {
                self.stato = "Completamento: salva il file prima".into();
            }
            return;
        };
        if self.lsp.is_none() {
            if esplicito {
                self.stato = "Completamento: LSP non disponibile".into();
            }
            return;
        }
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
        });
    }

    fn completamento_ricevuto(&mut self, req_id: u64, candidati: Vec<CompletionCandidate>) {
        if req_id != self.lsp_req_completamento {
            return;
        }
        self.completamento = None;
        if candidati.is_empty() {
            return;
        }
        // Il cursore puo' essere avanzato mentre il server rispondeva: il prefisso si ricalcola ora.
        let (riga, colonna, linea) = self.linea_cursore();
        let da_colonna = candidati
            .iter()
            .find_map(|c| c.replace_from)
            .unwrap_or_else(|| inizio_token(&linea, colonna));
        let Some(prefisso) = linea
            .get(da_colonna..colonna)
            .filter(|p| prefisso_valido(p))
        else {
            return;
        };
        let visibili = filter_candidates(&candidati, prefisso);
        if visibili.is_empty() {
            return;
        }
        self.completamento = Some(CompletionState {
            candidati,
            visibili,
            selezione: 0,
            riga,
            da_colonna,
            ancora: self.ancora_popup(riga, colonna),
        });
    }

    /// Dopo ogni azione dell'editor: aggiorna/chiude il popup aperto e apre quello automatico
    /// su `\` e su `{` dopo `\cite`, `\ref`, `\input`...
    pub(crate) fn completamento_dopo_azione(&mut self, inserito: Option<char>) {
        if self.completamento.is_some() {
            self.completamento_aggiorna();
        }
        match inserito {
            Some('\\') => self.richiedi_completamento(false),
            Some('{') => {
                let (_, colonna, linea) = self.linea_cursore();
                let prima = prima_del_cursore(&linea, colonna);
                let prima = prima.strip_suffix('{').unwrap_or(prima);
                if trigger_dopo_graffa(prima) {
                    self.richiedi_completamento(false);
                }
            }
            _ => {}
        }
    }

    /// Rifiltra i candidati sul testo digitato; chiude il popup se il cursore esce dal token.
    fn completamento_aggiorna(&mut self) {
        let Some(mut stato) = self.completamento.take() else {
            return;
        };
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
        let visibili = filter_candidates(&stato.candidati, prefisso);
        if visibili.is_empty() {
            return;
        }
        stato.visibili = visibili;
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

    pub(crate) fn completamento_seleziona(&mut self, posizione: usize) -> Task<Message> {
        if let Some(c) = self.completamento.as_mut() {
            c.selezione = posizione.min(c.visibili.len().saturating_sub(1));
        }
        // Il clic sul popup toglie il fuoco all'editor: lo si riporta (come in `vai_a_riga`).
        Task::batch([self.completamento_accetta(), iced::widget::focus_next()])
    }

    /// Sostituisce il testo digitato con il candidato selezionato.
    pub(crate) fn completamento_accetta(&mut self) -> Task<Message> {
        let Some(stato) = self.completamento.take() else {
            return Task::none();
        };
        let Some(candidato) = stato
            .visibili
            .get(stato.selezione)
            .and_then(|&i| stato.candidati.get(i))
        else {
            return Task::none();
        };
        let (riga, colonna, linea) = self.linea_cursore();
        if riga != stato.riga || colonna < stato.da_colonna {
            return Task::none();
        }
        let digitato = linea.get(stato.da_colonna..colonna).unwrap_or("");
        let da_cancellare = digitato.chars().count();

        let mut testo = candidato.insert_text.clone();
        // Ripiego senza intervallo del server: se il token inizia con `\` il comando lo mantiene.
        let parte_da_backslash = linea
            .get(stato.da_colonna..)
            .is_some_and(|resto| resto.starts_with('\\'));
        if candidato.replace_from.is_none()
            && candidato.category == CompletionCategory::Command
            && parte_da_backslash
            && !testo.starts_with('\\')
        {
            testo.insert(0, '\\');
        }

        for _ in 0..da_cancellare {
            self.contenuto.perform(Action::Edit(Edit::Backspace));
        }
        self.contenuto
            .perform(Action::Edit(Edit::Paste(Arc::new(testo))));
        self.modificato = true;
        let debounce = self.lsp_programma_debounce();
        Task::batch([self.segui_cursore(), debounce])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(trigger_dopo_graffa("\\cite[p.~3]"));
        assert!(trigger_dopo_graffa("\\cite[a][b]"));
        assert!(trigger_dopo_graffa("\\cite*"));
        assert!(trigger_dopo_graffa("\\Cref"));
    }

    #[test]
    fn graffa_dopo_altri_comandi_non_apre() {
        assert!(!trigger_dopo_graffa("\\textbf"));
        assert!(!trigger_dopo_graffa("\\section"));
        assert!(!trigger_dopo_graffa("cite"));
        assert!(!trigger_dopo_graffa("\\citex"));
        assert!(!trigger_dopo_graffa("]"));
        assert!(!trigger_dopo_graffa(""));
    }

    #[test]
    fn confine_di_carattere_nel_prefisso() {
        assert_eq!(prima_del_cursore("aèb", 2), "a");
        assert_eq!(prima_del_cursore("aèb", 3), "aè");
        assert_eq!(prima_del_cursore("ab", 99), "ab");
    }
}

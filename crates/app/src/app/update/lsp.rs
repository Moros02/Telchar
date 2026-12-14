//! Integrazione LSP e completamento contestuale: sincronizzazione dei documenti con debounce,
//! Outline, fusione delle diagnostiche, ranking a 4 fasce (dizionari `.tcwl` + contesto lessicale
//! + `texlab` + `supersede.tcwl` + `scores.tcwl`) e Go to Definition.
//!
//! La logica pura (token, range di sostituzione, testo inserito) sta in
//! `editor::completamento`; qui c'e' solo il cablaggio con lo stato dell'app.

use crate::app::{
    CompletionState, LspEventMsg, Message, RichiestaCompletamento, ServerId, Telchar,
};
use crate::editor::completamento::{
    backslash_doppio, contesto_completamento_attivo, dentro_argomento_ambiente, e_carattere_token,
    inizio_token, piano_sostituzione, prefisso_valido, prima_del_cursore, trigger_dopo_graffa,
    Inserimento,
};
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
use telchar_core::{merge_diagnostics, CompletionCandidate, Diagnostic, DocumentZone, SyntaxContext};
use telchar_lsp::{
    EventReceiver, LspClient, LspEvent, LspRequest, LspServerSpec, Position, TextChange,
};

/// Attesa dopo l'ultima modifica prima di inviare `didChange`.
const DEBOUNCE_MS: u64 = 280;
/// Attesa prima di scrivere `scores.tcwl` su disco dopo l'accettazione di un candidato.
const DEBOUNCE_SCORES_MS: u64 = 500;
/// Riavvii automatici consentiti dopo la caduta del server.
const MAX_RIAVVII: u8 = 3;
/// Larghezza assunta per l'editor finche' lo `scrollable` non ha notificato la sua area.
const LARGHEZZA_PREDEFINITA: f32 = 800.0;

/// Percorso usato presso texlab per un buffer nuovo non ancora salvato, cosi' il completamento
/// funziona dal primo istante. Sta in una cartella dedicata (non direttamente in `temp`) perche'
/// la sua cartella diventa il `rootUri` e texlab la scansiona.
pub(crate) fn percorso_senza_titolo() -> PathBuf {
    let cartella = std::env::temp_dir().join("telchar_senza_titolo");
    let _ = std::fs::create_dir_all(&cartella);
    cartella.join("senza_titolo.tex")
}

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

/// Aggiunge a `base` gli elementi di `extra` non ancora presenti, mantenendo l'ordine.
fn unisci(mut base: Vec<String>, extra: Vec<String>) -> Vec<String> {
    for e in extra {
        if !base.contains(&e) {
            base.push(e);
        }
    }
    base
}

impl Telchar {
    // -------------------------------------------------------------- avvio

    /// Avvia il client LSP (texlab) e collega lo stream dei suoi eventi al ciclo di iced.
    pub(crate) fn avvia_lsp() -> (Option<LspClient>, Task<Message>) {
        let (client, rx) = LspClient::spawn(LspServerSpec::texlab(), None);
        let task = Task::run(flusso_eventi(rx), |e| {
            Message::Lsp(LspEventMsg::Evento(ServerId::Texlab, e))
        });
        (Some(client), task)
    }

    pub(crate) fn lsp_invia(&self, richiesta: LspRequest) {
        if let Some(client) = &self.lsp {
            client.send(richiesta);
        }
    }

    /// Garantisce che esista un documento aperto presso texlab anche se il file non e' ancora
    /// stato salvato (percorso temporaneo fino al primo salvataggio).
    fn assicura_doc_lsp(&mut self) -> Option<PathBuf> {
        if let Some(path) = &self.lsp_doc {
            return Some(path.clone());
        }
        self.lsp.as_ref()?;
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
            LspEventMsg::Evento(_server, evento) => self.evento_lsp(evento),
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
            LspEvent::ServerExited { server, restart } => {
                self.lsp = None;
                if restart && self.lsp_riavvii < MAX_RIAVVII {
                    self.lsp_riavvii += 1;
                    self.lsp_stato =
                        format!("LSP: {server} riavviato ({}/{MAX_RIAVVII})", self.lsp_riavvii);
                    let (client, task) = Self::avvia_lsp();
                    self.lsp = client;
                    // Il nuovo server non conosce i documenti aperti in precedenza: li si riapre.
                    self.lsp_aperti.clear();
                    self.lsp_doc = None;
                    for (i, scheda) in self.schede.iter().enumerate() {
                        if i != self.scheda_attiva {
                            if let Some(p) = &scheda.path {
                                self.lsp_version += 1;
                                self.lsp_aperti.insert(p.clone());
                                self.lsp_invia(LspRequest::DidOpen {
                                    path: p.clone(),
                                    text: scheda.contenuto.text(),
                                    version: self.lsp_version,
                                });
                            }
                        }
                    }
                    self.lsp_sincronizza_attiva();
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

    /// Apre o aggiorna `path` presso il server LSP come documento attivo e chiede l'Outline.
    pub(crate) fn lsp_apri_documento(&mut self, path: PathBuf, testo: String) {
        if let Some(vecchio) = self.lsp_doc.take() {
            if vecchio != path {
                self.lsp_chiudi_path(&vecchio);
            }
        }
        self.lsp_version += 1;
        self.lsp_sporco = false;
        self.lsp_edit_token += 1;
        self.lsp_doc = Some(path.clone());
        if self.lsp_aperti.insert(path.clone()) {
            self.lsp_invia(LspRequest::DidOpen {
                path,
                text: testo,
                version: self.lsp_version,
            });
        } else {
            self.lsp_invia(LspRequest::DidChange {
                path,
                version: self.lsp_version,
                changes: vec![TextChange {
                    range: None,
                    text: testo,
                }],
            });
        }
        self.lsp_richiedi_simboli();
    }

    /// Chiude `path` presso il server LSP e lo rimuove da `lsp_aperti`.
    pub(crate) fn lsp_chiudi_path(&mut self, path: &Path) {
        if self.lsp_aperti.remove(path) {
            self.lsp_invia(LspRequest::DidClose {
                path: path.to_path_buf(),
            });
        }
        self.lsp_diagnostics.remove(path);
        if self.lsp_doc.as_deref() == Some(path) {
            self.lsp_doc = None;
            self.lsp_sporco = false;
            self.outline.clear();
            self.chiudi_completamento();
        }
        self.ricalcola_diagnostiche();
    }

    /// Sincronizza il buffer attivo presso il server LSP (`DidOpen` se nuovo, `DidChange`
    /// se era gia' aperto) e richiede i simboli per l'Outline.
    pub(crate) fn lsp_sincronizza_attiva(&mut self) {
        let path = self
            .file_corrente
            .clone()
            .unwrap_or_else(percorso_senza_titolo);
        let testo = self.contenuto.text();

        self.lsp_version += 1;
        self.lsp_sporco = false;
        self.lsp_edit_token += 1;
        self.lsp_doc = Some(path.clone());

        if self.lsp_aperti.insert(path.clone()) {
            self.lsp_invia(LspRequest::DidOpen {
                path,
                text: testo,
                version: self.lsp_version,
            });
        } else {
            self.lsp_invia(LspRequest::DidChange {
                path,
                version: self.lsp_version,
                changes: vec![TextChange {
                    range: None,
                    text: testo,
                }],
            });
        }
        self.lsp_richiedi_simboli();
    }

    /// Invia all'LSP il testo aggiornato di un file ricaricato dal disco (`fs_esterno.rs`).
    pub(crate) fn lsp_invia_testo(&mut self, path: &Path, testo: String) {
        let path_buf = path.to_path_buf();
        let e_attivo = self.lsp_doc.as_deref() == Some(path);

        self.lsp_version += 1;
        if e_attivo {
            self.lsp_sporco = false;
            self.lsp_edit_token += 1;
        }

        if self.lsp_aperti.insert(path_buf.clone()) {
            self.lsp_invia(LspRequest::DidOpen {
                path: path_buf,
                text: testo,
                version: self.lsp_version,
            });
        } else {
            self.lsp_invia(LspRequest::DidChange {
                path: path_buf,
                version: self.lsp_version,
                changes: vec![TextChange {
                    range: None,
                    text: testo,
                }],
            });
        }

        if e_attivo {
            self.lsp_richiedi_simboli();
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
        // Buffer senza nome: l'unico documento aperto e' il file temporaneo, quindi le voci
        // restano senza file (e cliccabili) invece di mostrare il percorso temporaneo.
        let senza_titolo = self.file_corrente.is_none();
        let mostra_warning = self.impostazioni.mostra_warning_sintassi;
        let mut live: Vec<Diagnostic> = Vec::new();
        for (path, diagnostiche) in &self.lsp_diagnostics {
            let relativo = relativo_a(base.as_deref(), path);
            for d in diagnostiche {
                if !mostra_warning && d.severity == telchar_core::Severity::Warning {
                    continue;
                }
                let mut d = d.clone();
                d.file = if senza_titolo {
                    None
                } else {
                    Some(PathBuf::from(relativo.clone()))
                };
                live.push(d);
            }
        }
        self.diagnostics = merge_diagnostics(&self.build_diagnostics, &live);
    }

    // -------------------------------------------------------------- Go to Definition

    pub(crate) fn vai_a_definizione(&mut self) -> Task<Message> {
        self.chiudi_menu();
        if self.lsp.is_none() {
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

    /// Chiude il popup e scarta la risposta LSP ancora attesa (non deve riaprirlo).
    pub(crate) fn chiudi_completamento(&mut self) {
        self.completamento = None;
        self.completamento_richiesta = None;
    }

    /// `(riga 0-based, colonna in byte, testo della riga)` del cursore.
    fn linea_cursore(&self) -> (usize, usize, String) {
        let (riga, colonna) = self.contenuto.cursor_position();
        let linea = self
            .contenuto
            .line(riga)
            .map(|l| {
                let s: &str = &l;
                s.to_string()
            })
            .unwrap_or_default();
        (riga, colonna, linea)
    }

    /// Contesto sintattico al cursore. Si calcola sul testo corrente dell'editor (non
    /// sull'albero incrementale): vale anche con `\begin{ca` o `\beg` ancora incompleti.
    fn contesto_sintattico_cursore(&self) -> SyntaxContext {
        let testo = self.contenuto.text();
        let offset = offset_cursore_byte(&self.contenuto);
        telchar_syntax::context_in_text(&testo, offset)
    }

    /// Fonde dizionari `.tcwl` (base + pacchetti dichiarati), sorgenti locali (`\label`,
    /// `active_env`), candidati dell'LSP, `supersede.tcwl` e `scores.tcwl` tramite il ranker
    /// deterministico a 4 fasce.
    fn ranka_candidati_contestuali(
        &mut self,
        contesto: &SyntaxContext,
        candidati_lsp: &[CompletionCandidate],
        prefisso: &str,
        esplicito: bool,
    ) -> Vec<RankedCandidate> {
        let testo_corrente = self.contenuto.text();
        // CST + scansione lessicale del testo: una dichiarazione non riconosciuta dalla
        // grammatica (codice incompleto) non fa perdere il dizionario del pacchetto.
        let pacchetti_locali = unisci(
            self.syntax.extract_packages(),
            telchar_syntax::lexical::packages(&testo_corrente),
        );
        let classi_locali = unisci(
            self.syntax.extract_classes(),
            telchar_syntax::lexical::classes(&testo_corrente),
        );
        let inclusi_locali = unisci(
            self.syntax.extract_inputs(),
            telchar_syntax::lexical::inputs(&testo_corrente),
        );
        let etichette = unisci(
            self.syntax.extract_labels(),
            telchar_syntax::lexical::labels(&testo_corrente),
        );
        let pacchetti = self.cwl.raccolta_pacchetti_progetto(
            self.file_corrente.as_deref(),
            self.radice_build.as_deref(),
            &testo_corrente,
            &pacchetti_locali,
            &classi_locali,
            &inclusi_locali,
        );
        let voci = self.cwl.voci_attive(&pacchetti);
        let sorgenti = LocalSources {
            labels: etichette,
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

    /// Invia la richiesta `textDocument/completion` e ricorda dove e' partita: la risposta si
    /// applica solo se il cursore e' ancora nello stesso token.
    fn invia_richiesta_lsp(
        &mut self,
        esplicito: bool,
        trigger_char: Option<char>,
        riga: usize,
        colonna: usize,
        da_colonna: usize,
    ) {
        if self.lsp.is_none() {
            self.completamento_richiesta = None;
            return;
        }
        let Some(path) = self.assicura_doc_lsp() else {
            return;
        };
        // Il server deve vedere il testo aggiornato prima della richiesta (stesso canale: ordine garantito).
        self.lsp_flush();
        self.lsp_next_req += 1;
        let req_id = self.lsp_next_req;
        self.lsp_req_completamento = req_id;
        self.completamento_richiesta = Some(RichiestaCompletamento {
            req_id,
            riga,
            da_colonna,
            esplicito,
        });
        self.lsp_invia(LspRequest::Completion {
            req_id,
            path,
            at: Position {
                line: riga,
                column: colonna,
            },
            trigger_char,
        });
    }

    fn richiedi_completamento_con_trigger(&mut self, esplicito: bool, trigger_char: Option<char>) {
        let contesto = self.contesto_sintattico_cursore();

        // Nei commenti `%...` il completamento automatico e' soppresso; resta disponibile su Ctrl+Spazio.
        if contesto.zone == DocumentZone::Comment && !esplicito {
            self.chiudi_completamento();
            return;
        }

        // Calcola subito i candidati locali (dizionari `.tcwl` + contesto + `supersede` + `scores`):
        // risposta immediata e completamento funzionante anche con `texlab` assente.
        let (riga, colonna, linea) = self.linea_cursore();
        let da_colonna = inizio_token(&linea, colonna).min(colonna);
        let prefisso = linea
            .get(da_colonna..colonna)
            .filter(|p| prefisso_valido(p));
        match prefisso {
            Some(prefisso) => {
                let locali = self.ranka_candidati_contestuali(&contesto, &[], prefisso, esplicito);
                if locali.is_empty() {
                    self.completamento = None;
                } else {
                    let visibili = (0..locali.len()).collect();
                    self.completamento = Some(CompletionState {
                        candidati: locali,
                        visibili,
                        selezione: 0,
                        riga,
                        da_colonna,
                        ancora: self.ancora_popup(riga, colonna),
                        lsp_candidati: Vec::new(),
                        e_comando: prefisso.starts_with('\\'),
                        prefisso_lsp_len: prefisso.chars().count(),
                    });
                }
            }
            None => self.completamento = None,
        }

        if self.lsp.is_none() {
            self.completamento_richiesta = None;
            if esplicito && self.completamento.is_none() {
                self.stato = "Completamento: nessun suggerimento (texlab non disponibile)".into();
            }
            return;
        }
        self.invia_richiesta_lsp(esplicito, trigger_char, riga, colonna, da_colonna);
    }

    fn completamento_ricevuto(&mut self, req_id: u64, candidati_lsp: Vec<CompletionCandidate>) {
        // Risposte superate (I5): conta solo l'ultima richiesta, e solo se il popup non e' stato
        // chiuso nel frattempo (Esc, clic, cursore spostato).
        if req_id != self.lsp_req_completamento {
            return;
        }
        let Some(richiesta) = self.completamento_richiesta else {
            return;
        };
        if richiesta.req_id != req_id {
            return;
        }
        let contesto = self.contesto_sintattico_cursore();
        let era_aperto = self.completamento.is_some();

        // Il cursore puo' essere avanzato mentre il server rispondeva: il prefisso si ricalcola
        // ora, ma solo se si e' ancora nello stesso token della richiesta.
        let (riga, colonna, linea) = self.linea_cursore();
        let da_colonna = inizio_token(&linea, colonna).min(colonna);
        if riga != richiesta.riga || da_colonna != richiesta.da_colonna {
            self.completamento_richiesta = None;
            return;
        }
        let esplicito = era_aperto || richiesta.esplicito;
        if contesto.zone == DocumentZone::Comment && !esplicito {
            self.chiudi_completamento();
            return;
        }
        let Some(prefisso) = linea
            .get(da_colonna..colonna)
            .filter(|p| prefisso_valido(p))
        else {
            self.chiudi_completamento();
            return;
        };

        // Se l'utente aveva spostato la selezione con le frecce, la si conserva.
        let chiave_scelta: Option<String> = self.completamento.as_ref().and_then(|c| {
            if c.selezione == 0 {
                return None;
            }
            c.visibili
                .get(c.selezione)
                .and_then(|&i| c.candidati.get(i))
                .map(|r| r.key.clone())
        });

        let candidati =
            self.ranka_candidati_contestuali(&contesto, &candidati_lsp, prefisso, esplicito);
        self.completamento_richiesta = None;
        if candidati.is_empty() {
            self.completamento = None;
            return;
        }
        let selezione = chiave_scelta
            .and_then(|k| candidati.iter().position(|c| c.key == k))
            .unwrap_or(0);
        let visibili = (0..candidati.len()).collect();
        self.completamento = Some(CompletionState {
            candidati,
            visibili,
            selezione,
            riga,
            da_colonna,
            ancora: self.ancora_popup(riga, colonna),
            lsp_candidati: candidati_lsp,
            e_comando: prefisso.starts_with('\\'),
            prefisso_lsp_len: prefisso.chars().count(),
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
            Some('\\') => {
                // `\\` (a-capo forzato): il secondo backslash non apre il popup.
                let (_, colonna, linea) = self.linea_cursore();
                if !backslash_doppio(&linea, colonna) {
                    self.richiedi_completamento_con_trigger(false, Some('\\'));
                }
            }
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

    /// Ricalcola l'elenco sul testo digitato (ranking completo, con gli ultimi candidati LSP
    /// ricevuti); chiude il popup se il cursore esce dal token, entra in un commento o non
    /// restano candidati. Se il prefisso si accorcia (Backspace) i candidati dell'LSP, filtrati
    /// sul prefisso piu' lungo, non bastano piu': si richiedono di nuovo.
    fn completamento_aggiorna(&mut self) {
        let Some(stato) = self.completamento.take() else {
            return;
        };
        // Da qui ogni `return` che non reinserisce lo stato lascia il popup chiuso.
        let contesto = self.contesto_sintattico_cursore();
        if contesto.zone == DocumentZone::Comment {
            self.completamento_richiesta = None;
            return;
        }
        let (riga, colonna, linea) = self.linea_cursore();
        if riga != stato.riga || colonna < stato.da_colonna {
            self.completamento_richiesta = None;
            return;
        }
        let Some(prefisso) = linea
            .get(stato.da_colonna..colonna)
            .filter(|p| prefisso_valido(p))
        else {
            self.completamento_richiesta = None;
            return;
        };
        // Cancellato il `\` iniziale: non si sta piu' scrivendo un comando.
        if stato.e_comando && !prefisso.starts_with('\\') {
            self.completamento_richiesta = None;
            return;
        }

        let candidati =
            self.ranka_candidati_contestuali(&contesto, &stato.lsp_candidati, prefisso, false);
        if candidati.is_empty() {
            self.completamento_richiesta = None;
            return;
        }
        let lunghezza = prefisso.chars().count();
        let accorciato = lunghezza < stato.prefisso_lsp_len;
        let visibili = (0..candidati.len()).collect();
        self.completamento = Some(CompletionState {
            candidati,
            visibili,
            selezione: 0,
            riga,
            da_colonna: stato.da_colonna,
            ancora: self.ancora_popup(riga, colonna),
            lsp_candidati: stato.lsp_candidati,
            e_comando: stato.e_comando,
            prefisso_lsp_len: if accorciato {
                lunghezza
            } else {
                stato.prefisso_lsp_len
            },
        });
        if accorciato {
            self.invia_richiesta_lsp(false, None, riga, colonna, stato.da_colonna);
        }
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
    ///
    /// Il range sostituito e' sempre `[inizio del token, cursore)` ricalcolato sulla riga
    /// corrente (vedi `editor::completamento::piano_sostituzione`): il prefisso digitato, backslash
    /// compreso, viene cancellato per intero, qualunque intervallo abbia suggerito il server.
    pub(crate) fn completamento_accetta(&mut self) -> Task<Message> {
        let Some(stato) = self.completamento.take() else {
            return Task::none();
        };
        self.completamento_richiesta = None;
        let Some(ranked) = stato
            .visibili
            .get(stato.selezione)
            .and_then(|&i| stato.candidati.get(i))
            .cloned()
        else {
            return Task::none();
        };
        let (riga, colonna, linea) = self.linea_cursore();
        if riga != stato.riga {
            return Task::none();
        }
        let da_colonna = inizio_token(&linea, colonna);
        let piano = piano_sostituzione(
            &ranked.candidate,
            ranked.cursor_back,
            &linea,
            da_colonna,
            colonna,
        );
        let Inserimento {
            testo,
            sposta_sx,
            consuma_graffa: consuma_graffa_dopo,
            riapri,
        } = piano.inserimento;

        // Registra l'utilizzo in `scores.tcwl` (`[frequent]`).
        let chiave_freq = if ranked.key.starts_with('\\') {
            Some(ranked.key.clone())
        } else if dentro_argomento_ambiente(&linea, piano.da_col) {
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

        for _ in 0..piano.cancella {
            crate::editor::sintassi::esegui_azione_con_sintassi(
                &mut self.syntax,
                &mut self.contenuto,
                Action::Edit(Edit::Backspace),
            );
        }
        if consuma_graffa_dopo {
            crate::editor::sintassi::esegui_azione_con_sintassi(
                &mut self.syntax,
                &mut self.contenuto,
                Action::Edit(Edit::Delete),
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
    fn unione_senza_doppioni() {
        let u = unisci(
            vec!["a".to_string(), "b".to_string()],
            vec!["b".to_string(), "c".to_string()],
        );
        assert_eq!(u, vec!["a", "b", "c"]);
    }

    #[test]
    fn percorso_del_buffer_senza_nome() {
        let p = percorso_senza_titolo();
        assert!(p.ends_with("senza_titolo.tex"));
        assert!(p.parent().is_some_and(Path::is_dir));
    }
}

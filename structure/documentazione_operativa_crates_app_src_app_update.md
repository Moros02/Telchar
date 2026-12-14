La cartella `crates/app/src/app/update` implementa la logica di transizione di stato (`update`) di `Telchar` nel ciclo Elm/Iced, suddivisa per dominio funzionale (editor, schede, I/O, watcher FS, build, PDF, LSP/completamento, ricerca e terminale). I moduli ricevono messaggi tipizzati dal dispatcher principale, mutano direttamente lo stato centralizzato `Telchar` e restituiscono `Task<Message>` asincroni per operazioni su disco, IPC e sottoprocessi. Il flusso interno è fortemente accoppiato su `Telchar`: modifiche nell'editor o nel FS esterno innescano sincronizzazione LSP (`lsp.rs`), invalidazione diagnostiche e salvataggi multi-buffer prima della pipeline di compilazione (`build.rs`), che a sua volta alimenta il visualizzatore (`pdf.rs`) e la navigazione SyncTeX tra sorgente e PDF (`schede.rs`, `editor.rs`).

## `mod.rs`
- **Contenuto e dati:** dichiarazione dei 9 sottomoduli privati (`build`, `editor`, `fs_esterno`, `io`, `lsp`, `pdf`, `ricerca`, `schede`, `terminale`) che estendono `impl Telchar`.
- **Responsabilità e invarianti:** aggrega i metodi `pub(crate)` di aggiornamento e li espone al modulo genitore `crate::app` senza introdurre stato proprio.
- **Funzioni chiave:** nessuna funzione definita; funge esclusivamente da punto di montaggio dei blocchi `impl Telchar`.
- **Input / Output e impatto:** collega i sottomoduli a `crate::app`. L'aggiunta, rimozione o rinomina di file in `update/` richiede l'aggiornamento delle dichiarazioni `mod` in questo file.

## `build.rs`
- **Contenuto e dati:** costanti `ESTENSIONI_AUX: &[&str]` (`["aux", "toc", "lof", "lot", "out", "bbl", "bcf", "nav", "snm", "vrb"]`); utilizza `Richiesta`, `Termine`, `BuildEventMsg`, `SalvatiProgetto`, `BuildCanceller`, `BuildEvent`, `BuildId`, `CompileError`, `CompileOutput`, `ResolvedStep` e `MAX_CARATTERI_LOG_BUILD`.
- **Responsabilità e invarianti:** orchestra la coalescenza delle richieste di build tramite `self.scheduler`, salva tutti i buffer modificati prima di avviare la catena di comandi e gestisce streaming output, stdin interattivo e cancellazione. Invariante critica: prima di eseguire processi esterni salva uno snapshot in RAM dei file ausiliari (`ESTENSIONI_AUX`) e lo ripristina in caso di errore o annullamento per non corrompere le build successive. Inoltre, `modificato` viene azzerato al salvataggio pre-build e non al termine della compilazione.
- **Funzioni chiave:**
  - `pub(crate) fn in_compilazione(&self) -> bool`: interroga `self.scheduler.in_corso()`.
  - `pub(crate) fn avvia_build(&mut self) -> Task<Message>`: accoda o avvia la build salvando buffer attivo e `altre_schede_modificate()`.
  - `pub(crate) fn annulla_build(&mut self) -> Task<Message>`: invia segnale su `BuildCanceller` (terminando l'albero processi via `taskkill` su Windows) o annulla in fase di salvataggio.
  - `pub(crate) fn salvato_per_compilare(&mut self, id: BuildId, risultato: Result<SalvatiProgetto, IoError>) -> Task<Message>`: aggiorna stato/LSP post-salvataggio e lancia `avvia_esecuzione`.
  - `pub(crate) fn update_build(&mut self, messaggio: BuildEventMsg) -> Task<Message>`: gestisce `StepStarted`, `Output`, `Finished`, `Cancelled` e invio righe su `build_stdin_tx`.
  - `async fn esegui_catena(...)`: esegue sequenzialmente i `ResolvedStep::External` con `max_print_line=1000`, gestendo `-interaction=errorstopmode` in modalità interattiva.
- **Input / Output e impatto:** riceve `BuildEventMsg` e `IoMessage::SalvatoPerCompilare`; muta `scheduler`, `canceller`, `build_log_buffer`, `log_content`, `build_diagnostics`, `impronta_bib` e `ultimo_output`. Chiama `io::salva_progetto`, `terminale::pulisci_ansi`, `lsp.rs` (`lsp_invia`, `lsp_dopo_salvataggio`, `ricalcola_diagnostiche`), `schede.rs` (`imposta_progetto`) e `pdf.rs` (`carica_pdf`).

## `editor.rs`
- **Contenuto e dati:** costanti `LARGHEZZA_VISTA_PREDEFINITA: f32 = 800.0`, `ALTEZZA_VISTA_PREDEFINITA: f32 = 600.0`.
- **Responsabilità e invarianti:** elabora le azioni sull'editor principale e sul pannello log, mantenendo sincronizzato l'albero sintattico (`self.syntax`), la ricerca, il debounce LSP e lo scorrimento automatico del cursore. Invariante: `EditorMessage::LogAction` blocca qualsiasi `Action::Edit(_)` rendendo il log strictly read-only.
- **Funzioni chiave:**
  - `pub(crate) fn stesso_file(a: &Path, b: &Path) -> bool`: confronta percorsi per uguaglianza diretta o `canonicalize()`.
  - `pub(crate) fn cima_riga_px(righe_visuali: &[usize], riga: usize) -> f32` e `pub(crate) fn offset_per_mostrare(cima: f32, altezza_vista: f32) -> f32`: calcolano l'offset verticale dello scrollable per posizionare la riga a 1/3 dall'alto.
  - `pub(crate) fn update_editor(&mut self, messaggio: EditorMessage) -> Task<Message>`: smista azioni editor, viewport, cursore, menu contestuale e query di ricerca.
  - `pub(crate) fn imposta_log(&mut self, testo: &str)`: sostituisce `log_content` e sposta il cursore a `Motion::DocumentEnd`.
  - `pub(crate) fn posizione_cursore(&self) -> Option<telchar_core::SourceLocation>`: restituisce riga 1-based e colonna byte 0-based del file attivo.
  - `pub(crate) fn vai_a_riga(&mut self, riga: usize) -> Task<Message>`: posiziona e seleziona l'intera riga logica (iterando `Motion::Down` per gestire il soft-wrap) e scorre la vista.
  - `pub(crate) fn segui_cursore(&self) -> Task<Message>`: calcola tramite `metriche` se il cursore esce dal viewport e genera `scrollable::scroll_to`.
- **Input / Output e impatto:** riceve `EditorMessage`; muta `contenuto`, `syntax`, `modificato`, `editor_viewport`, `editor_cursor`, `menu_editor`, `log_content` e `ricerca`. Invoca `crate::editor::sintassi`, `crate::editor::metriche`, `ricerca.rs`, `lsp.rs` (`lsp_programma_debounce`, `completamento_dopo_azione`). La firma di `stesso_file` è condivisa con `build.rs`, `fs_esterno.rs`, `io.rs` e `schede.rs`.

## `fs_esterno.rs`
- **Contenuto e dati:** costante `DEBOUNCE_FS_MS: u64 = 250`; utilizza `IoMessage`, `Conflitto`, `FsEvent`, `TipoFile`, `Azione`, `BuildArtifacts`.
- **Responsabilità e invarianti:** gestisce gli eventi del file watcher (`notify`) con debounce per percorso tramite token incrementale (`fs_token`), distinguendo sorgenti, PDF e `telchar.toml`. Invarianti: le scritture effettuate da Telchar vengono filtrate tramite `registro_fs` (hash del contenuto) per evitare loop di ricarica; i PDF vengono ignorati mentre `in_compilazione()` è vero; i conflitti su buffer sporchi generano `Conflitto` non bloccanti anziché sovrascrivere il buffer.
- **Funzioni chiave:**
  - `pub(crate) fn update_fs(&mut self, messaggio: IoMessage) -> Task<Message>`: gestisce eventi FS, scadenza debounce, letture completate e aggiornamenti di elenco/configurazione progetto.
  - `pub(crate) fn config_progetto_letta(&mut self, testo: Option<String>)`: ricostruisce `self.impostazioni` (livelli 4 -> 3 -> 2) e riallinea `profilo` e `motore` se invalidati.
  - `pub(crate) fn ricarica_scheda(&mut self, i: usize, testo: String)`: sostituisce il contenuto della scheda `i` (attiva o parcheggiata), ricostruisce `syntax`, azzera `modificato` e notifica l'LSP.
  - `pub(crate) fn conflitto_ricarica(&mut self) -> Task<Message>` e `pub(crate) fn conflitto_ignora(&mut self) -> Task<Message>`: risolvono il banner di conflitto sulla scheda attiva.
- **Input / Output e impatto:** chiamato da `io.rs` per i messaggi FS/progetto; muta `fs_debounce`, `elenco_progetto`, `conflitti`, `registro_fs`, `impostazioni` e i buffer delle schede. Chiama `crate::fs_logic`, `crate::settings_io`, `lsp.rs` (`lsp_flush`, `lsp_invia_testo`), `schede.rs` (`scansiona_progetto`) e `pdf.rs` (`carica_pdf`).

## `io.rs`
- **Contenuto e dati:** utilizza `IoMessage`, `SalvatiProgetto`, `IoError`, `normalize_path`, `parse_magic_comments`.
- **Responsabilità e invarianti:** incapsula le operazioni I/O utente (dialoghi di apertura/salvataggio file, salvataggio atomico di progetto, gestione file `.tcwl`/preset e temi) e instrada gli esiti asincroni. Invariante: ogni salvataggio registra l'hash in `self.registro_fs` prima o immediatamente dopo la scrittura per sopprimere i falsi positivi del watcher FS.
- **Funzioni chiave:**
  - `pub(crate) fn radice_per(path: &Path, testo: &str) -> PathBuf`: risolve `% !TeX root = ...` relativo alla directory del file o ripiega su `path`.
  - `pub(crate) async fn elenca_sorgenti(dir: PathBuf) -> Vec<PathBuf>`: scansione ricorsiva (ignorando directory/file nascosti `.`) di `.tex`, `.bib`, `.sty`, `.cls`.
  - `pub(crate) async fn salva(path_esistente: Option<PathBuf>, testo: String) -> Result<PathBuf, IoError>` e `pub(crate) async fn salva_progetto(...) -> Result<SalvatiProgetto, IoError>`: salvano su disco richiedendo dialogo se il percorso manca.
  - `pub(crate) fn apri_file(&self) -> Task<Message>` e `pub(crate) fn salva_file(&self) -> Task<Message>`: avviano i rispettivi `Task::perform`.
  - `pub(crate) fn update_io(&mut self, messaggio: IoMessage) -> Task<Message>`: gestisce completamento di apertura/salvataggio, CWL utente, import/export preset, selezione tema e delega i messaggi FS residui a `self.update_fs`.
- **Input / Output e impatto:** riceve `IoMessage`; muta `file_corrente`, `modificato`, `registro_fs`, `conflitti`, `cwl` e `stato`. Delega a `schede.rs` (`apri_in_scheda`, `imposta_progetto`), `build.rs` (`salvato_per_compilare`), `lsp.rs` (`lsp_dopo_salvataggio`) e `fs_esterno.rs` (`update_fs`).

## `lsp.rs`
- **Contenuto e dati:** costanti `DEBOUNCE_MS: u64 = 280`, `DEBOUNCE_SCORES_MS: u64 = 500`, `MAX_RIAVVII: u8 = 3`, `LARGHEZZA_PREDEFINITA: f32 = 800.0`; utilizza `CompletionState`, `LspEventMsg`, `RichiestaCompletamento`, `ServerId`, `RankInput`, `RankOptions`, `RankedCandidate`, `LspClient`, `LspEvent`, `LspRequest`.
- **Responsabilità e invarianti:** gestisce il ciclo di vita di `texlab` (spawn, riavvio fino a `MAX_RIAVVII`, sincronizzazione documenti con versionamento monotono `lsp_version` e debounce), l'Outline, la fusione delle diagnostiche live/build, Go to Definition e il motore di completamento ibrido (dizionari `.tcwl` locali immediati + merge/ranking a 4 fasce con candidati LSP e telemetria `scores.tcwl`). Invarianti: i buffer senza nome usano un file temporaneo dedicato (`percorso_senza_titolo()`) affinché l'LSP funzioni fin da subito; risposte LSP con `req_id` superato o fuori token vengono scartate (invariante I5).
- **Funzioni chiave:**
  - `pub(crate) fn percorso_senza_titolo() -> PathBuf`: restituisce `<temp>/telchar_senza_titolo/senza_titolo.tex`.
  - `pub(crate) fn avvia_lsp() -> (Option<LspClient>, Task<Message>)`: avvia `texlab` e collega lo stream `LspEvent`.
  - `pub(crate) fn update_lsp(&mut self, messaggio: LspEventMsg) -> Task<Message>`: elabora eventi LSP, scadenza debounce `didChange` e salvataggio differito `scores.tcwl`.
  - `pub(crate) fn lsp_apri_documento(&mut self, path: PathBuf, testo: String)`, `lsp_chiudi_path(&mut self, path: &Path)`, `lsp_sincronizza_attiva(&mut self)`, `lsp_invia_testo(&mut self, path: &Path, testo: String)`, `lsp_flush(&mut self)`, `lsp_dopo_salvataggio(&mut self, path: &Path)`: gestiscono l'intero ciclo di sincronizzazione `DidOpen`/`DidChange`/`DidSave`/`DidClose`.
  - `pub(crate) fn ricalcola_diagnostiche(&mut self)`: fonde `build_diagnostics` e `lsp_diagnostics` tramite `telchar_core::merge_diagnostics`.
  - `pub(crate) fn vai_a_definizione(&mut self) -> Task<Message>`: esegue `lsp_flush()` e invia `LspRequest::Definition`.
  - `pub(crate) fn richiedi_completamento(&mut self, esplicito: bool)`, `completamento_dopo_azione(&mut self, inserito: Option<char>)`, `completamento_sposta(&mut self, delta: i32)`, `completamento_seleziona(&mut self, posizione: usize) -> Task<Message>`, `completamento_accetta(&mut self) -> Task<Message>`: governano apertura, aggiornamento, navigazione e applicazione dei suggerimenti nell'editor.
- **Input / Output e impatto:** riceve `LspEventMsg`; muta `lsp`, `lsp_doc`, `lsp_aperti`, `lsp_diagnostics`, `diagnostics`, `outline`, `completamento`, `cwl` e `contenuto`. Chiama `telchar_syntax`, `telchar_core::cwl`, `crate::editor::completamento`, `editor.rs` (`vai_a_riga`, `segui_cursore`) e `schede.rs` (`vai_a_sorgente`).

## `pdf.rs`
- **Contenuto e dati:** costanti `DURATA_OVERLAY_MS: u64 = 2500`, `BUFFER_PAGINE: usize = 1`; utilizza `MenuPdf`, `PdfEventMsg`, `PdfScroll`, `BuildArtifacts`, `PdfLocation`, `PageLayout`, `PdfEvent`, `PdfOverlay`, `PdfRequest`, `PdfWorker`.
- **Responsabilità e invarianti:** governa il worker `pdfium`, il caricamento in RAM dei PDF, la virtualizzazione del rendering (richiedendo solo le pagine nel viewport + `BUFFER_PAGINE` ed espellendo le altre da `pagine_pdf`), zoom, navigazione e SyncTeX forward/inverse. Invarianti: l'intero PDF viene letto in RAM prima dell'invio al worker (I1); risultati di rendering con `generation != self.pdf_generation` o `zoom_milli != self.zoom_milli` vengono scartati (I5).
- **Funzioni chiave:**
  - `pub(crate) fn cartella_dialogo(radice: Option<&Path>, file: Option<&Path>) -> Option<PathBuf>` e `pub(crate) fn punto_su_pagina(layout: &PageLayout, punto: Point) -> bool`: helper puri per dialogo file e hit-test del menu contestuale.
  - `pub(crate) fn avvia_worker_pdf() -> (Option<PdfWorker>, Task<Message>, Option<String>)`: inizializza il thread/processo `PdfWorker`.
  - `pub(crate) fn update_pdf(&mut self, messaggio: PdfEventMsg) -> Task<Message>`: gestisce eventi del worker, scroll, zoom, menu contestuale, esiti SyncTeX e timeout dell'overlay.
  - `pub(crate) fn carica_pdf(&mut self, artifacts: BuildArtifacts) -> Task<Message>` e `pub(crate) fn azzera_pdf(&mut self)`: avviano il caricamento incrementando `pdf_generation` o resettano lo stato PDF.
  - `pub(crate) fn solicita_visibili(&mut self)`: calcola `layout.buffered_range`, invia `PdfRequest::Render` e pulisce la cache raster.
  - `pub(crate) fn pagina_precedente(&mut self) -> Task<Message>`, `pagina_successiva(&mut self) -> Task<Message>`, `zoom_in(&mut self) -> Task<Message>`, `zoom_out(&mut self) -> Task<Message>`: gestiscono navigazione e zoom preservando la posizione relativa.
  - `pub(crate) fn forward_search(&mut self) -> Task<Message>`: esegue SyncTeX sorgente -> PDF ed evidenzia la destinazione con `PdfOverlay` temporizzato.
- **Input / Output e impatto:** riceve `PdfEventMsg`; muta `pdf_generation`, `pdf_artifacts`, `pdf_hash`, `pdf_layout`, `pagine_pdf`, `pagine_richieste`, `pdf_scroll`, `overlay` e `pagina_corrente`. Chiama `telchar_pdf`, `telchar_synctex`, `editor.rs` (`posizione_cursore`) e `schede.rs` (`vai_a_sorgente`).

## `ricerca.rs`
- **Contenuto e dati:** costante `MAX_MOVIMENTI: usize = 1_000_000`; utilizza `Corrispondenza` da `crate::editor::ricerca`.
- **Responsabilità e invarianti:** implementa ricerca e sostituzione case-sensitive sul buffer attivo collegando la logica pura di `editor::ricerca` a `text_editor::Content`. Invariante: la selezione delle corrispondenze converte gli offset byte in conteggi `chars()` per supportare UTF-8 multi-byte e muove il cursore tramite `Action::Move`/`Action::Select` mantenendo coerente l'albero sintattico.
- **Funzioni chiave:**
  - `pub(crate) fn apri_ricerca(&mut self, sostituisci: bool) -> Task<Message>` e `pub(crate) fn chiudi_ricerca(&mut self) -> Task<Message>`: gestiscono visibilità e focus della barra di ricerca, precompilando la query con l'eventuale selezione su singola riga.
  - `pub(crate) fn ricerca_aggiorna(&mut self)` e `pub(crate) fn ricerca_query(&mut self, query: String) -> Task<Message>`: aggiornano il conteggio `ricerca.totale`.
  - `pub(crate) fn cerca(&mut self, avanti: bool) -> Task<Message>`: individua e seleziona l'occorrenza successiva/precedente con wrap-around e scorre l'editor.
  - `pub(crate) fn sostituisci_corrente(&mut self) -> Task<Message>` e `pub(crate) fn sostituisci_tutto(&mut self) -> Task<Message>`: applicano la sostituzione singola (con aggiornamento sintattico incrementale) o globale (ricostruendo `Content` e l'intero albero sintattico).
- **Input / Output e impatto:** invocato da `editor.rs` e dalle scorciatoie tastiera; muta `self.ricerca`, `self.contenuto`, `self.syntax` e `self.modificato`. Chiama `crate::editor::ricerca`, `crate::editor::sintassi`, `editor.rs` (`segui_cursore`) e `lsp.rs` (`lsp_programma_debounce`).

## `schede.rs`
- **Contenuto e dati:** utilizza `Scheda`, `Conflitto`, `Project`, `SourceLocation`, `BuildArtifacts`, `risolvi_radice`, `normalize_path`.
- **Responsabilità e invarianti:** gestisce il modello multi-tab a zero-copy e il ciclo di vita del progetto (`Project`). Invariante architetturale fondamentale: il buffer attivo risiede sempre nei campi diretti di `Telchar` (`contenuto`, `syntax`, `modificato`, `file_corrente`), mentre le schede inattive sono parcheggiate in `self.schede[i]`; il cambio scheda avviene tramite `std::mem::swap` evitando qualsiasi clonazione del testo. La chiusura di una scheda modificata richiede doppia conferma (`chiusura_pendente`) senza dialoghi modali.
- **Funzioni chiave:**
  - `pub(crate) fn percorso_scheda(&self, i: usize) -> Option<&Path>`, `scheda_modificata(&self, i: usize) -> bool`, `etichetta_scheda(&self, i: usize) -> (String, bool)`, `indice_scheda(&self, path: &Path) -> Option<usize>`, `altre_schede_modificate(&self) -> Vec<(PathBuf, String)>`, `conflitto_attivo(&self) -> Option<&Conflitto>`: interrogazioni sullo stato delle schede live e parcheggiate.
  - `pub(crate) fn attiva_scheda(&mut self, i: usize) -> Task<Message>`: esegue `lsp_flush()`, scambia i campi live con `schede[i]`, sincronizza il nuovo documento LSP e ripristina `scroll_y`.
  - `pub(crate) fn chiudi_scheda(&mut self, i: usize) -> Task<Message>`: chiude la scheda gestendo la doppia conferma, la pulizia LSP/conflitti e il reset a documento nuovo se era l'ultima scheda.
  - `pub(crate) fn imposta_progetto(&mut self, radice: PathBuf) -> Task<Message>` e `pub(crate) fn scansiona_progetto(&self) -> Task<Message>`: impostano `self.progetto`, avviano la scansione dei sorgenti e leggono `telchar.toml`.
  - `pub(crate) fn apri_file_progetto(&mut self, path: PathBuf) -> Task<Message>`, `apri_in_scheda(&mut self, path: PathBuf, testo: String) -> Task<Message>`, `vai_a_sorgente(&mut self, posizione: SourceLocation) -> Task<Message>`: gestiscono apertura file, cambio progetto (bloccato se ci sono modifiche non salvate) e salto a riga sorgente.
- **Input / Output e impatto:** chiamato da `io.rs`, `lsp.rs`, `pdf.rs`, `build.rs` e UI tab; muta `schede`, `scheda_attiva`, `progetto`, `elenco_progetto` e tutti i campi live dell'editor. Chiama `lsp.rs`, `pdf.rs`, `editor.rs`, `io.rs` e `settings_io`.

## `terminale.rs`
- **Contenuto e dati:** costante `MAX_CARATTERI_TERMINALE: usize = 200_000`; utilizza `TerminaleEvent`, `TerminaleMessage`.
- **Responsabilità e invarianti:** gestisce il sottoprocesso shell persistente (`SHELL` su Unix, `COMSPEC` su Windows) nel pannello inferiore, sanitizzando l'output da sequenze ANSI (CSI, OSC, escape C0) e decodificando UTF-8 anche su chunk spezzati. Invarianti: l'area output è read-only (invariante I7, bloccando `Action::Edit(_)` in `TerminaleMessage::Action`); il contatore `self.terminale.generazione` isola gli eventi asincroni impedendo a processi terminati o riavviati di inquinare il buffer della nuova sessione; il buffer è troncato a `MAX_CARATTERI_TERMINALE` allineandosi ai confini di riga/UTF-8.
- **Funzioni chiave:**
  - `pub(crate) fn pulisci_ansi(input: &str) -> String`: rimuove sequenze escape ANSI e caratteri di controllo preservando `\n`, `\t` e UTF-8 (riutilizzata anche da `build.rs`).
  - `pub(crate) fn avvia_terminale(&mut self) -> Task<Message>`: arresta l'eventuale istanza precedente, spawna la shell in `self.cartella_base()` e collega lo stream `TerminaleEvent`.
  - `pub(crate) fn termina_terminale(&mut self)`, `riavvia_terminale(&mut self) -> Task<Message>`, `pulisci_terminale(&mut self)`: controllano il ciclo di vita e il buffer della shell.
  - `pub(crate) fn update_terminale(&mut self, messaggio: TerminaleMessage) -> Task<Message>`: gestisce azioni read-only sul buffer, invio comandi su `stdin_tx` (avviando la shell se inattiva) ed eventi `Output`/`Terminato`/`Errore` filtrati per `generazione`.
- **Input / Output e impatto:** riceve `TerminaleMessage`; muta `self.terminale` (`attivo`, `generazione`, `buffer`, `contenuto`, `input`, `stdin_tx`, `kill_tx`). Usa `lsp.rs::cartella_base` per la directory di lavoro iniziale ed espone `pulisci_ansi` a `build.rs`.
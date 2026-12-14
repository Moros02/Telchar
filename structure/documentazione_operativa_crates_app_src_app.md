La cartella `crates/app/src/app` costituisce il nucleo applicativo di Telchar secondo l'architettura Elm/Iced (`Model-Update-Subscription`). Definisce lo stato globale centralizzato (`Telchar` in `mod.rs`), la gerarchia dei messaggi di dominio (`Message` in `message.rs`), la macchina a stati finiti per la coalescenza delle compilazioni (`BuildScheduler` in `scheduler.rs`) e delega le transizioni di stato ai sottomoduli in `update/`. Il flusso operativo converte eventi UI, scorciatoie tastiera, file watcher e stream asincroni (LSP, build, PDF, shell) in varianti di `Message`, instradate da `Telchar::update` verso i rispettivi handler che mutano lo stato e restituiscono `Task<Message>`.

## `mod.rs`

*(allegato come `mod_2.rs`)*

- **Contenuto e dati:**
  - Costanti: `ALTEZZA_VISTA_INIZIALE: f32 = 1600.0`, `MAX_CARATTERI_LOG_BUILD: usize = 300_000`.
  - Struct principali:
    - `Telchar`: stato radice dell'applicazione suddiviso in aree logiche: documento/schede (`schede: Vec<Scheda>`, `scheda_attiva: usize`, `chiusura_pendente: Option<usize>`, `template`, `file_corrente`, `contenuto`, `syntax`, `cwl`, `log_content`, `ultimo_output`, `diagnostics`, `build_diagnostics`, `stato`, `modificato`, `editor_viewport`, `riga_pendente`, `editor_cursor`, `menu_editor`, `menu_opzioni`, `menu_temi_aperto`, `menu_visualizza`, `avviso_sovrascrittura_tema`, `finestra_compilazione`, `ricerca`), progetto/FS (`progetto`, `elenco_progetto`, `registro_fs`, `fs_token`, `fs_debounce`, `conflitti`, `config_globale`, `impostazioni`), LSP (`lsp`, `lsp_stato`, `lsp_doc`, `lsp_aperti`, `lsp_version`, `lsp_sporco`, `lsp_edit_token`, `lsp_next_req`, `lsp_req_simboli`, `lsp_req_completamento`, `lsp_req_definizione`, `lsp_riavvii`, `lsp_diagnostics`, `outline`, `mostra_outline`, `pannello`, `completamento`, `completamento_richiesta`), build/pannello inferiore (`scheduler`, `canceller`, `profilo`, `motore`, `radice_build`, `impronta_bib`, `pannello_inferiore_aperto`, `scheda_inferiore`, `build_log_buffer`, `build_streaming_attivo`, `build_log_condiviso`, `build_stdin_tx`, `build_stdin_input`, `terminale`), PDF/layout (`pdf_worker`, `pdf_generation`, `pdf_artifacts`, `pdf_pagine`, `pdf_layout`, `pdf_hash`, `pagine_pdf`, `pagine_richieste`, `zoom_milli`, `pdf_scroll`, `pdf_cursor`, `pdf_cursor_pannello`, `menu_pdf`, `overlay`, `overlay_token`, `pagina_corrente`, `total_pages`, `errore_pdf`, `layout`).
    - `Scheda`: `{ path: Option<PathBuf>, contenuto: text_editor::Content, syntax: SyntaxTree, modificato: bool, scroll_y: f32 }`.
    - `PdfScroll`: `{ x: f32, y: f32, altezza: f32 }`.
    - `MenuPdf`: `{ pannello: Point, contenuto: Point }`.
    - `AvvisoSovrascritturaTema`: `{ tema: EditorTheme, toml_normalizzato: String, convertito: bool, non_mostrare_piu: bool }`.
    - `FinestraCompilazioneState`: `{ bozza: BuildOptions, modificata: bool }`.
    - `Conflitto`: `{ path: PathBuf, testo_disco: String }`.
    - `TerminaleState`: `{ attivo: bool, contenuto: text_editor::Content, buffer: String, input: String, stdin_tx: Option<UnboundedSender<String>>, kill_tx: Option<oneshot::Sender<()>>, generazione: u64 }`.
    - `RicercaState`: `{ visibile: bool, sostituisci: bool, query: String, rimpiazzo: String, totale: usize, messaggio: Option<String> }`.
    - `CompletionState`: `{ candidati: Vec<RankedCandidate>, visibili: Vec<usize>, selezione: usize, riga: usize, da_colonna: usize, ancora: Point, lsp_candidati: Vec<CompletionCandidate>, e_comando: bool, prefisso_lsp_len: usize }`.
    - `RichiestaCompletamento`: `{ req_id: u64, riga: usize, da_colonna: usize, esplicito: bool }`.
  - Enum principali: `ServerId` (`Texlab`, `Ltex`), `PannelloLaterale` (`Outline`, `File`), `SchedaInferiore` (`Output`, `Problemi`, `Terminale`).
- **Responsabilità e invarianti:** possiede e centralizza l'intero stato dell'applicazione, gestisce l'inizializzazione dei sottosistemi (`PdfWorker`, `LspClient`, `Settings`, `CwlState`), le sottoscrizioni globali (tastiera, file watcher, drag layout) e il routing principale di `Message` e `Command`. Invarianti: `schede[scheda_attiva]` è sempre un segnaposto (`Scheda::segnaposto()`) perché il buffer attivo vive nei campi diretti di `Telchar`; `pdf_generation` e `overlay_token` invalidano risposte asincrone obsolete (invariante I5); `build_streaming_attivo` sincronizza lo streaming del log solo quando il pannello Output è visibile.
- **Funzioni chiave:**
  - `pub fn new() -> (Self, Task<Message>)`: inizializza impostazioni, template, parser Tree-sitter, CWL, worker PDF e client LSP.
  - `pub fn title(&self) -> String`: formatta il titolo finestra con nome file e indicatore `*` se `modificato`.
  - `pub fn subscription(&self) -> Subscription<Message>`: combina shortcut tastiera (`command::da_tasto`), watcher FS sul progetto attivo e listener mouse durante il trascinamento dei divisori layout.
  - `pub fn update(&mut self, message: Message) -> Task<Message>`: dispatcher principale verso `update_command`, `update_editor`, `update_io`, `update_build`, `update_pdf`, `update_lsp`, `update_terminale` e `layout.update`.
  - `pub fn id_scroll_editor() -> scrollable::Id` e `pub fn id_scroll_pdf() -> scrollable::Id`: restituiscono gli ID univoci degli scrollable principali.
  - `pub(crate) fn pulisci_ansi(input: &str) -> String` e `pub(crate) fn tronca_log_se_necessario(buffer: &mut String)`: sanitizzano sequenze escape ANSI e limitano la dimensione del buffer di build.
  - `pub(crate) fn aggiorna_stato_streaming_build(&mut self)`: aggiorna `build_streaming_attivo` e riallinea `log_content` dallo snapshot `build_log_condiviso` all'apertura della scheda Output.
  - `pub(crate) fn gestisci_tema_scelto(&mut self, path: Option<PathBuf>) -> Task<Message>`: importa/converte temi esterni gestendo eventuali conflitti di sovrascrittura.
  - `fn update_command(&mut self, comando: Command) -> Task<Message>`: esegue tutti i comandi utente (file, build, opzioni compilazione, temi, schede, ricerca, pannelli, terminale).
- **Input / Output e impatto:** riceve `Message` dal runtime Iced ed emette `Task<Message>` e `Subscription<Message>`. Chiama `crate::command`, `crate::settings_io`, `crate::dialogs`, `crate::watcher`, `crate::ui::layout` e tutti i metodi `update_*` definiti in `update/`. Qualsiasi nuovo stato UI o messaggio di dominio va registrato qui.

## `message.rs`

- **Contenuto e dati:**
  - Struct condivise: `SalvatiProgetto { pub attivo: PathBuf, pub altri: Vec<PathBuf> }`.
  - Enum di messaggi:
    - `Message`: radice (`Command(Command)`, `Editor(EditorMessage)`, `Io(IoMessage)`, `Build(BuildEventMsg)`, `Pdf(PdfEventMsg)`, `Lsp(LspEventMsg)`, `Terminale(TerminaleMessage)`, `Layout(LayoutMessage)`, `HoverMenuTemi(bool)`).
    - `EditorMessage`: `Action(text_editor::Action)`, `Scrolled(scrollable::Viewport)`, `LogAction(text_editor::Action)`, `Moved(Point)`, `RightClicked`, `ChiudiMenu`, `FindQuery(String)`, `ReplaceText(String)`.
    - `IoMessage`: `FileAperto(Result<(PathBuf, String), IoError>)`, `FileSalvato(Result<PathBuf, IoError>)`, `SalvatoPerCompilare(BuildId, Result<SalvatiProgetto, IoError>)`, `NuovoTcwlScelto(Option<PathBuf>)`, `CartellaImportScelta(Option<PathBuf>)`, `CartellaExportScelta { cartella: Option<PathBuf>, come_cwl: bool }`, `TemaScelto(Option<PathBuf>)`, `Fs(FsEvent)`, `FsDebounce(PathBuf, u64)`, `FsSorgenteLetto(PathBuf, Result<String, IoError>)`, `FsPdfLetto(PathBuf, Option<u64>)`, `ElencoProgetto(Vec<PathBuf>)`, `ConfigProgetto(Option<String>)`.
    - `BuildEventMsg`: `Evento(BuildEvent)`, `StdinInput(String)`, `InviaStdin`.
    - `LspEventMsg`: `Evento(ServerId, LspEvent)`, `DebounceScaduto(u64)`, `SalvaScores(u64)`.
    - `PdfEventMsg`: `FileLetto(Result<(u64, BuildArtifacts, Arc<[u8]>), String>)`, `PdfScelto(Option<PathBuf>)`, `Worker(PdfEvent)`, `Scrolled(scrollable::Viewport)`, `Moved(Point)`, `MovedPannello(Point)`, `RightClicked`, `VaiAlSorgente`, `ChiudiMenu`, `ForwardResult(Result<Vec<PdfLocation>, SyncTexError>)`, `InverseResult(Result<SourceLocation, SyncTexError>)`, `OverlayScaduto(u64)`.
    - `TerminaleEvent`: `Output(String)`, `Terminato(Option<i32>)`, `Errore(String)`.
    - `TerminaleMessage`: `Action(text_editor::Action)`, `InputChanged(String)`, `InviaComando`, `Evento(u64, TerminaleEvent)`.
- **Responsabilità e invarianti:** definisce il contratto tipizzato di comunicazione tra viste (`crate::ui`), task asincroni, worker esterni (`telchar_build`, `telchar_lsp`, `telchar_pdf`, `telchar_synctex`) e gestori di stato in `update/`. Tutti i tipi devono implementare `Debug` e `Clone` per compatibilità con Iced.
- **Funzioni chiave:** nessuna funzione definita; contiene esclusivamente definizioni di tipi ed enum riesportati da `mod.rs`.
- **Input / Output e impatto:** importato da `mod.rs`, tutti i file in `update/` e i componenti in `crate::ui`. L'aggiunta o modifica di una variante richiede l'aggiornamento del relativo `match` nei moduli `update/*.rs` e nei widget emittenti.

## `scheduler.rs`

- **Contenuto e dati:**
  - Struct `BuildScheduler` (campi privati: `running: Option<BuildId>`, `pending: bool`, `next_id: u64`).
  - Enum `Richiesta`: `Avvia(BuildId)`, `InCoda`.
  - Enum `Termine`: `Scartato`, `Libero`, `Riparti`.
- **Responsabilità e invarianti:** macchina a stati finiti che garantisce l'esecuzione seriale delle compilazioni (al massimo una build attiva per volta) e la coalescenza delle richieste multiple sopraggiunte durante una build in corso in un'unica esecuzione successiva (`pending`). Invarianti: gli identificativi `BuildId` sono strettamente monotoni (`next_id += 1`); gli eventi di completamento con `id` diverso da `running` vengono sempre scartati (`Termine::Scartato`); `annulla()` azzera `pending` ma mantiene `running` valorizzato finché non viene confermata la terminazione tramite `termina(id)`.
- **Funzioni chiave:**
  - `pub fn richiedi(&mut self) -> Richiesta`: avvia subito con un nuovo `BuildId` se libero, oppure imposta `pending = true` restituendo `Richiesta::InCoda`.
  - `pub fn in_corso(&self) -> Option<BuildId>`: restituisce l'ID della build attiva.
  - `pub fn e_corrente(&self, id: BuildId) -> bool`: verifica se `id` corrisponde alla build attualmente in esecuzione.
  - `pub fn annulla(&mut self) -> Option<BuildId>`: svuota la coda pendente e restituisce l'ID della build da interrompere.
  - `pub fn termina(&mut self, id: BuildId) -> Termine`: chiude la build corrente; se `pending` era attivo restituisce `Termine::Riparti`, altrimenti `Termine::Libero`.
- **Input / Output e impatto:** posseduto da `Telchar::scheduler` e pilotato esclusivamente da `update/build.rs`. Non dipende da stato UI; modifiche alle transizioni di `Richiesta` o `Termine` impattano direttamente `avvia_build`, `annulla_build`, `build_finita` e `build_annullata` in `update/build.rs`.
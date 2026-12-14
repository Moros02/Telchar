La cartella `crates/pdf` implementa il motore di caricamento e rasterizzazione PDF basato su `pdfium-render`, isolato dalla GUI e operante esclusivamente su buffer in memoria (invariante I1). Il file `Cargo.toml` risiede nella radice `crates/pdf`, mentre tutti i sorgenti Rust si trovano nella sottocartella `crates/pdf/src/`. Il flusso interno parte dall'API pubblica in `lib.rs` (che definisce i messaggi `PdfRequest`/`PdfEvent` e i tipi geometrici di base), passa al thread OS dedicato gestito da `worker.rs` che lega dinamicamente `pdfium` tramite `render.rs`, mantiene una cache LRU in `cache.rs` indicizzata con chiavi intere, ed espone in `units.rs` le conversioni metriche `pt <-> px` e la geometria dello scorrimento continuo condivisa con la UI.

## `Cargo.toml`

*(posizionato nella radice `crates/pdf/Cargo.toml`; tutti i file successivi risiedono in `crates/pdf/src/`)*

* **Contenuto e dati:**

  * `[package]`: `name = "telchar-pdf"`, `version.workspace = true`, `edition.workspace = true`.

  * `[dependencies]`: `telchar-core = { path = "../core" }`, `tokio = { workspace = true, features = ["sync"] }`, `pdfium-render = "0.8"`.

* **Responsabilità e invarianti:** definisce il manifesto del crate `telchar-pdf` imponendo l'isolamento da `iced` e dagli altri crate di backend; utilizza `tokio` esclusivamente per il canale asincrono `tokio::sync::mpsc` verso l'applicazione, delegando il caricamento dinamico di `pdfium` a runtime a `pdfium-render`.

* **Funzioni chiave:** manifesto dichiarativo Cargo (nessuna funzione Rust).

* **Input / Output e impatto:** governa la compilazione della libreria `telchar-pdf` consumata dal crate principale `telchar`; aggiornamenti alla versione di `pdfium-render` impattano direttamente i binding in `render.rs` e `worker.rs`.

## `lib.rs`

*(allegato come `lib_4.rs`)*

* **Contenuto e dati:**

  * Re-export pubblici: `pub use cache::{PageCache, PageKey};`, `pub use render::PdfPageData;`, `pub use worker::PdfWorker;`.

  * `pub type EventReceiver = tokio::sync::mpsc::Receiver<PdfEvent>;`.

  * `pub struct PageSize { pub width_pt: f32, pub height_pt: f32 }`.

  * `pub struct PdfInfo { pub pages: Vec<PageSize> }` (con `pub fn page_count(&self) -> usize`).

  * `#[non_exhaustive] pub enum PdfRequest`: `Load { generation: u64, bytes: Arc<[u8]> }`, `Render { generation: u64, page: usize, zoom_milli: u32 }`.

  * `#[non_exhaustive] pub enum PdfEvent`: `Loaded { generation: u64, info: PdfInfo }`, `Rendered { generation: u64, page: usize, zoom_milli: u32, data: PdfPageData }`, `Failed { generation: u64, message: String }`.

  * `pub struct PdfOverlay { pub rect: PdfLocation, pub expires_ms: Option<u64> }`.

* **Responsabilità e invarianti:** espone il contratto pubblico del crate verso l'applicazione (`crates/app`). Invariante I1: il documento viene trasferito esclusivamente come `Arc<[u8]>` in RAM senza percorsi su disco; lo zoom è rappresentato come intero in millesimi (`zoom_milli: u32`, es. `1000` = 100%) per evitare confronti su `f32` e permettere chiavi hash deterministe; il campo `generation: u64` identifica univocamente ogni compilazione PDF per scartare risposte obsolete.

* **Funzioni chiave:**

  * `impl PdfInfo { pub fn page_count(&self) -> usize }`: restituisce il numero totale di pagine del documento caricato.

* **Input / Output e impatto:** definisce i tipi scambiati sui canali tra `crates/app` e `worker.rs`; modifiche alle varianti di `PdfRequest` o `PdfEvent` richiedono aggiornamenti in `worker.rs` e nel loop messaggi della GUI.

## `worker.rs`

* **Contenuto e dati:**

  * `const CAPACITA_EVENTI: usize = 64;`.

  * `pub struct PdfWorker { tx: mpsc::Sender<PdfRequest> }`.

* **Responsabilità e invarianti:** avvia e gestisce un unico thread OS dedicato (`"telchar-pdfium"`) che possiede in via esclusiva l'istanza `Pdfium`, il `PdfDocument<'_>` corrente, `generazione_corrente: u64` e la `PageCache<PdfPageData>`. Invarianti: `collega_pdfium()` viene eseguita una sola volta all'avvio del thread bloccando `PdfWorker::spawn()` tramite canale `oneshot`-like (`init_rx`) per riportare subito eventuali errori di libreria mancante; il documento è caricato tramite `load_pdf_from_byte_vec` per non bloccare mai file su disco (I1); ad ogni ciclo di `esegui`, svuota la coda in un lotto (`rx.try_iter()`) e scarta i `Render` non appartenenti a `generazione_corrente` o non allineati all'ultimo `zoom_milli` presente nel lotto.

* **Funzioni chiave:**

  * `impl PdfWorker { pub fn spawn() -> Result<(PdfWorker, tokio_mpsc::Receiver<PdfEvent>), String>; pub fn send(&self, req: PdfRequest); }`: istanzia il thread dedicato, attende il binding di `pdfium` e restituisce l'handle di invio richieste e il ricevitore asincrono degli eventi.

  * `fn esegui(pdfium: &Pdfium, rx: mpsc::Receiver<PdfRequest>, tx: tokio_mpsc::Sender<PdfEvent>)`: loop principale del worker che elabora in lotto `PdfRequest::Load` e `PdfRequest::Render` consultando e popolando `PageCache`.

* **Input / Output e impatto:** riceve `PdfRequest` da `crates/app` su `std::sync::mpsc` ed emette `PdfEvent` su `tokio::sync::mpsc` (`blocking_send`); orchestra `render.rs` e `cache.rs`.

## `render.rs`

* **Contenuto e dati:**

  * `pub struct PdfPageData { pub width: u32, pub height: u32, pub pixels: Arc<[u8]> }` (con implementazione manuale di `fmt::Debug` che omette il dump dei byte pixel).

* **Responsabilità e invarianti:** incapsula le chiamate dirette a `pdfium-render` per il caricamento della libreria dinamica, l'ispezione delle dimensioni delle pagine e la rasterizzazione RGBA. Invarianti: `collega_pdfium()` cerca la libreria dinamica prima nella cartella dell'eseguibile Telchar (invariante I10), poi in `./`, infine tra le librerie di sistema; la larghezza di rasterizzazione in pixel (`larghezza_render_px`) deve coincidere esattamente con `units::page_size_px` per garantire allineamento 1:1 tra bitmap e layout UI; nessun accesso a file PDF su disco (I1).

* **Funzioni chiave:**

  * `pub fn larghezza_render_px(size: PageSize, zoom_milli: u32) -> i32`: calcola la larghezza target in pixel a `DPI_BASE`.

  * `pub fn collega_pdfium() -> Result<Pdfium, String>`: risolve e lega la libreria dinamica `pdfium` a runtime.

  * `pub fn page_sizes(documento: &PdfDocument<'_>) -> Result<Vec<PageSize>, String>`: estrae le dimensioni in punti tipografici (`width_pt`, `height_pt`) di tutte le pagine, fallendo se il documento ha 0 pagine.

  * `pub fn render_page(documento: &PdfDocument<'_>, page: usize, zoom_milli: u32) -> Result<PdfPageData, String>`: rasterizza la pagina `page` (0-based) in buffer RGBA condiviso tramite `Arc<[u8]>`.

* **Input / Output e impatto:** chiamato esclusivamente da `worker.rs`, utilizza `units::page_size_px` e `units::DPI_BASE`; produce `PdfPageData` e `Vec<PageSize>` consumati da `worker.rs` e dalla GUI.

## `cache.rs`

* **Contenuto e dati:**

  * `pub const CAPACITA_PREDEFINITA: usize = 8;`.

  * `pub struct PageKey { pub generation: u64, pub page: usize, pub zoom_milli: u32 }`.

  * `pub struct PageCache<V> { capacity: usize, map: HashMap<PageKey, V>, order: VecDeque<PageKey> }`.

* **Responsabilità e invarianti:** fornisce una cache LRU generica in memoria per le pagine rasterizzate, posseduta esclusivamente dal thread `worker.rs`. Invarianti: l'indicizzazione usa esclusivamente chiavi intere (`generation`, `page`, `zoom_milli`) evitando qualsiasi hash o confronto su `f32`; la capacità minima è sempre almeno `1` (`capacity.max(1)`); `order` mantiene le chiavi ordinate dalla meno recente in testa (`pop_front`) alla più recente in coda (`push_back`), restando sempre sincronizzata con `map`.

* **Funzioni chiave:**

  * `impl<V: Clone> PageCache<V>`: `pub fn new(capacity: usize) -> Self`, `pub fn get(&mut self, key: &PageKey) -> Option<V>`, `pub fn insert(&mut self, key: PageKey, value: V)`, `pub fn clear(&mut self)`, `pub fn contains(&self, key: &PageKey) -> bool`, `pub fn len(&self) -> usize`, `pub fn is_empty(&self) -> bool`.

* **Input / Output e impatto:** istanziata e mutata in `worker.rs` per memorizzare `PdfPageData` (il cui clone è $O(1)$ grazie ad `Arc<[u8]>`).

## `units.rs`

* **Contenuto e dati:**

  * Costanti metriche e zoom: `pub const DPI_BASE: f32 = 96.0;`, `pub const PUNTI_PER_POLLICE: f32 = 72.0;`, `pub const ZOOM_MILLI_100: u32 = 1000;`, `pub const ZOOM_MILLI_MIN: u32 = 500;`, `pub const ZOOM_MILLI_MAX: u32 = 3000;`, `pub const ZOOM_MILLI_PASSO: u32 = 250;`.

  * Costanti layout: `pub const MARGINE_PX: f32 = 8.0;`, `pub const SPAZIO_PAGINE_PX: f32 = 8.0;`.

  * `pub struct PageHit { pub page: usize, pub x_px: f32, pub y_px: f32 }`.

  * `pub struct PageLayout { zoom_milli: u32, dimensioni: Vec<(f32, f32)>, cime: Vec<f32>, larghezza_max: f32, altezza_totale: f32 }`.

* **Responsabilità e invarianti:** modulo puro che definisce le conversioni metriche tra punti tipografici (`pt`), pixel schermo (`px`) e fattori di zoom, la conversione dell'asse verticale tra sistema UI/SyncTeX (origine in alto a sinistra) e sistema nativo PDF (origine in basso a sinistra), e la geometria della pila verticale di pagine nello scrollable continuo. Invariante: `page_size_px` arrotonda le dimensioni ad almeno `1.0` px ed è l'unica fonte di verità condivisa tra rasterizzazione (`render.rs`) e impaginazione UI (`PageLayout`).

* **Funzioni chiave:**

  * Conversioni scalari e zoom: `pub fn zoom_to_milli(zoom: f32) -> u32`, `pub fn zoom_in(zoom_milli: u32) -> u32`, `pub fn zoom_out(zoom_milli: u32) -> u32`, `pub fn px_per_pt(zoom_milli: u32, dpi: f32) -> f32`, `pub fn pt_to_px(pt: f32, zoom_milli: u32, dpi: f32) -> f32`, `pub fn px_to_pt(px: f32, zoom_milli: u32, dpi: f32) -> f32`, `pub fn page_size_px(size: PageSize, zoom_milli: u32, dpi: f32) -> (f32, f32)`.

  * Conversioni origine Y: `pub fn ui_y_to_pdf_y(y_top_pt: f32, page_height_pt: f32) -> f32`, `pub fn pdf_y_to_ui_y(y_pdf_pt: f32, page_height_pt: f32) -> f32`.

  * `impl PageLayout`: `pub fn new(pages: &[PageSize], zoom_milli: u32) -> Self`, `pub fn page_at_offset(&self, y: f32) -> Option<usize>`, `pub fn visible_range(&self, offset_y: f32, view_h: f32) -> Range<usize>`, `pub fn buffered_range(&self, offset_y: f32, view_h: f32, buffer: usize) -> Range<usize>`, `pub fn hit_test(&self, x: f32, y: f32) -> Option<PageHit>`, `pub fn scroll_offset_for(&self, page: usize, y_px: f32, view_h: f32) -> Option<f32>` (oltre agli accessor geometrici `total_height`, `total_width`, `max_scroll`, `page_size_px`, `page_top`, `page_left`).

* **Input / Output e impatto:** usato internamente da `render.rs` e direttamente da `crates/app` per gestire zoom, virtualizzazione delle pagine visibili/bufferizzate, hit-test del click per SyncTeX inverso e posizionamento degli overlay per SyncTeX diretto.
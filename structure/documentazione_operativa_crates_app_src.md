La cartella `crates/app/src` costituisce il punto di ingresso binario e l'infrastruttura applicativa di `Telchar`, orchestrando il ciclo Elm di `iced` e collegando la logica pura di dominio (`telchar_core`) ai sottosistemi `app`, `editor` e `ui`. `main.rs` avvia l'applicazione collegando stato (`Telchar`), vista (`ui::view`) e sottoscrizioni (`watcher.rs`), mentre `command.rs` definisce l'alfabeto univoco di azioni utente e scorciatoie da tastiera. I moduli `io.rs`, `dialogs.rs`, `settings_io.rs` e `fs_logic.rs` isolano rispettivamente l'I/O asincrono su disco, i dialoghi nativi OS, la persistenza atomica di `telchar.toml`/temi e la logica pura di rilevamento conflitti esterni.

## `main.rs`
- **Contenuto e dati:** configurazione binario (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`), dichiarazione dei moduli radice (`app`, `command`, `dialogs`, `editor`, `fs_logic`, `io`, `settings_io`, `ui`, `watcher`).
- **Responsabilità e invarianti:** avvia il runtime grafico `iced::application` fissando `Theme::Dark` e installa prima dell'avvio un panic hook globale (`installa_crash_log`) che appende stacktrace in `<temp>/telchar-crash.log` (essenziale nelle build release Windows prive di console).
- **Funzioni chiave:**
  - `pub fn main() -> iced::Result`: inizializza il crash log e avvia `iced::application(Telchar::title, Telchar::update, ui::view)` con `Telchar::subscription` e `Telchar::new`.
  - `fn installa_crash_log()`: registra il panic hook con `std::backtrace::Backtrace::force_capture()`.
- **Input / Output e impatto:** dipende da `app::Telchar` e `ui::view`; scrive su `<temp>/telchar-crash.log` in caso di panic.

## `command.rs`
- **Contenuto e dati:**
  - Enum pubblici `Copy`: `MetaCommandField` (`CompilaEVisualizza`, `CompilatorePredefinito`, `VisualizzatorePredefinito`, `VisualizzatorePdf`, `Bibliografia`, `Indice`, `Glossario`, `CatenaPs`), `BuildFlagField` (`ControllaBibliografia`, `MostraMessaggiAvvio`, `RiusaIstanzaVisualizzatore`, `SostituisciVariabiliAmbiente`, `MostraLogSuErrore`, `InterpretaCommentiMagici`, `ModalitaInterattivaBuild`), `AdditionalPathField` (`FileRegistro`, `FilePdf`, `ComandiPath`).
  - Enum pubblico `#[non_exhaustive] Command`: catalogo completo delle azioni utente (file/schede, build, PDF/SyncTeX, LSP/completamento, dizionari `.tcwl`/`.cwl`, temi, opzioni di compilazione, ricerca/sostituzione, conflitti esterni, pannello inferiore e terminale).
  - Struct pubblica `Shortcut { pub key: Key, pub command: bool, pub shift: bool }`.
- **Responsabilità e invarianti:** rappresenta l'unica porta d'ingresso semantica per tutte le azioni dell'utente provenienti da scorciatoie da tastiera, toolbar, menu o pannelli UI. Invariante: quando `Shortcut.command == true`, la corrispondenza richiede `modifiers.command()` attivo e l'uguaglianza esatta di `modifiers.shift() == s.shift` per evitare collisioni tra scorciatoie (es. `Ctrl+O` vs `Ctrl+Shift+O`).
- **Funzioni chiave:**
  - `pub fn default_keybindings() -> Vec<(Shortcut, Command)>`: tabella canonica delle scorciatoie predefinite dell'applicazione.
  - `pub fn da_tasto(key: &Key, modifiers: Modifiers) -> Option<Command>`: risolve una pressione tasto in un `Command` consultando `default_keybindings()`.
- **Input / Output e impatto:** riceve `iced::keyboard::{Key, Modifiers}` e tipi di `telchar_core` (`Engine`, `SourceLocation`, `StdoutPolicy`) e `app::SchedaInferiore`. Qualsiasi nuova variante di `Command` richiede l'aggiornamento del dispatcher in `app/update/` e dei relativi trigger in `ui/`.

## `dialogs.rs`
- **Contenuto e dati:** wrapper asincroni sulle API native di selezione file/cartella di `rfd::AsyncFileDialog`.
- **Responsabilità e invarianti:** incapsula interamente la dipendenza dalla crate `rfd`, restituendo `None` in caso di annullamento da parte dell'utente. Invariante: nei dialoghi di salvataggio (`scegli_file_da_salvare`, `scegli_nuovo_tcwl`), se l'utente omette l'estensione, la funzione appende automaticamente `.tex` o `.tcwl` per compatibilità con i tool esterni (`pdflatex`, loader dizionari).
- **Funzioni chiave:**
  - `pub async fn scegli_file_da_aprire() -> Option<PathBuf>`: filtro `.tex`.
  - `pub async fn scegli_pdf(cartella_iniziale: Option<PathBuf>) -> Option<PathBuf>`: filtro `.pdf` con directory iniziale opzionale.
  - `pub async fn scegli_file_da_salvare() -> Option<PathBuf>`: dialogo salvataggio `.tex` con default `"documento.tex"`.
  - `pub async fn scegli_cartella(cartella_iniziale: Option<PathBuf>) -> Option<PathBuf>`: selezione directory per import/export preset CWL.
  - `pub async fn scegli_nuovo_tcwl(cartella_utente: PathBuf) -> Option<PathBuf>`: dialogo creazione nuovo dizionario `.tcwl` in `user_cwl`.
  - `pub async fn scegli_tema_da_importare() -> Option<PathBuf>`: selezione temi `.toml`, `.ttheme`, `.json`, `.jsonc`.
- **Input / Output e impatto:** invocato asincronamente tramite `iced::Task` da `app/update/` (gestione file, build/CWL e temi).

## `io.rs`
*(allegato come `io_2.rs`)*
- **Contenuto e dati:**
  - Enum pubblico `IoError { Annullato, Fallito(String) }` con implementazione `std::fmt::Display`.
- **Responsabilità e invarianti:** astrae la lettura e scrittura asincrona UTF-8 su file system (`tokio::fs`) distinguendo esplicitamente l'annullamento utente (`IoError::Annullato`, silenzioso in UI) dagli errori reali di I/O (`IoError::Fallito`, da notificare).
- **Funzioni chiave:**
  - `pub async fn leggi(path: &Path) -> Result<String, IoError>`: legge un file UTF-8 con `tokio::fs::read_to_string`.
  - `pub async fn scrivi(path: &Path, testo: String) -> Result<(), IoError>`: scrive una stringa su disco con `tokio::fs::write`.
- **Input / Output e impatto:** usato dai `Task` asincroni di caricamento e salvataggio in `app/update/` (apertura/salvataggio documenti e ricaricamento da conflitti esterni).

## `fs_logic.rs`
- **Contenuto e dati:**
  - Costante pubblica: `NOME_CONFIG_PROGETTO: &str = "telchar.toml"`.
  - Enum pubblici: `FsEvent { Changed(PathBuf), Removed(PathBuf) }`, `TipoFile { Sorgente, Pdf, Config }`, `Azione { Ignora, RicaricaSilenziosa, MostraBanner }`.
  - Struct pubblica `RegistroFs` (campi privati `scritti: HashMap<PathBuf, u64>`, `ignorati: HashMap<PathBuf, u64>`).
- **Responsabilità e invarianti:** contiene la logica *pura* (priva di dipendenze da `iced`, `notify` o `tokio`) di classificazione degli eventi file system e risoluzione dei conflitti disco/buffer. Invariante: il filtraggio degli eco di scrittura interna (`registra_scrittura`) e degli avvisi già scartati (`ignora`) avviene per **hash del contenuto** (`DefaultHasher`), mai tramite finestre temporali, rendendo il comportamento deterministico e indipendente dalla latenza di `notify`. Il confronto testuale (`uguali_testo`) normalizza `\r\n` e trimma `\n` finali per compensare il newline aggiunto da `text_editor::Content::text()`.
- **Funzioni chiave:**
  - `pub fn classifica(path: &Path) -> Option<TipoFile>`: filtra solo `.tex`/`.bib` (`Sorgente`), `.pdf` (`Pdf`) e `telchar.toml` (`Config`), scartando file ausiliari (`.aux`, `.log`, `.synctex.gz`).
  - `pub fn hash_bytes(b: &[u8]) -> u64`, `pub fn hash_testo(t: &str) -> u64`, `pub fn uguali_testo(a: &str, b: &str) -> bool`: primitive di hashing e confronto normalizzato.
  - `pub fn decidi(testo_disco: &str, testo_buffer: &str, buffer_modificato: bool, ultimo_scritto: Option<u64>, ignorato: Option<u64>) -> Azione`: determina l'azione sui file sorgente modificati su disco.
  - `pub fn pdf_da_ricaricare(evento: &Path, pdf_atteso: Option<&Path>, build_in_corso: bool, hash_disco: u64, hash_caricato: Option<u64>) -> bool`: decide se ricaricare il viewer PDF su evento esterno.
  - `RegistroFs::{registra_scrittura, ultimo_scritto, ignora, ignorato, dimentica}`: gestisce la memoria per percorso degli hash scritti/ignorati.
- **Input / Output e impatto:** `classifica` e `FsEvent` sono consumati da `watcher.rs`; l'intero modulo e `RegistroFs` sono posseduti e interrogati da `Telchar` in `app/`.

## `watcher.rs`
- **Contenuto e dati:** ponte reattivo tra il watcher OS `notify` e lo stream `iced::Subscription<FsEvent>`.
- **Responsabilità e invarianti:** osserva ricorsivamente la cartella di progetto convertendo gli eventi `notify::Event` in `FsEvent`. Invarianti: l'identità della `Subscription` è legata a `dir.clone()` (`Subscription::run_with_id`), così al cambio di progetto `iced` arresta automaticamente il vecchio watcher e ne avvia uno nuovo; in caso di errore di inizializzazione di `notify`, `futures_pendente()` mantiene lo stream aperto senza produrre eventi evitando riavvii in loop infinito. I rename sono mappati a `FsEvent::Changed` per supportare i salvataggi atomici degli editor esterni.
- **Funzioni chiave:**
  - `pub fn mappa_evento(kind: &EventKind, paths: &[PathBuf]) -> Vec<FsEvent>`: traduce `Create`/`Modify` in `Changed` e `Remove` in `Removed`, filtrando tramite `fs_logic::classifica`.
  - `pub fn subscription(dir: PathBuf) -> Subscription<FsEvent>`: avvia `notify::recommended_watcher` in modalità ricorsiva e inoltra gli eventi su canale `iced::stream::channel(64, ...)`.
- **Input / Output e impatto:** riceve `dir: PathBuf` da `Telchar::subscription`; delega il filtro a `fs_logic::classifica`; produce `FsEvent` gestiti da `Telchar::update`.

## `settings_io.rs`
- **Contenuto e dati:**
  - Costanti pubbliche: `TEMPLATE_FALLBACK: &str` (incluso a compile-time da `template.tex`), `NOME_CONFIG: &str = "telchar.toml"`, `DIR_TEMI: &str = "themes"`.
- **Responsabilità e invarianti:** gestisce l'I/O su disco della configurazione globale (`<cartella_config_utente>/telchar.toml`) e della cartella permanente dei temi (`<cartella_config_utente>/themes/`). Invariante: ogni scrittura su disco (`salva_tema_permanente`, `salva_tema_globale`, `salva_avviso_sovrascrittura_tema`, `salva_build_options_globale`, `salva_mostra_warning_sintassi`) utilizza `telchar_core::cwl::write_atomic` e preserva le chiavi TOML preesistenti delegando il patching alle funzioni `aggiorna_*_in_toml` di `telchar_core::settings`.
- **Funzioni chiave:**
  - `pub fn percorso_config_globale() -> PathBuf`, `pub fn cartella_temi_permanenti() -> PathBuf`, `pub fn percorso_tema_permanente(theme_id: &str) -> PathBuf`: risoluzione dei percorsi canonici nella directory di configurazione utente.
  - `pub fn carica_temi_permanenti() -> Vec<EditorTheme>` e `pub fn salva_tema_permanente(theme_id: &str, canonical_toml: &str) -> Result<PathBuf, String>`: lettura e persistenza atomica dei temi nativi `.toml`/`.ttheme`.
  - `pub fn elenca_file_configurazione_esportabili() -> Vec<(PathBuf, PathBuf)>`: raccoglie configurazione globale, dizionari (`supersede.tcwl`, `scores.tcwl`, `user_cwl/*`) e temi (`themes/*`) per l'esportazione.
  - `pub fn leggi_config_globale() -> Option<String>`, `pub async fn leggi_se_esiste(path: PathBuf) -> Option<String>`, `pub fn costruisci(...) -> (Settings, Vec<String>)`, `pub fn carica_template(s: &Settings) -> String`: caricamento stratificato delle impostazioni e del template nuovo documento.
  - `pub fn salva_tema_globale(...)`, `pub fn salva_avviso_sovrascrittura_tema(...)`, `pub fn salva_build_options_globale(...)`, `pub fn salva_mostra_warning_sintassi(...) -> Result<String, String>`: aggiornamento atomico delle singole sezioni di `telchar.toml`.
- **Input / Output e impatto:** utilizza `editor::cwl::cartella_config_utente` e le API di `telchar_core` (`Settings`, `EditorTheme`, `BuildOptions`, `write_atomic`, `slugify_theme_id`); invocato da `app/` all'avvio, al cambio progetto e al salvataggio delle preferenze utente.
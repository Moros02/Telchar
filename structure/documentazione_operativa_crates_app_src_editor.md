La cartella `crates/app/src/editor` incapsula la logica di dominio dell'editor LaTeX: evidenziazione sintattica e sincronizzazione incrementale dell'albero Tree-sitter (`sintassi.rs`), calcolo metrico per wrapping e numeri di riga (`metriche.rs`), ricerca e sostituzione pura sul testo (`ricerca.rs`), gestione dei dizionari `.tcwl`/`.cwl` e dei punteggi di frecency (`cwl.rs`), e pianificazione deterministica delle sostituzioni di autocompletamento (`completamento.rs`). I moduli espongono primitive per lo più pure e disaccoppiate dallo stato globale, consumate dai gestori `app/update/*.rs` e dai widget `ui/*.rs`.

## `mod.rs`
*(allegato come `mod_3.rs`)*
- **Contenuto e dati:** riesportazione pubblica dei cinque sottomoduli: `pub mod completamento;`, `pub mod cwl;`, `pub mod metriche;`, `pub mod ricerca;`, `pub mod sintassi;`.
- **Responsabilità e invarianti:** funge da punto di ingresso unico per il sottosistema editor senza stato proprio né logica.
- **Funzioni chiave:** nessuna funzione definita.
- **Input / Output e impatto:** importato da `app/mod.rs`, `app/update/*.rs` e `ui/*.rs`.

## `sintassi.rs`
- **Contenuto e dati:**
  - Struct pubbliche: `HighlightSpan { pub color: Color }`, `LatexHighlighter { theme: EditorTheme, current_line: usize, line_states: Vec<HighlightLineState> }`.
  - Struct privata: `LineStr<T>(T)` (adattatore zero-copy `AsRef<str>` per `Content::line`).
- **Responsabilità e invarianti:** implementa `iced::advanced::text::highlighter::Highlighter` per la colorazione riga-per-riga tramite `telchar_syntax::highlight` e mantiene allineato il `SyntaxTree` di `Telchar` (o `Scheda`) con `text_editor::Content` tramite edit incrementali `TextEdit`. Invarianti: `line_states[i]` memorizza lo stato lessicale al termine della riga `i` ed è troncato quando `change_line(line)` invalida le righe successive; ogni modifica puntuale a `Content` deve calcolare gli offset byte UTF-8 prima e dopo `perform(action)` e ripiegare su `aggiorna_albero_intero` se l'edit incrementale fallisce.
- **Funzioni chiave:**
  - `pub fn to_format(self) -> Format<Font>` su `HighlightSpan`: converte lo span nel formato richiesto da Iced.
  - `impl Highlighter for LatexHighlighter`: `new`, `update`, `change_line`, `highlight_line`, `current_line`.
  - `pub(crate) fn aggiorna_albero_intero(syntax: &mut SyntaxTree, contenuto: &text_editor::Content)`: ricostruisce l'intero CST leggendo le righe senza allocare una `String` globale.
  - `pub(crate) fn offset_cursore_byte(contenuto: &text_editor::Content) -> usize`: converte `(riga, colonna)` del cursore in offset 0-based in byte UTF-8.
  - `pub(crate) fn esegui_azione_con_sintassi(syntax: &mut SyntaxTree, contenuto: &mut text_editor::Content, action: Action)`: applica `action` sul buffer e aggiorna incrementalmente il CST via `SyntaxTree::apply_edit_and_reparse`.
- **Input / Output e impatto:** riceve `EditorTheme` e `text_editor::Action`/`Content`; chiama `crate::ui::stile::colore_token` e `telchar_syntax`. Utilizzato da `app/update/editor.rs`, `app/update/lsp.rs`, `app/update/ricerca.rs`, `app/update/fs_esterno.rs`, `app/update/schede.rs` e dalla vista dell'editor in `ui/`.

## `completamento.rs`
- **Contenuto e dati:**
  - Costanti: `COMANDI_CON_ARGOMENTO: &[&str]`, `COMANDI_UN_ARGOMENTO: &[&str]`, `COMANDI_DUE_ARGOMENTI: &[&str]`.
  - Struct pubbliche:
    - `Inserimento { pub testo: String, pub sposta_sx: usize, pub consuma_graffa: bool, pub riapri: bool }`
    - `Sostituzione { pub da_col: usize, pub cancella: usize, pub inserimento: Inserimento }`
- **Responsabilità e invarianti:** logica pura (priva di dipendenze `iced`) per l'analisi lessicale del token al cursore, il rilevamento dei trigger automatici (`\` e `{`) e il calcolo deterministico del piano di sostituzione all'accettazione di un candidato. Invarianti: tutte le colonne sono 0-based in byte UTF-8 riallineate a `is_char_boundary`; `piano_sostituzione` ignora `CompletionCandidate::replace_from` dell'LSP e sostituisce sempre `[inizio_token, colonna)` per evitare duplicazioni di `\` o prefissi; non duplica `{}` o `}` già presenti dopo il cursore.
- **Funzioni chiave:**
  - `pub fn e_carattere_token(c: char) -> bool`, `pub fn prima_del_cursore(linea: &str, col: usize) -> &str`, `pub fn inizio_token(linea: &str, col: usize) -> usize`, `pub fn prefisso_valido(prefisso: &str) -> bool`: primitive di scansione del token.
  - `pub fn trigger_dopo_graffa(prima: &str) -> bool`, `pub fn contesto_completamento_attivo(linea: &str, col: usize) -> bool`, `pub fn dentro_argomento_graffa(linea: &str, da_col: usize) -> bool`, `pub fn dentro_argomento_ambiente(linea: &str, da_col: usize) -> bool`, `pub fn dentro_solo_begin(linea: &str, da_col: usize) -> bool`, `pub fn graffa_gia_chiusa(dopo: &str) -> bool`, `pub fn backslash_doppio(linea: &str, col: usize) -> bool`: predicati di contesto sintattico locale sulla riga.
  - `pub fn prepara_inserimento(candidato: &CompletionCandidate, cursor_back_dizionario: usize, linea: &str, da_col: usize, col_cursore: usize) -> Inserimento`: costruisce il testo finale (inclusa chiusura `\end{env}` per ambienti in `\begin{...}` o segnaposto `{}`/`{}{}`).
  - `pub fn piano_sostituzione(candidato: &CompletionCandidate, cursor_back_dizionario: usize, linea: &str, da_colonna: usize, colonna: usize) -> Sostituzione`: calcola quanti caratteri cancellare con Backspace e quale `Inserimento` applicare.
- **Input / Output e impatto:** consuma `CompletionCandidate` e `CompletionCategory` da `telchar_core`; invocato esclusivamente da `app/update/lsp.rs` (`completamento_dopo_azione`, `richiedi_completamento_con_trigger`, `completamento_accetta`).

## `cwl.rs`
- **Contenuto e dati:**
  - Costanti: `DIZIONARI_BASE: &[&str] = &["latex-core", "latex-document", "latex-mathsymbols"]`, `PACCHETTI_SEMPRE_ATTIVI: &[&str] = &["amsmath", "amssymb", "amsfonts"]`.
  - Struct pubbliche:
    - `CachedTexMeta { pub mtime: Option<SystemTime>, pub root_hint: Option<PathBuf>, pub packages: Vec<String>, pub classes: Vec<String>, pub includes: Vec<String> }`
    - `CwlState { pub base_entries: Vec<DictEntry>, pub package_cache: HashMap<String, Vec<DictEntry>>, pub user_package_cache: HashMap<String, Vec<DictEntry>>, pub tex_meta_cache: HashMap<PathBuf, CachedTexMeta>, pub auto_dirs: Vec<PathBuf>, pub user_cwl_dir: PathBuf, pub supersede: Vec<String>, pub scores: ScoresConfig, pub lock_scores: bool, pub supersede_path: PathBuf, pub scores_path: PathBuf, pub save_token: u64 }`
- **Responsabilità e invarianti:** possiede e gestisce l'intero sottosistema dei dizionari `.tcwl`/`.cwl`, i file di configurazione utente `supersede.tcwl` e `scores.tcwl`, la cache `mtime`-based dei preamboli dei file `.tex`/`.sty`/`.cls` collegati nel progetto e la persistenza atomica dei pesi di frecency. Invarianti: `scores.tcwl` non viene mai modificato su disco quando `lock_scores == true`; `Drop` su `CwlState` garantisce il flush atomico su disco se `scores.is_dirty()` e `!lock_scores`; i dizionari utente in `user_package_cache` hanno precedenza su `base_entries` e `package_cache`.
- **Funzioni chiave:**
  - `pub fn elenco_pacchetti_attivi(pacchetti: &[String]) -> Vec<String>`: normalizza ed espande i pacchetti dichiarati includendo `PACCHETTI_SEMPRE_ATTIVI`.
  - `pub fn load() -> Self`: inizializza directory di configurazione, genera se mancanti `supersede.tcwl` e `scores.tcwl`, carica ricorsivamente `DIZIONARI_BASE` e i dizionari utente.
  - `pub fn ricarica_dizionari_utente(&mut self)`, `pub fn crea_tcwl_vuoto(&mut self, nome: &str) -> Result<PathBuf, std::io::Error>`, `pub fn importa_preset_utente(&mut self, origine: &Path) -> Result<usize, std::io::Error>`, `pub fn esporta_preset_utente(&self, destinazione: &Path, come_cwl: bool) -> Result<usize, std::io::Error>`: gestione CRUD e import/export dei preset utente.
  - `pub fn imposta_blocco_pesi(&mut self, bloccato: bool)` e `pub fn ricarica_se_file_utente(&mut self, path: &Path) -> bool`: sincronizzazione manuale/salvataggio file utente.
  - `pub fn raccolta_pacchetti_progetto(&mut self, file_corrente: Option<&Path>, radice_build: Option<&Path>, testo_corrente: &str, pacchetti_correnti: &[String], classi_correnti: &[String], inclusi_correnti: &[String]) -> Vec<String>`: attraversa il grafo del progetto (`% !TeX root`, `\input`, `\include`, `\usepackage`, `\documentclass`) usando `tex_meta_cache` e `SyntaxTree`.
  - `pub fn voci_attive(&mut self, pacchetti: &[String]) -> Vec<DictEntry>`: aggrega voci utente, base e di pacchetto (con caricamento lazy in `package_cache`).
  - `pub fn registra_uso(&mut self, chiave: &str) -> Option<u64>` e `pub fn salva_scores_se_corrente(&mut self, token: u64)`: registra l'uso in memoria e scrive `scores.tcwl` solo se il token di debounce è ancora corrente.
  - `pub fn tcwl_to_cwl(testo_tcwl: &str) -> String`: converte sintassi `.tcwl` in `.cwl` standard TeXstudio rimuovendo pesi `@N` e flag `env:`.
- **Input / Output e impatto:** interagisce con filesystem e `telchar_core::cwl` / `telchar_syntax::SyntaxTree`. Posseduto da `Telchar::cwl`; invocato da `app/mod.rs` (comandi CWL), `app/update/io.rs` e `app/update/lsp.rs`.

## `metriche.rs`
- **Contenuto e dati:**
  - Costanti pubbliche: `DIMENSIONE_TESTO: f32 = 16.0`, `ALTEZZA_RIGA: f32 = DIMENSIONE_TESTO * 1.3`, `LARGHEZZA_CARATTERE: f32 = DIMENSIONE_TESTO * 0.6`, `PADDING_EDITOR: f32 = 5.0`, `SPAZIO_GUTTER: f32 = 6.0`.
  - Costante privata: `PADDING_ORIZZONTALE_GUTTER: f32 = 8.0`.
- **Responsabilità e invarianti:** fornisce stime deterministiche del word-wrapping e delle coordinate geometriche (px) dell'editor, compensate per l'assenza di API di layout righe in Iced. Invariante critico: tutte le formule presuppongono `Font::MONOSPACE` a 16 px con interlinea 1.3 e tabulazione a 4 colonne; qualsiasi modifica al font o alla dimensione dell'editor in `ui/` richiede l'aggiornamento sincrono di queste costanti.
- **Funzioni chiave:**
  - `pub fn larghezza_gutter(n_righe: usize) -> f32`: larghezza in pixel del margine numeri di riga.
  - `pub fn colonne(larghezza_pannello: f32, n_righe: usize) -> usize`: numero massimo di caratteri per riga visuale nell'area utile.
  - `pub fn righe_visuali(riga: &str, colonne: usize) -> usize`: stima le righe visuali occupate da una riga logica con wrapping a parole (spezzando dopo spazi, `-`, `/`).
  - `pub fn righe_per_linea(testo: &str, n_righe: usize, colonne: usize) -> Vec<usize>`: vettore delle altezze in righe visuali per ogni riga logica.
  - `pub fn testo_gutter(righe: &[usize]) -> String`: genera la stringa formattata dei numeri di riga allineati a destra con righe vuote per le continuazioni wrapped.
- **Input / Output e impatto:** funzioni pure senza stato; utilizzate da `app/update/editor.rs` (`scorri_a_riga`, `segui_cursore`), `app/update/lsp.rs` (`ancora_popup`) e dal rendering del gutter/editor in `ui/`.

## `ricerca.rs`
*(allegato come `ricerca_2.rs`)*
- **Contenuto e dati:**
  - Struct pubblica: `Corrispondenza { pub riga: usize, pub colonna: usize, pub lunghezza: usize }` (righe 0-based, colonne e lunghezze in byte UTF-8).
- **Responsabilità e invarianti:** implementa gli algoritmi puri di ricerca e sostituzione case-sensitive su singola riga (query contenenti `\n` o `\r` sono rifiutate). Invarianti: le corrispondenze sono non sovrapposte e ordinate per documento; `prossima` e `precedente` implementano il wrap-around circolare sull'intero testo; `punto_partenza` gestisce sia selezioni dirette sia selezioni inverse per evitare di ri-selezionare il match corrente.
- **Funzioni chiave:**
  - `pub fn trova_tutte(testo: &str, q: &str) -> Vec<Corrispondenza>` e `pub fn conta(testo: &str, q: &str) -> usize`: individuano e contano tutte le occorrenze non sovrapposte.
  - `pub fn prossima(testo: &str, q: &str, da: (usize, usize)) -> Option<Corrispondenza>` e `pub fn precedente(testo: &str, q: &str, prima_di: (usize, usize)) -> Option<Corrispondenza>`: navigazione avanti/indietro con giro completo.
  - `pub fn punto_partenza(linea_cursore: &str, selezione: Option<&str>, cursore: (usize, usize), q: &str, avanti: bool) -> (usize, usize)`: calcola la coordinata di inizio ricerca saltando la selezione attiva se coincide con `q`.
  - `pub fn sostituisci_tutto(testo: &str, q: &str, r: &str) -> (String, usize)`: esegue la sostituzione globale restituendo il nuovo testo e il conteggio.
- **Input / Output e impatto:** modulo puro senza stato né dipendenze esterne; invocato esclusivamente da `app/update/ricerca.rs` che ne applica i risultati su `Telchar::contenuto` e `Telchar::ricerca`.
La cartella `crates/app/src/ui` implementa lo strato di presentazione completo dell'applicazione `Telchar` in `iced`, adottando il pattern dichiarativo Elm: legge esclusivamente riferimenti immutabili a `Telchar` ed emette messaggi tipizzati (`Message`, `Command`, `EditorMessage`, `PdfEventMsg`, `LayoutMessage`, `TerminaleMessage`). Il punto di ingresso `mod.rs` calcola la geometria adattiva tramite `layout.rs` e compone gerarchicamente toolbar (`toolbar.rs`), pannello laterale (`sidebar.rs` -> `outline.rs` / `progetto.rs`), colonna centrale (`editor.rs` + `schede.rs` + `ricerca.rs` + `completion.rs`, pannello inferiore `log_panel.rs`) e viewer PDF (`pdf_viewer.rs`), sovrapponendo eventuali menu e modali (`compilazione.rs`), tutti tematizzati centralmente da `stile.rs`.

## `mod.rs`
*(allegato come `mod_4.rs`)*
- **Contenuto e dati:**
  - Esportazioni moduli: `pub mod compilazione;`, `pub mod layout;`, `pub(crate) mod ricerca;`, `pub mod stile;`; moduli privati: `completion`, `editor`, `log_panel`, `outline`, `pdf_viewer`, `progetto`, `schede`, `sidebar`, `toolbar`.
- **Responsabilità e invarianti:** funge da compositore radice dell'intera interfaccia grafica. Calcola la dimensione utile del corpo sottraendo `ALTEZZA_INTESTAZIONE` (`80.0` px) dall'altezza della finestra, interroga `LayoutState::calcola_geometria` per ripartire lo spazio tra pannello sinistro, colonna centrale (editor + pannello inferiore) e viewer PDF, e costruisce uno `Stack` quando sono attivi overlay modali o menu a tendina. Invariante di z-order: gli overlay vengono impilati nell'ordine `base` -> `finestra_compilazione` -> `avviso_sovrascrittura_tema` -> `menu_visualizza` -> `menu_opzioni`.
- **Funzioni chiave:**
  - `pub fn view(app: &Telchar) -> Element<'_, Message>`: entry point principale della vista `iced`, reattivo al ridimensionamento tramite `responsive`.
- **Input / Output e impatto:** legge `&Telchar` (campi `layout`, `mostra_outline`, `pannello_inferiore_aperto`, `finestra_compilazione`, `avviso_sovrascrittura_tema`, `menu_visualizza`, `menu_opzioni`, `scheda_inferiore`, `impostazioni`, `cwl`, `menu_temi_aperto`). Invocato da `main.rs` / `app/mod.rs` nel ciclo di rendering di `iced`.

## `layout.rs`
- **Contenuto e dati:**
  - Costanti pubbliche: `ALTEZZA_INTESTAZIONE: f32 = 80.0`, `SPESSORE_DIVISORE: f32 = 5.0`.
  - Costanti private: `SOGLIA_DOPPIO_CLICK: Duration = Duration::from_millis(350)`, `LARGHEZZA_OUTLINE_DEFAULT: f32 = 300.0`, `RAPPORTO_EDITOR_PDF_DEFAULT: f32 = 578.0 / (578.0 + 560.0)`, `RAPPORTO_EDITOR_TERMINALE_DEFAULT: f32 = (944.0 - 294.0) / 944.0`, `MIN_OUTLINE_W: f32 = 160.0`, `MIN_EDITOR_W: f32 = 220.0`, `MIN_PDF_W: f32 = 220.0`, `MIN_EDITOR_H: f32 = 120.0`, `MIN_TERMINALE_H: f32 = 90.0`.
  - Enum pubblici:
    - `Divisore { Outline, EditorPdf, EditorTerminale }`
    - `LayoutMessage { IniziaTrascinamento { divisore: Divisore, dimensione_corpo: Size }, Muovi(Point), TerminaTrascinamento }`
  - Struct pubbliche:
    - `GeometriaLayout { pub larghezza_outline: f32, pub larghezza_editor: f32, pub larghezza_pdf: f32, pub altezza_editor: f32, pub altezza_terminale: f32 }`
    - `LayoutState { pub larghezza_outline: f32, pub rapporto_editor_pdf: f32, pub rapporto_editor_terminale: f32, pub trascinamento: Option<(Divisore, Size)>, ultimo_click: Option<(Divisore, Instant)>, trascinato: bool }`
- **Responsabilità e invarianti:** possiede e muta lo stato delle proporzioni dei pannelli e gestisce il ridimensionamento interattivo tramite trascinamento dei divisori o doppio clic (entro `350 ms` senza trascinamento) per il ripristino ai valori predefiniti. Invariante: tutte le dimensioni calcolate sono sempre finite e vincolate tramite `clamp_sicuro` alle soglie minime `MIN_*` affinché nessun pannello collassi a zero o causi panico nei layout `iced`.
- **Funzioni chiave:**
  - `pub fn calcola_geometria(&self, corpo: Size, mostra_outline: bool) -> GeometriaLayout`: risolve le dimensioni effettive in pixel di ciascun riquadro.
  - `pub fn update(&mut self, msg: LayoutMessage, mostra_outline: bool)`: aggiorna rapporti e larghezze durante il trascinamento o gestisce il doppio clic di reset.
  - `pub fn divisore_verticale<'a>(divisore: Divisore, attivo: bool, dimensione_corpo: Size) -> Element<'a, Message>` e `pub fn divisore_orizzontale<'a>(divisore: Divisore, attivo: bool, dimensione_corpo: Size) -> Element<'a, Message>`: costruiscono le barre interattive con cursore di ridimensionamento.
- **Input / Output e impatto:** riceve `LayoutMessage` dalla `Subscription` globale del mouse in `app/mod.rs` e dai click sui divisori in `ui/mod.rs`. Chiama `stile::stile_divisore`.

## `stile.rs`
- **Contenuto e dati:**
  - Costanti colore pubbliche: `SLATE_SCURO: Color` (`#34454C`), `BLU_EDITOR: Color` (`#12354E`), `GRIGIO_PDF: Color` (`#A7A7A7`), `BORDO_SEPARATORE: Color` (`#495D66`), `TESTO_CHIARO: Color`, `TESTO_ATTENUATO: Color`.
- **Responsabilità e invarianti:** centralizza la palette dell'interfaccia e tutte le funzioni di styling dei widget `iced` (`container`, `button`, `text_editor`), separando i colori fissi della cornice applicativa dai colori dinamici dell'editor pilotati da `EditorTheme`.
- **Funzioni chiave:**
  - `pub fn rgb_to_color(c: RgbColor) -> Color` e `pub fn rgba_to_color(c: RgbaColor) -> Color`: conversione tipi colore da `telchar_core` a `iced`.
  - `pub fn colore_token(tema: &EditorTheme, kind: SyntaxTokenKind) -> Color`: mappa ogni `SyntaxTokenKind` al colore definito nel tema attivo.
  - `pub fn contenitore_slate`, `pub fn contenitore_editor`, `pub fn cornice_pdf`, `pub fn area_pdf`, `pub fn stile_divisore`, `pub fn contenitore_scheda`, `pub fn banner`, `pub fn barra_ricerca`: factory di `container::Style`.
  - `pub fn stile_text_editor` e `pub fn stile_terminale`: factory di `text_editor::Style`.
  - `pub fn bottone_barra`, `pub fn bottone_voce_menu`, `pub fn bottone_scheda`: factory di `button::Style`.
- **Input / Output e impatto:** consuma `EditorTheme` (`telchar_core`) e `SyntaxTokenKind` (`telchar_syntax`); chiamato da tutti i file di `ui/` e da `editor/sintassi.rs`.

## `toolbar.rs`
- **Contenuto e dati:** funzioni pure di costruzione UI per le barre superiori, menu contestuali generici, menu a tendina classici ("Visualizza", "Opzioni" con sottomenu "Temi") e modale di conferma sovrascrittura tema.
- **Responsabilità e invarianti:** disegna la fascia superiore da `30 px` (`barra_navigazione`) con voci menu e indicatori di stato (`lsp_stato`, `stato` + `*` se modificato), la seconda fascia da `50 px` (`pulsanti_rapidi`) con azioni frequenti e selettori `pick_list` per profilo di compilazione e motore `Engine`, oltre agli overlay a tendina posizionati tramite `padding_menu`.
- **Funzioni chiave:**
  - `pub(super) fn padding_menu(p: Point) -> Padding`, `pub(super) fn strato_menu_voci(...) -> Element<'a, Message>`, `pub(super) fn strato_menu(...) -> Element<'a, Message>`: helper condivisi con `completion.rs`, `editor.rs` e `pdf_viewer.rs` per ancorare popup e menu contestuali a coordinate precise.
  - `pub fn barra_navigazione(app: &Telchar) -> Element<'_, Message>` e `pub fn pulsanti_rapidi(app: &Telchar) -> Element<'_, Message>`: barre superiori dell'applicazione.
  - `pub fn menu_visualizza_classico(...) -> Element<'static, Message>` e `pub fn menu_opzioni_classico(...) -> Element<'static, Message>`: menu a discesa della barra superiore (con gestione hover su "Temi" tramite `Message::HoverMenuTemi`).
  - `pub fn modale_sovrascrittura_tema(avviso: &AvvisoSovrascritturaTema) -> Element<'static, Message>`: dialogo modale per conflitti di `id` durante l'importazione di un tema.
- **Input / Output e impatto:** legge `&Telchar` e `&AvvisoSovrascritturaTema`; emette `Command` e `Message::HoverMenuTemi`. Invocato da `ui/mod.rs`, `ui/completion.rs`, `ui/editor.rs` e `ui/pdf_viewer.rs`.

## `editor.rs`
*(allegato come `editor_2.rs`)*
- **Contenuto e dati:** componente composito dell'area di editing centrale (barra schede, banner conflitto esterno, barra ricerca, gutter numeri di riga, `text_editor` con highlighter LaTeX, strati overlay di completamento e menu contestuale).
- **Responsabilità e invarianti:** gestisce il binding da tastiera dell'editor (`tasto_editor`) intercettando `Ctrl+Spazio` (`TriggerCompletion`), navigazione/conferma nel popup (`ArrowDown`, `ArrowUp`, `Enter`, `Tab`) ed `Escape` (chiude solo il popup se aperto lasciando il fuoco all'editor, altrimenti unfocus + `CloseContextMenu`). Invariante di layout: `schede::barra`, `schede::banner` e `ricerca::barra` sono impilati *sopra* lo `Stack` dell'area di editing affinché le coordinate di `completion::strato` e `menu_editor` restino allineate al sistema di riferimento del `mouse_area`. Gutter e `text_editor` condividono lo stesso `scrollable` (`id_scroll_editor()`) per garantire scorrimento sincrono.
- **Funzioni chiave:**
  - `pub fn view(app: &Telchar) -> Element<'_, Message>`: costruisce l'intera colonna centrale di editing.
  - `fn tasto_editor(premuto: KeyPress, completamento_aperto: bool) -> Option<Binding<Message>>`: intercetta e traduce le scorciatoie contestuali prima dei binding standard di `iced`.
- **Input / Output e impatto:** legge `&Telchar`, utilizza `metriche::*` per il calcolo del wrapping e delle righe del gutter, `LatexHighlighter` (`editor::sintassi`), `completion::strato`, `schede::{barra, banner}`, `ricerca::barra` e `toolbar::strato_menu_voci`. Emette `EditorMessage` e `Command`.

## `completion.rs`
- **Contenuto e dati:**
  - Costanti: `MAX_RIGHE: usize = 10`, `ALTEZZA_RIGA_POPUP: f32 = 24.0`, `LARGHEZZA_POPUP: f32 = 380.0`, `MAX_CARATTERI_DETTAGLIO: usize = 28`.
- **Responsabilità e invarianti:** renderizza lo strato overlay del popup di autocompletamento sopra l'editor. Invarianti: la finestra scorrevole calcolata da `finestra` contiene sempre `stato.selezione`; la posizione verticale si ribalta automaticamente sopra il cursore se il popup supera il bordo inferiore della viewport; le voci usano `mouse_area` anziché `button` per non sottrarre il fuoco al `text_editor` sottostante al clic.
- **Funzioni chiave:**
  - `pub fn finestra(totale: usize, selezione: usize) -> Range<usize>`: calcola l'intervallo visibile di al più `MAX_RIGHE` elementi centrato sulla selezione.
  - `pub fn posizione(ancora: Point, scorrimento_y: f32, altezza_vista: Option<f32>, altezza_popup: f32) -> Point`: converte l'ancora dal contenuto dello scrollable alle coordinate relative al pannello editor.
  - `pub fn strato<'a>(app: &'a Telchar, stato: &'a CompletionState) -> Element<'a, Message>`: costruisce l'elemento posizionabile nello `Stack` di `ui/editor.rs`.
- **Input / Output e impatto:** legge `CompletionState` e `app.editor_viewport`; usa `metriche::ALTEZZA_RIGA` e `toolbar::padding_menu`; emette `Command::CompletionSelect(pos)`.

## `schede.rs`
*(allegato come `schede_2.rs`)*
- **Contenuto e dati:** componenti UI per la barra orizzontale delle schede aperte e per il banner di conflitto su disco.
- **Responsabilità e invarianti:** renderizza una scheda per ciascun buffer in `app.schede` mostrando nome file, indicatore `*` se modificato e pulsante di chiusura `x`, oltre al banner giallo non bloccante quando `app.conflitto_attivo()` è `Some`.
- **Funzioni chiave:**
  - `pub fn barra(app: &Telchar) -> Element<'_, Message>`: costruisce la barra orizzontale scrollabile delle schede (`SwitchTab`, `CloseTab`).
  - `pub fn banner(conflitto: &Conflitto) -> Element<'_, Message>`: costruisce il banner di avviso modifica esterna con azioni `ReloadExternal` e `IgnoreExternal`.
- **Input / Output e impatto:** legge `&Telchar` e `&Conflitto`; chiamato da `ui/editor.rs`.

## `ricerca.rs`
*(allegato come `ricerca_3.rs`)*
- **Contenuto e dati:** barra Find & Replace sopra l'editor.
- **Responsabilità e invarianti:** espone i controlli di ricerca case-sensitive (`FindQuery`, `FindPrev`, `FindNext`, `CloseFind`) e, quando `app.ricerca.sostituisci` è `true`, la riga aggiuntiva di sostituzione (`ReplaceText`, `ReplaceOne`, `ReplaceAll`), mantenendo un ID stabile sul campo di ricerca per la gestione programmatica del focus.
- **Funzioni chiave:**
  - `pub fn id_cerca() -> text_input::Id`: restituisce l'identificativo univoco `"cerca"` per `text_input::focus` (usato da `app/update/ricerca.rs`).
  - `pub fn barra(app: &Telchar) -> Element<'_, Message>`: costruisce il pannello Find & Replace.
- **Input / Output e impatto:** legge `app.ricerca`; emette `EditorMessage::{FindQuery, ReplaceText}` e `Command::{FindPrev, FindNext, CloseFind, ReplaceOne, ReplaceAll}`. Invocato da `ui/editor.rs` e `app/update/ricerca.rs`.

## `sidebar.rs`
- **Contenuto e dati:** contenitore della barra laterale sinistra con selettore a due schede (`Outline` / `File`).
- **Responsabilità e invarianti:** commuta la vista sottostante in base a `app.pannello` (`PannelloLaterale::Outline` o `PannelloLaterale::File`).
- **Funzioni chiave:**
  - `pub fn view(app: &Telchar) -> Element<'_, Message>`: renderizza l'intestazione di commutazione (`ShowOutlinePanel`, `ShowFilesPanel`) e delega il corpo a `outline::view` o `progetto::view`.
- **Input / Output e impatto:** legge `app.pannello`; chiamato da `ui/mod.rs`.

## `outline.rs`
- **Contenuto e dati:**
  - Costante privata: `RIENTRO_PX: f32 = 12.0`.
- **Responsabilità e invarianti:** visualizza l'albero gerarchico dei simboli LaTeX (`app.outline`) appiattito tramite `telchar_core::flatten_outline`, distinguendo visivamente sezioni (`§ `), label (`# `), ambienti (`> `) e altri simboli (`- `) con indentazione proporzionale alla profondità.
- **Funzioni chiave:**
  - `pub fn view(app: &Telchar) -> Element<'_, Message>`: costruisce la lista scrollabile dei simboli; ogni voce emette `Command::GoToLine(simbolo.line)`.
- **Input / Output e impatto:** legge `app.outline`; chiamato da `ui/sidebar.rs`.

## `progetto.rs`
- **Contenuto e dati:** pannello esplorazione file del progetto aperto (`app.elenco_progetto`).
- **Responsabilità e invarianti:** elenca i file sorgente (`.tex`, `.bib`, `.sty`, `.cls`) con percorso relativo alla cartella di progetto, prefisso di stato (`* ` modificato, `> ` aperto in scheda, `  ` chiuso) e suffisso `(root)` per `app.progetto.root`.
- **Funzioni chiave:**
  - `pub fn view(app: &Telchar) -> Element<'_, Message>`: costruisce la lista cliccabile dei file; ogni voce emette `Command::OpenProjectFile(path)`.
- **Input / Output e impatto:** legge `app.elenco_progetto`, `app.progetto` e interroga `app.indice_scheda` / `app.scheda_modificata`; chiamato da `ui/sidebar.rs`.

## `pdf_viewer.rs`
- **Contenuto e dati:**
  - Costante privata: `BUFFER_PAGINE: usize = 1`.
- **Responsabilità e invarianti:** renderizza il visualizzatore PDF a scorrimento continuo virtualizzato con barra controlli (apertura, navigazione pagina, zoom), cornice esterna da `10 px`, area grigia interna, overlay giallo di evidenziazione SyncTeX (`app.overlay`) e menu contestuale `"Vai al sorgente"`. Invariante di virtualizzazione: solo le pagine nell'intervallo `layout.buffered_range(..., BUFFER_PAGINE)` istanziano widget `image` (o placeholder); le pagine fuori finestra sono sostituite da `Space` delle dimensioni esatte della pagina per preservare l'altezza totale dello scrollable senza allocare texture.
- **Funzioni chiave:**
  - `pub fn etichetta_zoom(zoom_milli: u32) -> String`: formatta `zoom_milli` in percentuale (es. `1000` -> `"100%"`).
  - `pub fn view(app: &Telchar) -> Element<'_, Message>`: costruisce l'intero pannello PDF, tracciando sia le coordinate nel contenuto (`PdfEventMsg::Moved`) sia quelle nel pannello (`PdfEventMsg::MovedPannello`) per SyncTeX inverso e posizionamento del menu contestuale.
- **Input / Output e impatto:** legge `pdf_layout`, `pagine_pdf`, `pdf_scroll`, `overlay`, `menu_pdf`, `pagina_corrente`, `total_pages`, `zoom_milli`, `errore_pdf`; utilizza `telchar_pdf::units::*` e `toolbar::strato_menu`; emette `Command` e `PdfEventMsg`. Chiamato da `ui/mod.rs`.

## `log_panel.rs`
- **Contenuto e dati:** pannello inferiore richiudibile suddiviso in tre schede (`SchedaInferiore::Output`, `SchedaInferiore::Problemi`, `SchedaInferiore::Terminale`).
- **Responsabilità e invarianti:**
  - `Output`: mostra `app.log_content` in sola lettura (azioni filtrate via `EditorMessage::LogAction`) e, quando `app.build_stdin_tx.is_some()`, espone la barra di input `stdin` per le build interattive (`BuildEventMsg::{StdinInput, InviaStdin}`).
  - `Problemi`: mostra il conteggio di errori e avvisi, il toggle `ToggleSyntaxWarnings` e la lista cliccabile delle diagnostiche unificate (`app.diagnostics`), traducendo ogni clic tramite `app.comando_per_diagnostica(d)`.
  - `Terminale`: espone i controlli di ciclo di vita della shell persistente (`ToggleTerminal`, `RestartTerminal`, `StopTerminal`, `ClearTerminal`), l'area output read-only (`TerminaleMessage::Action`) e la riga di invio comandi (`TerminaleMessage::{InputChanged, InviaComando}`).
- **Funzioni chiave:**
  - `pub fn view(app: &Telchar) -> Element<'_, Message>`: costruisce la barra delle schede inferiore e delega il corpo a `vista_output`, `vista_problemi` o `vista_terminale`.
- **Input / Output e impatto:** legge lo stato di build, diagnostiche e terminale da `&Telchar`; emette `Command`, `EditorMessage`, `BuildEventMsg` e `TerminaleMessage`. Chiamato da `ui/mod.rs`.

## `compilazione.rs`
- **Contenuto e dati:** finestra modale a schermo intero (`940 x 680 px`) per la configurazione di `BuildOptions` (`Opzioni -> Compilazione`).
- **Responsabilità e invarianti:** modifica la bozza `FinestraCompilazioneState::bozza` in isolamento rispetto alle impostazioni attive finché l'utente non conferma con "Applica" (`ApplyBuildOptions`) o "OK" (`SaveAndCloseBuildOptions`). Invariante di interazione: il contenitore interno è avvolto in un `mouse_area` senza `on_press` per assorbire i clic interni ed evitare che si propaghino allo sfondo scuro esterno che chiude la modale (`CloseBuildOptions`). Calcola in tempo reale l'anteprima espansa della catena `meta.compila_e_visualizza` tramite `telchar_core::risolvi_catena`.
- **Funzioni chiave:**
  - `pub fn view(app: &Telchar, state: &FinestraCompilazioneState) -> Element<'static, Message>`: renderizza le tre sezioni (Meta-comandi con preset, Comandi definiti dall'utente con riordino/esecuzione/impostazione come predefinito, Opzioni di compilazione e percorsi aggiuntivi) e la barra azioni inferiore.
- **Input / Output e impatto:** legge `app.file_corrente` e `&FinestraCompilazioneState`; chiama `telchar_core::risolvi_catena`; emette tutte le varianti `Command` relative alla configurazione build. Invocato da `ui/mod.rs`.
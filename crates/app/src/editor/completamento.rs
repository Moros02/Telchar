//! Logica pura del completamento (nessuna dipendenza da `iced`): dove inizia il token digitato,
//! quando aprire il popup e come sostituire il testo digitato con il candidato scelto.
//!
//! Colonne 0-based in byte nella riga (CONTRACTS.md §1). Il range di sostituzione si calcola
//! SEMPRE dalla riga corrente e dal cursore (`piano_sostituzione`): l'intervallo suggerito dal
//! server (`CompletionCandidate::replace_from`) e' solo un suggerimento e non viene usato, perche'
//! dipende dal momento della richiesta e da come ciascun server tratta il backslash (texlab parte
//! dopo il `\`, altri lo includono, altri ancora danno un intervallo vuoto sul cursore: da qui il
//! prefisso duplicato `\bebegin{}`).

use telchar_core::{CompletionCandidate, CompletionCategory};

/// Comandi dopo i quali `{` apre il completamento (ambienti, chiavi, label, file, pacchetti).
/// `\label` non c'e' di proposito: si scrive un nome nuovo, non se ne sceglie uno esistente.
pub const COMANDI_CON_ARGOMENTO: &[&str] = &[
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
    "nameref",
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
pub const COMANDI_UN_ARGOMENTO: &[&str] = &[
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
pub const COMANDI_DUE_ARGOMENTI: &[&str] = &[
    "frac",
    "dfrac",
    "tfrac",
    "binom",
    "href",
    "newcommand",
    "renewcommand",
];

// ------------------------------------------------------------------------------ token

/// Caratteri che possono comparire nel testo gia' digitato di un comando, una chiave o un percorso.
pub fn e_carattere_token(c: char) -> bool {
    c.is_alphanumeric() || "_-:.@*/+".contains(c)
}

/// `linea[..col]` con `col` riportata a un confine di carattere.
pub fn prima_del_cursore(linea: &str, col: usize) -> &str {
    let mut c = col.min(linea.len());
    while !linea.is_char_boundary(c) {
        c -= 1;
    }
    &linea[..c]
}

/// Dove inizia il token che precede il cursore (incluso l'eventuale `\`).
pub fn inizio_token(linea: &str, col: usize) -> usize {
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
pub fn prefisso_valido(prefisso: &str) -> bool {
    let senza = prefisso.strip_prefix('\\').unwrap_or(prefisso);
    senza.chars().all(e_carattere_token)
}

/// `prima` e' la riga fino al `{` escluso: apre il completamento se termina con `\cite`, `\ref`,
/// `\begin`, `\input`... (anche con argomenti opzionali `[...]` o asterisco).
pub fn trigger_dopo_graffa(prima: &str) -> bool {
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
pub fn contesto_completamento_attivo(linea: &str, col: usize) -> bool {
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

/// Testo che precede la `{` che apre l'argomento in cui si trova `da_col`: si risale su altre
/// chiavi gia' scritte di un elenco (`\cite{a, b, |`).
fn prima_della_graffa(linea: &str, da_col: usize) -> Option<&str> {
    prima_del_cursore(linea, da_col)
        .trim_end_matches(|c: char| e_carattere_token(c) || c == ',' || c == ' ')
        .strip_suffix('{')
}

/// `true` se `da_col` e' dentro `\cmd{` con `cmd` tra i comandi con argomento completabile
/// (es. `\begin{`, `\cite{`, anche dopo altre chiavi di un elenco).
pub fn dentro_argomento_graffa(linea: &str, da_col: usize) -> bool {
    prima_della_graffa(linea, da_col).is_some_and(trigger_dopo_graffa)
}

/// `true` se subito prima di `da_col` c'e' `\begin{` o `\end{`.
pub fn dentro_argomento_ambiente(linea: &str, da_col: usize) -> bool {
    match prima_del_cursore(linea, da_col).strip_suffix('{') {
        Some(senza_graffa) => {
            let p = senza_graffa.strip_suffix('*').unwrap_or(senza_graffa);
            p.ends_with("\\begin") || p.ends_with("\\end")
        }
        None => false,
    }
}

pub fn dentro_solo_begin(linea: &str, da_col: usize) -> bool {
    match prima_del_cursore(linea, da_col).strip_suffix('{') {
        Some(senza_graffa) => {
            let p = senza_graffa.strip_suffix('*').unwrap_or(senza_graffa);
            p.ends_with("\\begin")
        }
        None => false,
    }
}

/// Dopo il cursore c'e' gia' la `}` che chiude l'argomento? Si salta quanto resta del token e le
/// eventuali altre chiavi separate da virgola (`\cite{ro|, b}` e' gia' chiuso).
pub fn graffa_gia_chiusa(dopo: &str) -> bool {
    dopo.trim_start_matches(|c: char| e_carattere_token(c) || c == ',' || c == ' ')
        .starts_with('}')
}

/// Il carattere appena inserito e' un secondo backslash (`\\`, a-capo forzato)? Non apre il popup.
pub fn backslash_doppio(linea: &str, col: usize) -> bool {
    prima_del_cursore(linea, col)
        .strip_suffix('\\')
        .is_some_and(|p| p.ends_with('\\'))
}

// ------------------------------------------------------------------------------ inserimento

/// Cosa scrivere al posto del testo digitato e dove lasciare il cursore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inserimento {
    pub testo: String,
    /// Di quanti caratteri portare il cursore a sinistra dopo l'incolla.
    pub sposta_sx: usize,
    /// Cancellare la `}` gia' presente subito dopo il cursore (viene riscritta dal testo).
    pub consuma_graffa: bool,
    /// Riaprire subito il completamento (`\begin{|}` -> ambienti, `\cite{|}` -> chiavi).
    pub riapri: bool,
}

fn semplice(testo: String) -> Inserimento {
    Inserimento {
        testo,
        sposta_sx: 0,
        consuma_graffa: false,
        riapri: false,
    }
}

/// Testo finale da inserire al posto di `linea[da_col..col_cursore]`. Non duplica backslash,
/// graffe ne' prefisso: `da_col` deve essere l'inizio del token digitato (backslash incluso).
pub fn prepara_inserimento(
    candidato: &CompletionCandidate,
    cursor_back_dizionario: usize,
    linea: &str,
    da_col: usize,
    col_cursore: usize,
) -> Inserimento {
    let mut testo = candidato.insert_text.clone();
    let e_comando = candidato.category == CompletionCategory::Command;
    let dopo_cursore = linea.get(col_cursore..).unwrap_or("");

    if e_comando {
        // Il range sostituito include il backslash gia' digitato: il testo lo contiene sempre,
        // anche quando il candidato (es. dall'LSP) lo omette. Se invece `da_col` cade dopo un
        // backslash (intervallo che lo esclude) il backslash del candidato va tolto.
        let range_con_backslash = linea
            .get(da_col..)
            .is_some_and(|resto| resto.starts_with('\\'));
        let backslash_prima = prima_del_cursore(linea, da_col).ends_with('\\');
        if backslash_prima && !range_con_backslash {
            let senza = testo.strip_prefix('\\').map(str::to_string);
            if let Some(senza) = senza {
                testo = senza;
            }
        } else if !testo.starts_with('\\') {
            testo.insert(0, '\\');
        }

        // Blocco completo `\begin{env}\n\n\end{env}` (proposto digitando `\begin`).
        if testo.starts_with("\\begin{") && testo.contains("\n\\end{") {
            return Inserimento {
                testo,
                sposta_sx: cursor_back_dizionario,
                consuma_graffa: false,
                riapri: false,
            };
        }
    }

    // Dentro `\begin{...}`, `\cite{...}`: si chiude la `}` solo se manca.
    if !e_comando && dentro_argomento_graffa(linea, da_col) {
        let gia_chiusa = graffa_gia_chiusa(dopo_cursore);
        let env = candidato.insert_text.trim_end_matches('}').to_string();

        if candidato.category == CompletionCategory::Environment
            && dentro_solo_begin(linea, da_col)
        {
            let chiusura = format!("\n\n\\end{{{env}}}");
            let sposta_sx = chiusura.chars().count() - 1;
            if !gia_chiusa {
                if !testo.ends_with('}') {
                    testo.push('}');
                }
                testo.push_str(&chiusura);
                return Inserimento {
                    testo,
                    sposta_sx,
                    consuma_graffa: false,
                    riapri: false,
                };
            } else if dopo_cursore.starts_with('}') {
                // La `}` era gia' chiusa subito dopo il token (`\begin{eq|}`):
                // consumiamo la `}` esistente e scriviamo `equation}\n\n\end{equation}`.
                testo = format!("{env}}}{chiusura}");
                return Inserimento {
                    testo,
                    sposta_sx,
                    consuma_graffa: true,
                    riapri: false,
                };
            }
        }

        if !testo.ends_with('}') && !gia_chiusa {
            testo.push('}');
        }
        return semplice(testo);
    }

    // Se il dizionario `.tcwl` ha gia' generato segnaposto e `cursor_back` (es. `\frac{}{}`),
    // li si usa direttamente evitando di duplicare `{}` se presenti dopo il cursore.
    if e_comando && cursor_back_dizionario > 0 {
        if dopo_cursore.starts_with('{') {
            if let Some(prima_graffa) = testo.find('{') {
                testo.truncate(prima_graffa);
            }
            return semplice(testo);
        }
        let base = testo
            .split('{')
            .next()
            .unwrap_or(&testo)
            .trim_start_matches('\\');
        let riapri = COMANDI_CON_ARGOMENTO.contains(&base);
        return Inserimento {
            testo,
            sposta_sx: cursor_back_dizionario,
            consuma_graffa: false,
            riapri,
        };
    }

    // Ripiego per candidati LSP privi di segnaposto `.tcwl`: si aggiungono `{}` / `{}{}`.
    if e_comando && !testo.contains('{') && !dopo_cursore.starts_with('{') {
        let base = testo.trim_start_matches('\\').to_string();
        if COMANDI_DUE_ARGOMENTI.contains(&base.as_str()) {
            testo.push_str("{}{}");
            return Inserimento {
                testo,
                sposta_sx: 3,
                consuma_graffa: false,
                riapri: false,
            };
        }
        if COMANDI_UN_ARGOMENTO.contains(&base.as_str()) {
            let riapri = COMANDI_CON_ARGOMENTO.contains(&base.as_str());
            testo.push_str("{}");
            return Inserimento {
                testo,
                sposta_sx: 1,
                consuma_graffa: false,
                riapri,
            };
        }
    }

    semplice(testo)
}

/// Piano completo di sostituzione: quanti caratteri cancellare prima del cursore e cosa inserire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sostituzione {
    /// Colonna (byte) da cui parte il testo sostituito; la fine e' il cursore.
    pub da_col: usize,
    /// Caratteri (non byte) da cancellare con `Backspace`.
    pub cancella: usize,
    pub inserimento: Inserimento,
}

/// Calcola la sostituzione per `candidato` con il cursore in `colonna`. `da_colonna` e' l'inizio
/// del token digitato (`inizio_token`): il prefisso viene SEMPRE rimosso per intero, qualunque
/// cosa abbia suggerito il server.
pub fn piano_sostituzione(
    candidato: &CompletionCandidate,
    cursor_back_dizionario: usize,
    linea: &str,
    da_colonna: usize,
    colonna: usize,
) -> Sostituzione {
    let mut colonna = colonna.min(linea.len());
    while !linea.is_char_boundary(colonna) {
        colonna -= 1;
    }
    let mut da_col = da_colonna.min(colonna);
    while !linea.is_char_boundary(da_col) {
        da_col -= 1;
    }
    let cancella = linea.get(da_col..colonna).map_or(0, |t| t.chars().count());
    let inserimento = prepara_inserimento(candidato, cursor_back_dizionario, linea, da_col, colonna);
    Sostituzione {
        da_col,
        cancella,
        inserimento,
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

    fn prep(
        c: &CompletionCandidate,
        back: usize,
        linea: &str,
        da: usize,
        col: usize,
    ) -> (String, usize, bool, bool) {
        let i = prepara_inserimento(c, back, linea, da, col);
        (i.testo, i.sposta_sx, i.consuma_graffa, i.riapri)
    }

    /// Applica il piano a `linea` (cancella + incolla, senza lo spostamento del cursore).
    fn applica(c: &CompletionCandidate, back: usize, linea: &str, colonna: usize) -> String {
        let da = inizio_token(linea, colonna);
        let p = piano_sostituzione(c, back, linea, da, colonna);
        format!(
            "{}{}{}",
            &linea[..p.da_col],
            p.inserimento.testo,
            &linea[colonna..]
        )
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
    fn argomento_con_piu_chiavi() {
        assert!(dentro_argomento_graffa("\\cite{a, ro", 9));
        assert!(dentro_argomento_graffa("\\cite{ros", 6));
        assert!(!dentro_argomento_graffa("\\textbf{ab", 8));
        assert!(!dentro_argomento_graffa("testo, ab", 7));
    }

    #[test]
    fn secondo_backslash_non_apre_il_popup() {
        assert!(backslash_doppio("a \\\\", 4));
        assert!(!backslash_doppio("a \\", 3));
        assert!(!backslash_doppio("", 0));
    }

    // ----------------------------------------------------------- bug: prefisso duplicato

    #[test]
    fn begin_dal_dizionario_sostituisce_il_prefisso_con_il_backslash() {
        let c = cand("\\begin{env}", "\\begin{}", CompletionCategory::Command);
        assert_eq!(applica(&c, 1, "\\be", 3), "\\begin{}");
        assert_eq!(applica(&c, 1, "testo \\be", 9), "testo \\begin{}");
        let p = piano_sostituzione(&c, 1, "\\be", 0, 3);
        assert_eq!((p.da_col, p.cancella), (0, 3));
        assert_eq!(p.inserimento.sposta_sx, 1);
        assert!(p.inserimento.riapri);
    }

    #[test]
    fn begin_dall_lsp_senza_backslash_non_duplica_il_prefisso() {
        // texlab: etichetta `begin`, testo `begin`; l'intervallo suggerito (qualunque esso sia)
        // non conta: il prefisso `\be` si cancella per intero.
        let mut c = comando("begin");
        for replace_from in [None, Some(0), Some(1), Some(3)] {
            c.replace_from = replace_from;
            assert_eq!(applica(&c, 0, "\\be", 3), "\\begin{}", "{replace_from:?}");
        }
    }

    #[test]
    fn candidato_lsp_con_backslash_nel_testo() {
        let c = cand("\\begin", "\\begin", CompletionCategory::Command);
        assert_eq!(applica(&c, 0, "\\be", 3), "\\begin{}");
    }

    #[test]
    fn prefisso_senza_backslash_con_ctrl_spazio() {
        let c = cand("\\begin{env}", "\\begin{}", CompletionCategory::Command);
        assert_eq!(applica(&c, 1, "be", 2), "\\begin{}");
        assert_eq!(applica(&comando("section"), 0, "x sec", 5), "x \\section{}");
    }

    #[test]
    fn intervallo_che_esclude_il_backslash_resta_corretto() {
        // Chiamante che parte dopo il `\` (da_col = 1): il backslash del candidato si toglie.
        let c = cand("\\begin{env}", "\\begin{}", CompletionCategory::Command);
        let p = piano_sostituzione(&c, 1, "\\be", 1, 3);
        assert_eq!(p.cancella, 2);
        assert_eq!(p.inserimento.testo, "begin{}");
    }

    #[test]
    fn altri_comandi_con_prefisso() {
        assert_eq!(applica(&comando("section"), 0, "\\sec", 4), "\\section{}");
        assert_eq!(applica(&comando("frac"), 0, "x = \\fr", 7), "x = \\frac{}{}");
        assert_eq!(applica(&comando("alpha"), 0, "\\al", 3), "\\alpha");
        let frac = cand("\\frac{num}{den}", "\\frac{}{}", CompletionCategory::Command);
        assert_eq!(applica(&frac, 3, "\\fr", 3), "\\frac{}{}");
        let p = piano_sostituzione(&frac, 3, "\\fr", 0, 3);
        assert_eq!(p.inserimento.sposta_sx, 3);
    }

    #[test]
    fn prefisso_con_caratteri_multibyte() {
        // `è` occupa 2 byte: si cancellano caratteri, non byte.
        let linea = "è \\se";
        let p = piano_sostituzione(&comando("section"), 0, linea, inizio_token(linea, 7), 7);
        assert_eq!(p.cancella, 3);
        assert_eq!(p.da_col, 3);
    }

    #[test]
    fn colonna_fuori_confine_non_va_in_panico() {
        let p = piano_sostituzione(&comando("a"), 0, "è", 1, 1);
        assert_eq!(p.da_col, 0);
        let p = piano_sostituzione(&comando("a"), 0, "ab", 9, 9);
        assert_eq!((p.da_col, p.cancella), (2, 0));
    }

    // ----------------------------------------------------------- inserimento

    #[test]
    fn inserimento_comando_con_un_argomento() {
        let (t, sx, consuma, riapri) = prep(&comando("section"), 0, "\\sec", 0, 4);
        assert_eq!((t.as_str(), sx, consuma, riapri), ("\\section{}", 1, false, false));
    }

    #[test]
    fn inserimento_comando_con_due_argomenti() {
        let (t, sx, _, _) = prep(&comando("frac"), 0, "x = \\fr", 4, 7);
        assert_eq!((t.as_str(), sx), ("\\frac{}{}", 3));
    }

    #[test]
    fn inserimento_begin_riapre_gli_ambienti() {
        let (t, sx, _, riapri) = prep(&comando("begin"), 0, "\\beg", 0, 4);
        assert_eq!((t.as_str(), sx, riapri), ("\\begin{}", 1, true));
        let beg = cand("\\begin{env}", "\\begin{}", CompletionCategory::Command);
        let (t, sx, _, riapri) = prep(&beg, 1, "\\beg", 0, 4);
        assert_eq!((t.as_str(), sx, riapri), ("\\begin{}", 1, true));
    }

    #[test]
    fn inserimento_comando_senza_argomenti_noti() {
        let (t, sx, _, riapri) = prep(&comando("alpha"), 0, "\\al", 0, 3);
        assert_eq!((t.as_str(), sx, riapri), ("\\alpha", 0, false));
    }

    #[test]
    fn inserimento_non_duplica_la_graffa_aperta() {
        let (t, sx, _, _) = prep(&comando("section"), 0, "\\sec{x}", 0, 4);
        assert_eq!((t.as_str(), sx), ("\\section", 0));
        let c_dict = cand("\\section{title}", "\\section{}", CompletionCategory::Command);
        let (t, sx, _, _) = prep(&c_dict, 1, "\\sec{x}", 0, 4);
        assert_eq!((t.as_str(), sx), ("\\section", 0));
    }

    #[test]
    fn inserimento_chiave_chiude_la_graffa_solo_se_manca() {
        let chiave = cand("rossi2020", "rossi2020", CompletionCategory::Citation);
        let (t, sx, _, _) = prep(&chiave, 0, "\\cite{ros", 6, 9);
        assert_eq!((t.as_str(), sx), ("rossi2020}", 0));
        let (t, _, _, _) = prep(&chiave, 0, "\\cite{ros}", 6, 9);
        assert_eq!(t, "rossi2020");
        let (t, _, _, _) = prep(&chiave, 0, "\\cite{ro, b}", 6, 8);
        assert_eq!(t, "rossi2020");
        // Seconda chiave di un elenco, `}` mancante.
        let (t, _, _, _) = prep(&chiave, 0, "\\cite{a, ros", 9, 12);
        assert_eq!(t, "rossi2020}");
    }

    #[test]
    fn inserimento_ambiente_dentro_begin() {
        let amb = cand("figure", "figure", CompletionCategory::Environment);
        let (t, sx, consuma, _) = prep(&amb, 0, "\\begin{fi", 7, 9);
        assert_eq!((t.as_str(), sx, consuma), ("figure}\n\n\\end{figure}", 13, false));
        let (t, sx, consuma, _) = prep(&amb, 0, "\\begin{fi}", 7, 9);
        assert_eq!((t.as_str(), sx, consuma), ("figure}\n\n\\end{figure}", 13, true));
    }

    #[test]
    fn inserimento_ambiente_matematico_dentro_equation() {
        let cases = cand("cases", "cases", CompletionCategory::Environment);
        let (t, sx, consuma, _) = prep(&cases, 0, "  \\begin{ca", 9, 11);
        assert_eq!((t.as_str(), sx, consuma), ("cases}\n\n\\end{cases}", 12, false));
        let bm = cand("Bmatrix", "Bmatrix", CompletionCategory::Environment);
        let (t, _, _, _) = prep(&bm, 0, "\\begin{Bm}", 7, 9);
        assert_eq!(t, "Bmatrix}\n\n\\end{Bmatrix}");
    }

    #[test]
    fn end_non_aggiunge_un_nuovo_blocco() {
        let amb = cand("itemize", "itemize", CompletionCategory::Environment);
        let (t, sx, _, _) = prep(&amb, 0, "\\end{ite", 5, 8);
        assert_eq!((t.as_str(), sx), ("itemize}", 0));
    }

    #[test]
    fn blocco_completo_proposto_digitando_begin() {
        let blocco = cand(
            "\\begin{cases}",
            "\\begin{cases}\n\n\\end{cases}",
            CompletionCategory::Command,
        );
        let back = "\n\\end{cases}".chars().count();
        assert_eq!(
            applica(&blocco, back, "  \\begin", 8),
            "  \\begin{cases}\n\n\\end{cases}"
        );
        let p = piano_sostituzione(&blocco, back, "  \\begin", 2, 8);
        assert_eq!(p.cancella, 6);
        assert_eq!(p.inserimento.sposta_sx, back);
        assert!(!p.inserimento.riapri);
    }
}

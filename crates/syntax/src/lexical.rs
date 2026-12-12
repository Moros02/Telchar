//! Analisi lessicale del sorgente LaTeX, indipendente dalla grammatica tree-sitter.
//!
//! Il CST di `tree-sitter-latex` e' inaffidabile proprio dove serve il completamento: durante la
//! digitazione i comandi sono incompleti (`\begin{ca`, `\beg`), le graffe sono aperte e l'albero
//! degenera in nodi `ERROR`. Qui zona, ambiente attivo e argomento aperto si ricavano con una
//! scansione deterministica del testo che precede il cursore: funzioni pure, nessun tipo C/FFI.
//!
//! Convenzioni (CONTRACTS.md §1): offset in **byte UTF-8**, 0-based.

use telchar_core::{CommandArgContext, DocumentZone, SyntaxContext};

/// `true` per gli ambienti il cui contenuto e' in modalita' matematica (display, ambienti
/// annidati di `amsmath`, matrici, `array`...). L'asterisco finale e' ignorato.
pub fn is_math_environment(name: &str) -> bool {
    let base = name.strip_suffix('*').unwrap_or(name);
    matches!(
        base,
        "equation"
            | "align"
            | "alignat"
            | "flalign"
            | "gather"
            | "multline"
            | "eqnarray"
            | "math"
            | "displaymath"
            | "dmath"
            | "dseries"
            | "dgroup"
            | "cases"
            | "dcases"
            | "rcases"
            | "drcases"
            | "split"
            | "aligned"
            | "alignedat"
            | "gathered"
            | "multlined"
            | "matrix"
            | "pmatrix"
            | "bmatrix"
            | "Bmatrix"
            | "vmatrix"
            | "Vmatrix"
            | "smallmatrix"
            | "psmallmatrix"
            | "bsmallmatrix"
            | "Bsmallmatrix"
            | "vsmallmatrix"
            | "Vsmallmatrix"
            | "array"
            | "subarray"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delim {
    Nessuno,
    /// `$ ... $`
    Inline,
    /// `$$ ... $$`
    Display,
    /// `\( ... \)`
    Parentesi,
    /// `\[ ... \]`
    Quadre,
}

struct Scansione {
    env_stack: Vec<String>,
    math: Delim,
    in_commento: bool,
    begin_document: Option<usize>,
    ha_documentclass: bool,
}

fn fine_riga(b: &[u8], da: usize) -> usize {
    b[da..]
        .iter()
        .position(|&c| c == b'\n')
        .map_or(b.len(), |p| da + p)
}

/// Dopo il `\n` in posizione `i` segue una riga vuota (solo spazi)?
fn riga_vuota_segue(b: &[u8], i: usize) -> bool {
    let mut j = i + 1;
    while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r') {
        j += 1;
    }
    j < b.len() && b[j] == b'\n'
}

fn e_lettera_comando(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'@'
}

/// Legge `{nome}` a partire da `pos` (spazi ammessi prima della graffa). Restituisce il nome e
/// l'indice del byte successivo alla `}`. `None` se il gruppo manca o non e' chiuso.
fn leggi_nome_ambiente(source: &str, pos: usize) -> Option<(String, usize)> {
    let b = source.as_bytes();
    let mut i = pos;
    while i < b.len() && matches!(b[i], b' ' | b'\t') {
        i += 1;
    }
    if b.get(i) != Some(&b'{') {
        return None;
    }
    let inizio = i + 1;
    let mut j = inizio;
    while j < b.len() {
        match b[j] {
            b'}' => {
                let nome = source[inizio..j].trim().to_string();
                return Some((nome, j + 1));
            }
            b'{' | b'\n' | b'\\' | b'%' => return None,
            _ => j += 1,
        }
        if j - inizio > 80 {
            return None;
        }
    }
    None
}

/// Scansiona `source[..limit]`. Un `\begin{x}` / `\end{x}` ha effetto solo se la sua `}` cade
/// entro `limit`: un ambiente ancora in digitazione (`\begin{ca|`) non e' ne' aperto ne' chiuso.
fn scansiona(source: &str, limit: usize) -> Scansione {
    let b = source.as_bytes();
    let limit = limit.min(b.len());
    let mut s = Scansione {
        env_stack: Vec::new(),
        math: Delim::Nessuno,
        in_commento: false,
        begin_document: None,
        ha_documentclass: false,
    };
    let mut i = 0usize;
    while i < limit {
        match b[i] {
            b'%' => {
                let fine = fine_riga(b, i);
                if limit <= fine {
                    s.in_commento = true;
                    return s;
                }
                i = fine;
            }
            b'\n' => {
                if riga_vuota_segue(b, i) {
                    s.math = Delim::Nessuno;
                }
                i += 1;
            }
            b'$' => {
                if i + 1 < limit && b[i + 1] == b'$' {
                    s.math = match s.math {
                        Delim::Display => Delim::Nessuno,
                        Delim::Nessuno => Delim::Display,
                        altro => altro,
                    };
                    i += 2;
                } else {
                    s.math = match s.math {
                        Delim::Inline => Delim::Nessuno,
                        Delim::Nessuno => Delim::Inline,
                        altro => altro,
                    };
                    i += 1;
                }
            }
            b'\\' => {
                let Some(&next) = b.get(i + 1) else {
                    break;
                };
                if e_lettera_comando(next) {
                    let mut j = i + 1;
                    while j < b.len() && e_lettera_comando(b[j]) {
                        j += 1;
                    }
                    match &source[i + 1..j] {
                        cmd @ ("begin" | "end") => {
                            if let Some((nome, fine)) = leggi_nome_ambiente(source, j) {
                                if fine <= limit && !nome.is_empty() {
                                    if cmd == "begin" {
                                        if nome == "document" && s.begin_document.is_none() {
                                            s.begin_document = Some(i);
                                        }
                                        s.env_stack.push(nome);
                                    } else if let Some(p) =
                                        s.env_stack.iter().rposition(|e| *e == nome)
                                    {
                                        s.env_stack.truncate(p);
                                    }
                                }
                            }
                        }
                        "documentclass" => s.ha_documentclass = true,
                        _ => {}
                    }
                    i = j;
                } else {
                    match (next, s.math) {
                        (b'(', Delim::Nessuno) => s.math = Delim::Parentesi,
                        (b')', Delim::Parentesi) => s.math = Delim::Nessuno,
                        (b'[', Delim::Nessuno) => s.math = Delim::Quadre,
                        (b']', Delim::Quadre) => s.math = Delim::Nessuno,
                        _ => {}
                    }
                    i += 2;
                }
            }
            _ => i += 1,
        }
    }
    s
}

// ------------------------------------------------------------------------------ argomento aperto

/// Parte di codice di una riga: tutto cio' che precede il primo `%` non escapato.
fn parte_codice(riga: &str) -> &str {
    let b = riga.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'%' => return &riga[..i],
            _ => i += 1,
        }
    }
    riga
}

fn senza_commenti(testo: &str) -> String {
    let mut out = String::with_capacity(testo.len());
    for riga in testo.split_inclusive('\n') {
        let (contenuto, fine) = match riga.strip_suffix('\n') {
            Some(r) => (r, "\n"),
            None => (riga, ""),
        };
        out.push_str(parte_codice(contenuto));
        out.push_str(fine);
    }
    out
}

/// Offset in byte dell'inizio del paragrafo che contiene la fine di `testo` (ultima riga vuota).
fn inizio_paragrafo(testo: &str) -> usize {
    let mut pos = 0;
    let mut inizio = 0;
    let mut righe = testo.split_inclusive('\n').peekable();
    while let Some(riga) = righe.next() {
        let fine = pos + riga.len();
        if righe.peek().is_some() && riga.trim().is_empty() {
            inizio = fine;
        }
        pos = fine;
    }
    inizio
}

/// Indice della chiusura che bilancia l'apertura in `inizio` (`None` se non chiusa).
fn chiusura_bilanciata(b: &[u8], inizio: usize, apri: u8, chiudi: u8) -> Option<usize> {
    let mut profondita = 0usize;
    let mut i = inizio;
    while i < b.len() {
        let c = b[i];
        if c == b'\\' {
            i += 2;
            continue;
        }
        if c == apri {
            profondita += 1;
        } else if c == chiudi {
            profondita -= 1;
            if profondita == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Comando e indice (0-based, solo argomenti obbligatori `{...}`) dell'argomento in cui si trova
/// la fine di `testo`. `testo` e' il paragrafo corrente senza commenti.
fn argomento_aperto(testo: &str) -> Option<CommandArgContext> {
    let b = testo.as_bytes();
    // Una voce per ogni `{` aperta: `Some((comando, indice))` se e' un argomento di comando.
    let mut pila: Vec<Option<(String, usize)>> = Vec::new();
    let mut pendente: Option<(String, usize)> = None;
    let mut quadre = 0usize;
    let mut i = 0usize;
    while i < b.len() {
        match b[i] {
            b'\\' => match b.get(i + 1) {
                Some(&n) if e_lettera_comando(n) => {
                    let mut j = i + 1;
                    while j < b.len() && e_lettera_comando(b[j]) {
                        j += 1;
                    }
                    pendente = Some((testo[i + 1..j].to_string(), 0));
                    quadre = 0;
                    if b.get(j) == Some(&b'*') {
                        j += 1;
                    }
                    i = j;
                }
                Some(_) => {
                    if quadre == 0 {
                        pendente = None;
                    }
                    i += 2;
                }
                None => i += 1,
            },
            b'{' => {
                if quadre > 0 {
                    // Graffe dentro un argomento opzionale: si saltano, o il cursore e' dentro.
                    match chiusura_bilanciata(b, i, b'{', b'}') {
                        Some(fine) => i = fine + 1,
                        None => return None,
                    }
                } else {
                    pila.push(pendente.take());
                    i += 1;
                }
            }
            b'}' => {
                pendente = pila.pop().flatten().map(|(nome, k)| (nome, k + 1));
                quadre = 0;
                i += 1;
            }
            b'[' => {
                if pendente.is_some() || quadre > 0 {
                    quadre += 1;
                }
                i += 1;
            }
            b']' => {
                quadre = quadre.saturating_sub(1);
                i += 1;
            }
            b' ' | b'\t' | b'\n' | b'\r' => i += 1,
            _ => {
                if quadre == 0 {
                    pendente = None;
                }
                i += 1;
            }
        }
    }
    if quadre > 0 {
        return None;
    }
    pila.into_iter()
        .rev()
        .find_map(|voce| voce)
        .map(|(command, arg_index)| CommandArgContext { command, arg_index })
}

// ------------------------------------------------------------------------------ ingresso

/// Contesto sintattico al cursore (`byte_offset`, 0-based in byte UTF-8).
pub fn analyze(source: &str, byte_offset: usize) -> SyntaxContext {
    let mut offset = byte_offset.min(source.len());
    while !source.is_char_boundary(offset) {
        offset -= 1;
    }
    let s = scansiona(source, offset);
    let active_env = s.env_stack.last().cloned();

    if s.in_commento {
        return SyntaxContext {
            zone: DocumentZone::Comment,
            active_env,
            inside_arg: None,
        };
    }

    // I marcatori del preambolo si cercano su tutto il testo (anche dopo il cursore).
    let completa;
    let marcatori = if offset >= source.len() {
        &s
    } else {
        completa = scansiona(source, source.len());
        &completa
    };

    let in_math =
        s.math != Delim::Nessuno || s.env_stack.iter().any(|e| is_math_environment(e));
    let zone = if in_math {
        DocumentZone::Math
    } else {
        let preambolo = match marcatori.begin_document {
            Some(inizio) => offset < inizio,
            None => marcatori.ha_documentclass,
        };
        if preambolo {
            DocumentZone::Preamble
        } else {
            DocumentZone::BodyText
        }
    };

    let testa = &source[..offset];
    let da = inizio_paragrafo(testa);
    let inside_arg = argomento_aperto(&senza_commenti(&testa[da..]));

    SyntaxContext {
        zone,
        active_env,
        inside_arg,
    }
}

// ------------------------------------------------------------------------------ estrattori

/// Una chiamata `\nome[opz]{g1}{g2}` trovata nel testo.
fn chiamate(source: &str, nomi: &[&str], max_gruppi: usize) -> Vec<(String, Vec<String>)> {
    let pulito = senza_commenti(source);
    let b = pulito.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' {
            i += 1;
            continue;
        }
        match b.get(i + 1) {
            Some(&n) if e_lettera_comando(n) => {
                let mut j = i + 1;
                while j < b.len() && e_lettera_comando(b[j]) {
                    j += 1;
                }
                let nome = &pulito[i + 1..j];
                if !nomi.contains(&nome) {
                    i = j;
                    continue;
                }
                let mut gruppi: Vec<String> = Vec::new();
                let mut k = j;
                if b.get(k) == Some(&b'*') {
                    k += 1;
                }
                loop {
                    while k < b.len() && matches!(b[k], b' ' | b'\t' | b'\n' | b'\r') {
                        k += 1;
                    }
                    match b.get(k) {
                        Some(&b'[') => match chiusura_bilanciata(b, k, b'[', b']') {
                            Some(fine) => k = fine + 1,
                            None => break,
                        },
                        Some(&b'{') => match chiusura_bilanciata(b, k, b'{', b'}') {
                            Some(fine) => {
                                gruppi.push(pulito[k + 1..fine].to_string());
                                k = fine + 1;
                                if gruppi.len() >= max_gruppi {
                                    break;
                                }
                            }
                            None => break,
                        },
                        _ => break,
                    }
                }
                if !gruppi.is_empty() {
                    out.push((nome.to_string(), gruppi));
                }
                i = k.max(j);
            }
            Some(_) => i += 2,
            None => i += 1,
        }
    }
    out
}

fn aggiungi_unico(out: &mut Vec<String>, valore: String) {
    if !valore.is_empty() && !out.contains(&valore) {
        out.push(valore);
    }
}

fn elenco_separato(nomi: &[&str], source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (_, gruppi) in chiamate(source, nomi, 1) {
        for parte in gruppi[0].split(',') {
            aggiungi_unico(&mut out, parte.trim().to_string());
        }
    }
    out
}

/// Pacchetti di `\usepackage[..]{a,b}` / `\RequirePackage`.
pub fn packages(source: &str) -> Vec<String> {
    elenco_separato(
        &["usepackage", "RequirePackage", "RequirePackageWithOptions"],
        source,
    )
}

/// Classi di `\documentclass` / `\LoadClass`.
pub fn classes(source: &str) -> Vec<String> {
    elenco_separato(
        &["documentclass", "LoadClass", "LoadClassWithOptions"],
        source,
    )
}

/// File di `\input`, `\include`, `\subfile` e `\import{dir}{file}`.
pub fn inputs(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (nome, gruppi) in chiamate(
        source,
        &[
            "input",
            "include",
            "subfile",
            "InputIfFileExists",
            "import",
            "subimport",
            "includefrom",
            "subincludefrom",
        ],
        2,
    ) {
        match nome.as_str() {
            "input" | "include" | "subfile" | "InputIfFileExists" => {
                aggiungi_unico(&mut out, gruppi[0].trim().to_string());
            }
            _ => {
                if gruppi.len() >= 2 {
                    let dir = gruppi[0].trim().trim_end_matches(['/', '\\']);
                    let file = gruppi[1].trim().trim_start_matches(['/', '\\']);
                    aggiungi_unico(&mut out, format!("{dir}/{file}"));
                }
            }
        }
    }
    out
}

/// Chiavi di `\label{..}`.
pub fn labels(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (_, gruppi) in chiamate(source, &["label"], 1) {
        aggiungi_unico(&mut out, gruppi[0].trim().to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(testo: &str) -> SyntaxContext {
        // Il cursore e' indicato da `|`.
        let offset = testo.find('|').expect("manca il cursore");
        let sorgente = testo.replacen('|', "", 1);
        analyze(&sorgente, offset)
    }

    #[test]
    fn dentro_equation_completa_o_incompleta_e_matematica() {
        let c = ctx("\\begin{equation}\n  x = \\beg|\n\\end{equation}\n");
        assert_eq!(c.zone, DocumentZone::Math);
        assert_eq!(c.active_env.as_deref(), Some("equation"));
        assert_eq!(c.inside_arg, None);

        let c = ctx("\\begin{equation}\n  x = \\beg|");
        assert_eq!(c.zone, DocumentZone::Math);
        assert_eq!(c.active_env.as_deref(), Some("equation"));
    }

    #[test]
    fn begin_in_digitazione_dentro_equation() {
        for testo in [
            "\\begin{equation}\n \\begin{|",
            "\\begin{equation}\n \\begin{ca|",
            "\\begin{equation}\n \\begin{ca|\n\\end{equation}\n",
        ] {
            let c = ctx(testo);
            assert_eq!(c.zone, DocumentZone::Math, "{testo:?}");
            assert_eq!(c.active_env.as_deref(), Some("equation"), "{testo:?}");
            assert_eq!(
                c.inside_arg,
                Some(CommandArgContext {
                    command: "begin".into(),
                    arg_index: 0
                }),
                "{testo:?}"
            );
        }
    }

    #[test]
    fn testo_dopo_equation_non_e_matematica() {
        let c = ctx("\\begin{equation}\nx\n\\end{equation}\nTesto \\al|");
        assert_eq!(c.zone, DocumentZone::BodyText);
        assert_eq!(c.active_env, None);
    }

    #[test]
    fn end_in_digitazione_lascia_aperto_l_ambiente() {
        let c = ctx("\\begin{itemize}\n\\item a\n\\end{ite|");
        assert_eq!(c.active_env.as_deref(), Some("itemize"));
        assert_eq!(c.inside_arg.map(|a| a.command), Some("end".to_string()));
    }

    #[test]
    fn ambienti_annidati() {
        let c = ctx("\\begin{figure}\n\\begin{tabular}{cc}\n1 & |2\n\\end{tabular}\n\\end{figure}");
        assert_eq!(c.active_env.as_deref(), Some("tabular"));
        assert_eq!(c.zone, DocumentZone::BodyText);
        let c = ctx("\\begin{figure}\n\\begin{tabular}{cc}\n1 & 2\n\\end{tabular}\n|\\end{figure}");
        assert_eq!(c.active_env.as_deref(), Some("figure"));
    }

    #[test]
    fn ambienti_matematici_annidati_e_asterisco() {
        let c = ctx("\\begin{align*}\n a &= \\begin{cases} 1 & |x \\end{cases}\n\\end{align*}");
        assert_eq!(c.zone, DocumentZone::Math);
        assert_eq!(c.active_env.as_deref(), Some("cases"));
    }

    #[test]
    fn matematica_con_delimitatori() {
        assert_eq!(ctx("Prima $x^|2$ dopo").zone, DocumentZone::Math);
        assert_eq!(ctx("Prima $x^2$ do|po").zone, DocumentZone::BodyText);
        assert_eq!(ctx("Prima $$y|$$").zone, DocumentZone::Math);
        assert_eq!(ctx("Prima \\[z|\\] fine").zone, DocumentZone::Math);
        assert_eq!(ctx("Prima \\(z|\\) fine").zone, DocumentZone::Math);
        assert_eq!(ctx("Prima \\[z\\] fi|ne").zone, DocumentZone::BodyText);
        // `$` aperto e mai chiuso: la matematica finisce con il paragrafo.
        assert_eq!(ctx("Costa $5\n\nNuovo para|grafo").zone, DocumentZone::BodyText);
        // `\$` e' un simbolo, non un delimitatore.
        assert_eq!(ctx("Costa \\$5 e \\al|").zone, DocumentZone::BodyText);
    }

    #[test]
    fn commenti() {
        assert_eq!(ctx("Testo\n% commento \\al|pha $x$\nAltro").zone, DocumentZone::Comment);
        assert_eq!(ctx("Testo\n% commento|\nAltro").zone, DocumentZone::Comment);
        assert_eq!(ctx("Testo\n% commento\nAl|tro").zone, DocumentZone::BodyText);
        assert_eq!(ctx("Il 50\\% di \\al|").zone, DocumentZone::BodyText);
        // Un `\begin{equation}` commentato non apre nulla.
        let c = ctx("% \\begin{equation}\n\\al|");
        assert_eq!(c.zone, DocumentZone::BodyText);
        assert_eq!(c.active_env, None);
    }

    #[test]
    fn preambolo() {
        let doc = "\\documentclass{article}\n\\usepackage{ams|math}\n\\begin{document}\nCorpo\n\\end{document}";
        assert_eq!(ctx(doc).zone, DocumentZone::Preamble);
        let doc = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nCo|rpo\n\\end{document}";
        let c = ctx(doc);
        assert_eq!(c.zone, DocumentZone::BodyText);
        assert_eq!(c.active_env.as_deref(), Some("document"));
        assert_eq!(
            ctx("\\documentclass{article}\n\\usepackage{geometry}\n|").zone,
            DocumentZone::Preamble
        );
        // Un file senza `\documentclass` (capitolo incluso) e' corpo del testo.
        assert_eq!(ctx("\\section{A}\n|").zone, DocumentZone::BodyText);
    }

    #[test]
    fn argomenti_di_comando() {
        let arg = |t: &str| ctx(t).inside_arg;
        let atteso = |c: &str, i: usize| {
            Some(CommandArgContext {
                command: c.into(),
                arg_index: i,
            })
        };
        assert_eq!(arg("\\begin{tabular}{|"), atteso("begin", 1));
        assert_eq!(arg("\\includegraphics[scale=0.5]{|"), atteso("includegraphics", 0));
        assert_eq!(arg("\\eqref{eq:|"), atteso("eqref", 0));
        assert_eq!(arg("\\frac{a}{|b}"), atteso("frac", 1));
        assert_eq!(arg("\\cite[p.~3]{ro|"), atteso("cite", 0));
        assert_eq!(arg("\\includegraphics[width={5cm}]{|"), atteso("includegraphics", 0));
        assert_eq!(arg("\\textbf{\\ref{la|"), atteso("ref", 0));
        assert_eq!(arg("\\textbf{ab|"), atteso("textbf", 0));
        assert_eq!(arg("\\cite{a,\n b|"), atteso("cite", 0));
    }

    #[test]
    fn nessun_argomento_aperto() {
        let arg = |t: &str| ctx(t).inside_arg;
        assert_eq!(arg("\\textbf{ab} testo|"), None);
        assert_eq!(arg("\\begin{equation}\n|"), None);
        assert_eq!(arg("\\section[tit|"), None);
        assert_eq!(arg("testo {libero|"), None);
        // Il paragrafo precedente non conta.
        assert_eq!(arg("\\textbf{aperta\n\nNuovo \\al|"), None);
        // Le graffe commentate non contano.
        assert_eq!(arg("% \\ref{\n\\al|"), None);
        // Graffe escapate.
        assert_eq!(arg("\\{ \\ref|"), None);
    }

    #[test]
    fn utf8_e_offset_fuori_confine() {
        let testo = "è \\begin{equation} à€ \\al";
        let c = analyze(testo, testo.len());
        assert_eq!(c.zone, DocumentZone::Math);
        // Offset in mezzo a un carattere: si porta al confine precedente senza panico.
        let _ = analyze(testo, 1);
        let _ = analyze(testo, 9999);
        let _ = analyze("", 0);
    }

    #[test]
    fn estrattori_senza_commenti_e_senza_duplicati() {
        let doc = "\\documentclass[a4paper]{article}\n\\usepackage[utf8]{inputenc}\n%\\usepackage{commentato}\n\\usepackage[T1]{fontenc, amsmath}\n\\RequirePackage{amsmath,geometry}\n\\input{keymaker}\n\\import{sez/}{intro}\n\\section{A}\\label{sec:a}\\label{sec:a}\n";
        assert_eq!(
            packages(doc),
            vec!["inputenc", "fontenc", "amsmath", "geometry"]
        );
        assert_eq!(classes(doc), vec!["article"]);
        assert_eq!(inputs(doc), vec!["keymaker", "sez/intro"]);
        assert_eq!(labels(doc), vec!["sec:a"]);
    }

    #[test]
    fn estrattori_con_argomenti_incompleti() {
        assert!(packages("\\usepackage{ams").is_empty());
        assert!(packages("\\usepackage").is_empty());
        assert!(labels("\\label{").is_empty());
    }
}

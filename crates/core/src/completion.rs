//! Candidati di autocompletamento, indipendenti dal protocollo LSP.
//! Le colonne sono 0-based, in byte dentro la riga (CONTRACTS.md §1).

use std::cmp::Reverse;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompletionCategory {
    Command,
    Environment,
    Label,
    Citation,
    File,
    Package,
    Other,
}

impl CompletionCategory {
    /// Etichetta breve per la UI.
    pub fn tag(self) -> &'static str {
        match self {
            CompletionCategory::Command => "cmd",
            CompletionCategory::Environment => "env",
            CompletionCategory::Label => "ref",
            CompletionCategory::Citation => "cit",
            CompletionCategory::File => "file",
            CompletionCategory::Package => "pkg",
            CompletionCategory::Other => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompletionCandidate {
    /// Testo mostrato nell'elenco.
    pub label: String,
    /// Testo da inserire al posto di quello gia' digitato.
    pub insert_text: String,
    pub detail: Option<String>,
    pub category: CompletionCategory,
    /// Colonna (byte, 0-based) della riga del cursore da cui parte il testo da sostituire
    /// (la fine e' il cursore). `None` = il server non l'ha indicata: la ricava l'app.
    pub replace_from: Option<usize>,
}

fn normalizza(s: &str) -> String {
    s.trim_start_matches('\\').to_lowercase()
}

/// Nome base del comando senza `\` iniziale e senza eventuali argomenti (`\section{...}` -> `section`).
fn nome_base_comando(label: &str) -> &str {
    let senza_slash = label.trim_start_matches('\\');
    let fine = senza_slash
        .find(|c: char| matches!(c, '{' | '[' | '*' | ' '))
        .unwrap_or(senza_slash.len());
    &senza_slash[..fine]
}

/// `true` se e' una macro interna TeX/LaTeX contenente `@` (es. `\@M`, `\@ifnextchar`, `\@@input`).
pub fn is_internal_tex_macro(label: &str) -> bool {
    label.contains('@')
}

/// Le macro interne si nascondono solo tra comandi e voci generiche: una chiave
/// bibliografica come `rossi@2020` o un percorso restano sempre visibili.
fn e_macro_interna(c: &CompletionCandidate) -> bool {
    matches!(
        c.category,
        CompletionCategory::Command | CompletionCategory::Other
    ) && is_internal_tex_macro(&c.label)
}

const COMANDI_FONDAMENTALI: &[&str] = &[
    "section",
    "subsection",
    "subsubsection",
    "chapter",
    "part",
    "paragraph",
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
    "frac",
    "dfrac",
    "tfrac",
    "sqrt",
    "sum",
    "int",
    "prod",
    "lim",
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
    "centering",
    "includegraphics",
    "item",
    "usepackage",
    "documentclass",
    "title",
    "author",
    "date",
    "maketitle",
    "tableofcontents",
    "input",
    "include",
    "bibliography",
    "bibliographystyle",
    "footnote",
    "href",
    "url",
    "newcommand",
    "renewcommand",
    "DeclareMathOperator",
    "mathbb",
    "mathcal",
    "mathrm",
    "mathbf",
    "mathit",
    "text",
];

const COMANDI_COMUNI: &[&str] = &[
    "alpha",
    "beta",
    "gamma",
    "delta",
    "epsilon",
    "varepsilon",
    "zeta",
    "eta",
    "theta",
    "vartheta",
    "iota",
    "kappa",
    "lambda",
    "mu",
    "nu",
    "xi",
    "pi",
    "rho",
    "sigma",
    "tau",
    "upsilon",
    "phi",
    "varphi",
    "chi",
    "psi",
    "omega",
    "Gamma",
    "Delta",
    "Theta",
    "Lambda",
    "Xi",
    "Pi",
    "Sigma",
    "Upsilon",
    "Phi",
    "Psi",
    "Omega",
    "infty",
    "partial",
    "nabla",
    "cdot",
    "cdots",
    "ldots",
    "vdots",
    "ddots",
    "times",
    "div",
    "pm",
    "mp",
    "leq",
    "geq",
    "neq",
    "approx",
    "equiv",
    "sim",
    "simeq",
    "propto",
    "subset",
    "subseteq",
    "supset",
    "supseteq",
    "in",
    "notin",
    "cup",
    "cap",
    "setminus",
    "emptyset",
    "forall",
    "exists",
    "neg",
    "land",
    "lor",
    "implies",
    "iff",
    "to",
    "rightarrow",
    "leftarrow",
    "Rightarrow",
    "Leftarrow",
    "Leftrightarrow",
    "mapsto",
    "hat",
    "bar",
    "vec",
    "tilde",
    "dot",
    "ddot",
    "overline",
    "widehat",
    "widetilde",
    "left",
    "right",
    "bigl",
    "bigr",
    "Bigl",
    "Bigr",
    "hline",
    "multicolumn",
    "multirow",
    "quad",
    "qquad",
    "hspace",
    "vspace",
    "newpage",
    "clearpage",
    "noindent",
    "par",
    "newline",
];

/// Punteggio di rilevanza per portare in cima i comandi e gli elementi contestuali utili
/// rispetto alle migliaia di primitive interne restituite da texlab.
pub fn relevance_score(candidate: &CompletionCandidate) -> u32 {
    if e_macro_interna(candidate) {
        return 5;
    }
    match candidate.category {
        CompletionCategory::Citation
        | CompletionCategory::Label
        | CompletionCategory::Environment
        | CompletionCategory::File
        | CompletionCategory::Package => 100,
        CompletionCategory::Command | CompletionCategory::Other => {
            let base = nome_base_comando(&candidate.label);
            if COMANDI_FONDAMENTALI.contains(&base) {
                90
            } else if COMANDI_COMUNI.contains(&base) {
                75
            } else {
                50
            }
        }
    }
}

/// Rank di un'etichetta gia' normalizzata rispetto a un prefisso gia' normalizzato.
fn rank_normalizzato(etichetta: &str, prefisso: &str) -> Option<u8> {
    if prefisso.is_empty() || etichetta.starts_with(prefisso) {
        Some(0)
    } else if etichetta.contains(prefisso) {
        Some(1)
    } else {
        None
    }
}

impl CompletionCandidate {
    /// `Some(0)` se l'etichetta inizia con `prefix`, `Some(1)` se lo contiene, `None` altrimenti.
    /// Maiuscole e backslash iniziale sono ignorati. Prefisso vuoto: tutto combacia.
    pub fn match_rank(&self, prefix: &str) -> Option<u8> {
        rank_normalizzato(&normalizza(&self.label), &normalizza(prefix))
    }
}

/// Indici dei candidati che combaciano con `prefix`, ordinati per:
/// 1. qualita' del match (prima chi inizia con `prefix`, poi chi lo contiene);
/// 2. rilevanza (comandi comuni ed elementi contestuali prima delle primitive oscure);
/// 3. lunghezza del nome (`\section` prima di `\sectionmark`);
/// 4. ordine originale del server (stabile).
///
/// Le macro interne con `@` sono nascoste a meno che `prefix` non contenga `@`.
pub fn filter_candidates(candidates: &[CompletionCandidate], prefix: &str) -> Vec<usize> {
    let mostra_interne = prefix.contains('@');
    let p = normalizza(prefix);
    let mut trovati: Vec<(u8, Reverse<u32>, usize, usize)> = Vec::new();
    for (i, c) in candidates.iter().enumerate() {
        if !mostra_interne && e_macro_interna(c) {
            continue;
        }
        let l = normalizza(&c.label);
        if let Some(rank) = rank_normalizzato(&l, &p) {
            trovati.push((rank, Reverse(relevance_score(c)), l.len(), i));
        }
    }
    trovati.sort();
    trovati.into_iter().map(|(_, _, _, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(label: &str) -> CompletionCandidate {
        CompletionCandidate {
            label: label.to_string(),
            insert_text: label.to_string(),
            detail: None,
            category: CompletionCategory::Command,
            replace_from: None,
        }
    }

    fn con_categoria(label: &str, category: CompletionCategory) -> CompletionCandidate {
        CompletionCandidate {
            category,
            ..c(label)
        }
    }

    #[test]
    fn prefisso_vuoto_combacia_con_tutto() {
        assert_eq!(c("section").match_rank(""), Some(0));
        assert_eq!(c("section").match_rank("\\"), Some(0));
    }

    #[test]
    fn prefisso_sottostringa_e_nessun_match() {
        assert_eq!(c("\\section").match_rank("sec"), Some(0));
        assert_eq!(c("\\subsection").match_rank("sec"), Some(1));
        assert_eq!(c("\\label").match_rank("sec"), None);
    }

    #[test]
    fn maiuscole_e_backslash_ignorati() {
        assert_eq!(c("\\Section").match_rank("\\SEC"), Some(0));
    }

    #[test]
    fn filtro_ordina_prima_i_prefissi_e_i_comandi_comuni() {
        let tutti = vec![c("subsection"), c("sectionmark"), c("label"), c("section")];
        assert_eq!(filter_candidates(&tutti, "sec"), vec![3, 1, 0]);
    }

    #[test]
    fn macro_interne_con_chiocciola_nascoste_di_default() {
        let tutti = vec![c("@M"), c("@@input"), c("alpha"), c("above")];
        assert_eq!(filter_candidates(&tutti, "\\"), vec![2, 3]);
        assert_eq!(filter_candidates(&tutti, "\\@"), vec![0, 1]);
    }

    #[test]
    fn chiavi_con_chiocciola_non_sono_macro_interne() {
        let tutti = vec![
            con_categoria("rossi@2020", CompletionCategory::Citation),
            c("@M"),
        ];
        assert_eq!(filter_candidates(&tutti, ""), vec![0]);
        assert_eq!(relevance_score(&tutti[0]), 100);
        assert_eq!(relevance_score(&tutti[1]), 5);
    }

    #[test]
    fn comandi_fondamentali_battono_primitive_alfabetiche() {
        let tutti = vec![
            c("abovedisplayshortskip"),
            c("above"),
            c("begin"),
            c("section"),
            c("frac"),
        ];
        let ord = filter_candidates(&tutti, "\\");
        let nomi: Vec<&str> = ord.iter().map(|&i| tutti[i].label.as_str()).collect();
        assert_eq!(
            nomi,
            vec!["frac", "begin", "section", "above", "abovedisplayshortskip"]
        );
    }

    #[test]
    fn elementi_contestuali_in_cima() {
        let tutti = vec![
            c("section"),
            con_categoria("fig:a", CompletionCategory::Label),
        ];
        assert_eq!(filter_candidates(&tutti, ""), vec![1, 0]);
    }

    #[test]
    fn nome_base_senza_argomenti() {
        assert_eq!(nome_base_comando("\\section{}"), "section");
        assert_eq!(nome_base_comando("textbf[opt]"), "textbf");
        assert_eq!(nome_base_comando("\\frac"), "frac");
    }

    #[test]
    fn filtro_senza_risultati() {
        assert!(filter_candidates(&[c("a")], "zzz").is_empty());
        assert!(filter_candidates(&[], "a").is_empty());
    }

    #[test]
    fn etichette_delle_categorie() {
        assert_eq!(CompletionCategory::Command.tag(), "cmd");
        assert_eq!(CompletionCategory::Other.tag(), "");
    }
}

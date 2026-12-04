//! Candidati di autocompletamento, indipendenti dal protocollo LSP.
//! Le colonne sono 0-based, in byte dentro la riga (CONTRACTS.md §1).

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

impl CompletionCandidate {
    /// `Some(0)` se l'etichetta inizia con `prefix`, `Some(1)` se lo contiene, `None` altrimenti.
    /// Maiuscole e backslash iniziale sono ignorati. Prefisso vuoto: tutto combacia.
    pub fn match_rank(&self, prefix: &str) -> Option<u8> {
        let p = normalizza(prefix);
        if p.is_empty() {
            return Some(0);
        }
        let l = normalizza(&self.label);
        if l.starts_with(&p) {
            Some(0)
        } else if l.contains(&p) {
            Some(1)
        } else {
            None
        }
    }
}

/// Indici dei candidati che combaciano con `prefix`: prima i prefissi, poi le sottostringhe;
/// a parita' si mantiene l'ordine del server.
pub fn filter_candidates(candidates: &[CompletionCandidate], prefix: &str) -> Vec<usize> {
    let mut trovati: Vec<(u8, usize)> = candidates
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.match_rank(prefix).map(|r| (r, i)))
        .collect();
    trovati.sort_by_key(|(rank, _)| *rank);
    trovati.into_iter().map(|(_, i)| i).collect()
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
    fn filtro_ordina_prima_i_prefissi_in_modo_stabile() {
        let tutti = vec![c("subsection"), c("section"), c("label"), c("sectionmark")];
        assert_eq!(filter_candidates(&tutti, "sec"), vec![1, 3, 0]);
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

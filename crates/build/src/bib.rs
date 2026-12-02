//! Rilevamento della bibliografia e cache dell'impronta delle citazioni (funzioni pure).

use crate::log::log_richiede_biber;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::time::SystemTime;
use telchar_core::PostStep;

/// `<jobname>.bcf` contiene almeno una citazione per biber.
pub fn bcf_usa_biber(bcf: &str) -> bool {
    bcf.contains("<bcf:citekey")
}

/// `<jobname>.aux` richiede bibtex.
pub fn aux_usa_bibtex(aux: &str) -> bool {
    aux.contains("\\bibdata{") && aux.contains("\\bibstyle{")
}

/// Sceglie il post-step bibliografico dopo la prima passata. `None` = nessuno.
/// - biber: `.bcf` esistente con `<bcf:citekey`, oppure `.bcf` esistente e il log
///   della passata chiede `Please (re)run Biber`;
/// - bibtex: nessun `.bcf` valido e `.aux` con `\bibdata{` e `\bibstyle{`.
pub fn rileva_post_step(aux: Option<&str>, bcf: Option<&str>, log: &str) -> Option<PostStep> {
    if let Some(bcf) = bcf {
        if bcf_usa_biber(bcf) || log_richiede_biber(log) {
            return Some(PostStep::Biber);
        }
    }
    if aux.is_some_and(aux_usa_bibtex) {
        return Some(PostStep::Bibtex);
    }
    None
}

/// Il `.bbl` e' utilizzabile solo se contiene almeno una voce:
/// `\entry` (biblatex/biber) o `\bibitem` (bibtex). Mancante o vuoto = non valido.
pub fn bbl_valido(post: &PostStep, bbl: Option<&str>) -> bool {
    match (post, bbl) {
        (PostStep::Biber, Some(b)) => b.contains("\\entry"),
        (PostStep::Bibtex, Some(b)) => b.contains("\\bibitem"),
        _ => false,
    }
}

fn aggiungi_estensione(nome: &str) -> String {
    if nome.to_ascii_lowercase().ends_with(".bib") {
        nome.to_string()
    } else {
        format!("{nome}.bib")
    }
}

fn bib_da_aux(aux: &str) -> Vec<String> {
    aux.lines()
        .filter_map(|l| l.trim().strip_prefix("\\bibdata{"))
        .filter_map(|r| r.strip_suffix('}'))
        .flat_map(|elenco| elenco.split(','))
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(aggiungi_estensione)
        .collect()
}

fn bib_da_bcf(bcf: &str) -> Vec<String> {
    bcf.lines()
        .filter_map(|l| {
            let l = l.trim();
            if !l.starts_with("<bcf:datasource") {
                return None;
            }
            let inizio = l.find('>')? + 1;
            let fine = l.find("</bcf:datasource>")?;
            l.get(inizio..fine)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .collect()
}

/// File `.bib` dichiarati nel `.aux` (`\bibdata{}`) e nel `.bcf` (`<bcf:datasource>`), senza duplicati.
pub fn nomi_bib(aux: Option<&str>, bcf: Option<&str>) -> Vec<String> {
    let da_aux = aux.map(bib_da_aux).unwrap_or_default();
    let da_bcf = bcf.map(bib_da_bcf).unwrap_or_default();
    let mut nomi: Vec<String> = Vec::new();
    for nome in da_aux.into_iter().chain(da_bcf) {
        if !nomi.contains(&nome) {
            nomi.push(nome);
        }
    }
    nomi
}

/// Hash delle righe che determinano il `.bbl`: `<bcf:citekey` dal `.bcf` e
/// `\citation`, `\bibdata`, `\bibstyle` dal `.aux`.
pub fn hash_citazioni(aux: Option<&str>, bcf: Option<&str>) -> u64 {
    let mut h = DefaultHasher::new();

    "bcf".hash(&mut h);
    for riga in bcf
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("<bcf:citekey"))
    {
        riga.hash(&mut h);
    }

    "aux".hash(&mut h);
    for riga in aux.unwrap_or("").lines().map(str::trim_end).filter(|l| {
        l.starts_with("\\citation{") || l.starts_with("\\bibdata{") || l.starts_with("\\bibstyle{")
    }) {
        riga.hash(&mut h);
    }

    h.finish()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibStamp {
    pub path: PathBuf,
    pub modificato: Option<SystemTime>,
    pub dimensione: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuxFingerprint {
    pub citazioni: u64,
    pub bib: Vec<BibStamp>,
}

pub fn costruisci_impronta(
    aux: Option<&str>,
    bcf: Option<&str>,
    bib: Vec<BibStamp>,
) -> AuxFingerprint {
    AuxFingerprint {
        citazioni: hash_citazioni(aux, bcf),
        bib,
    }
}

/// `bibtex`/`biber` si saltano solo se il `.bbl` e' valido, l'impronta e' invariata
/// e il log non chiede esplicitamente di rilanciare biber (`forzato`).
pub fn deve_eseguire_bib(
    forzato: bool,
    bbl_valido: bool,
    nuova: &AuxFingerprint,
    precedente: Option<&AuxFingerprint>,
) -> bool {
    forzato || !(bbl_valido && precedente == Some(nuova))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    const AUX_BIBTEX: &str = "\\relax\n\\citation{knuth84}\n\\citation{lamport94}\n\\bibstyle{plain}\n\\bibdata{refs,altri.bib}\n";
    const AUX_BIBLATEX: &str = "\\relax\n\\abx@aux@cite{0}{knuth84}\n\\abx@aux@segm{0}{0}{knuth84}\n";
    const BCF: &str = "<bcf:controlfile>\n  <bcf:datasource type=\"file\" datatype=\"bibtex\" glob=\"false\">references.bib</bcf:datasource>\n  <bcf:citekey order=\"1\" intorder=\"1\">knuth84</bcf:citekey>\n</bcf:controlfile>\n";
    const BCF_VUOTO: &str = "<bcf:controlfile>\n  <bcf:datasource type=\"file\">references.bib</bcf:datasource>\n</bcf:controlfile>\n";
    const LOG_BIBER: &str = "Package biblatex Warning: Please (re)run Biber on the file:\n(biblatex)                main\n(biblatex)                and rerun LaTeX afterwards.\n";

    fn stamp(secondi: u64, dimensione: u64) -> BibStamp {
        BibStamp {
            path: PathBuf::from("refs.bib"),
            modificato: Some(UNIX_EPOCH + Duration::from_secs(secondi)),
            dimensione: Some(dimensione),
        }
    }

    fn impronta_bcf(bcf: &str, bib: Vec<BibStamp>) -> AuxFingerprint {
        costruisci_impronta(Some(AUX_BIBLATEX), Some(bcf), bib)
    }

    #[test]
    fn rileva_biber_con_citekey_nel_bcf() {
        assert!(bcf_usa_biber(BCF));
        assert_eq!(rileva_post_step(Some(AUX_BIBLATEX), Some(BCF), ""), Some(PostStep::Biber));
    }

    #[test]
    fn bcf_senza_citekey_non_attiva_biber() {
        assert!(!bcf_usa_biber(BCF_VUOTO));
        assert_eq!(rileva_post_step(Some("\\relax\n"), Some(BCF_VUOTO), ""), None);
    }

    #[test]
    fn il_log_attiva_biber_se_il_bcf_esiste() {
        assert_eq!(
            rileva_post_step(Some(AUX_BIBLATEX), Some(BCF_VUOTO), LOG_BIBER),
            Some(PostStep::Biber)
        );
    }

    #[test]
    fn il_log_non_attiva_biber_senza_bcf() {
        assert_eq!(rileva_post_step(Some(AUX_BIBLATEX), None, LOG_BIBER), None);
    }

    #[test]
    fn rileva_bibtex_con_bibdata_e_bibstyle() {
        assert_eq!(rileva_post_step(Some(AUX_BIBTEX), None, ""), Some(PostStep::Bibtex));
    }

    #[test]
    fn bibtex_se_il_bcf_non_e_valido() {
        assert_eq!(
            rileva_post_step(Some(AUX_BIBTEX), Some(BCF_VUOTO), ""),
            Some(PostStep::Bibtex)
        );
    }

    #[test]
    fn bibtex_richiede_entrambe_le_direttive() {
        assert!(!aux_usa_bibtex("\\bibdata{refs}\n"));
        assert!(!aux_usa_bibtex("\\bibstyle{plain}\n"));
        assert_eq!(rileva_post_step(Some("\\bibdata{refs}\n"), None, ""), None);
    }

    #[test]
    fn senza_file_nessun_post_step() {
        assert_eq!(rileva_post_step(None, None, ""), None);
    }

    #[test]
    fn biber_ha_la_precedenza_su_bibtex() {
        assert_eq!(
            rileva_post_step(Some(AUX_BIBTEX), Some(BCF), ""),
            Some(PostStep::Biber)
        );
    }

    #[test]
    fn bbl_biber_vuoto_vs_popolato() {
        assert!(!bbl_valido(&PostStep::Biber, None));
        assert!(!bbl_valido(&PostStep::Biber, Some("")));
        assert!(!bbl_valido(&PostStep::Biber, Some("\\begingroup\n\\endgroup\n")));
        assert!(bbl_valido(
            &PostStep::Biber,
            Some("\\begingroup\n\\entry{knuth84}{book}{}\n\\endentry\n\\endgroup\n")
        ));
    }

    #[test]
    fn bbl_bibtex_vuoto_vs_popolato() {
        assert!(!bbl_valido(&PostStep::Bibtex, None));
        assert!(!bbl_valido(&PostStep::Bibtex, Some("")));
        assert!(!bbl_valido(
            &PostStep::Bibtex,
            Some("\\begin{thebibliography}{}\n\\end{thebibliography}\n")
        ));
        assert!(bbl_valido(
            &PostStep::Bibtex,
            Some("\\begin{thebibliography}{1}\n\\bibitem{knuth84} D.~Knuth.\n\\end{thebibliography}\n")
        ));
    }

    #[test]
    fn bbl_di_un_altro_formato_non_e_valido() {
        assert!(!bbl_valido(&PostStep::Biber, Some("\\bibitem{x} Y.\n")));
        assert!(!bbl_valido(&PostStep::Bibtex, Some("\\entry{x}{book}{}\n")));
    }

    #[test]
    fn nomi_bib_da_aux_da_bcf_e_senza_duplicati() {
        assert_eq!(
            nomi_bib(Some(AUX_BIBTEX), None),
            vec!["refs.bib".to_string(), "altri.bib".to_string()]
        );
        assert_eq!(nomi_bib(None, Some(BCF)), vec!["references.bib".to_string()]);
        let aux = "\\bibdata{references}\n";
        assert_eq!(nomi_bib(Some(aux), Some(BCF)), vec!["references.bib".to_string()]);
        assert!(nomi_bib(None, None).is_empty());
    }

    #[test]
    fn hash_ignora_righe_non_bibliografiche_dell_aux() {
        let altro = format!("{AUX_BIBTEX}\\newlabel{{a}}{{{{1}}{{1}}}}\n");
        assert_eq!(
            hash_citazioni(Some(AUX_BIBTEX), None),
            hash_citazioni(Some(&altro), None)
        );
    }

    #[test]
    fn hash_cambia_con_le_citazioni_dell_aux() {
        let altro = AUX_BIBTEX.replace("knuth84", "altro84");
        assert_ne!(
            hash_citazioni(Some(AUX_BIBTEX), None),
            hash_citazioni(Some(&altro), None)
        );
    }

    #[test]
    fn hash_cambia_con_le_direttive_dell_aux() {
        let altro = AUX_BIBTEX.replace("{plain}", "{alpha}");
        assert_ne!(
            hash_citazioni(Some(AUX_BIBTEX), None),
            hash_citazioni(Some(&altro), None)
        );
        let altro = AUX_BIBTEX.replace("{refs,altri.bib}", "{refs}");
        assert_ne!(
            hash_citazioni(Some(AUX_BIBTEX), None),
            hash_citazioni(Some(&altro), None)
        );
    }

    #[test]
    fn hash_cambia_con_i_citekey_del_bcf() {
        let bcf2 = BCF.replace("knuth84", "altro84");
        assert_ne!(hash_citazioni(None, Some(BCF)), hash_citazioni(None, Some(&bcf2)));
        let bcf3 = BCF.replace(
            "</bcf:controlfile>",
            "  <bcf:citekey order=\"2\" intorder=\"2\">lamport94</bcf:citekey>\n</bcf:controlfile>",
        );
        assert_ne!(hash_citazioni(None, Some(BCF)), hash_citazioni(None, Some(&bcf3)));
    }

    #[test]
    fn hash_del_bcf_ignora_il_resto() {
        let bcf2 = BCF.replace("references.bib", "altro.bib");
        assert_eq!(hash_citazioni(None, Some(BCF)), hash_citazioni(None, Some(&bcf2)));
    }

    #[test]
    fn hash_combina_aux_e_bcf() {
        let solo_bcf = hash_citazioni(None, Some(BCF));
        let entrambi = hash_citazioni(Some(AUX_BIBTEX), Some(BCF));
        assert_ne!(solo_bcf, entrambi);
    }

    #[test]
    fn impronta_su_bcf_uguale_se_nulla_cambia() {
        assert_eq!(
            impronta_bcf(BCF, vec![stamp(10, 100)]),
            impronta_bcf(BCF, vec![stamp(10, 100)])
        );
    }

    #[test]
    fn impronta_su_bcf_cambia_con_i_citekey() {
        let bcf2 = BCF.replace("knuth84", "altro84");
        assert_ne!(
            impronta_bcf(BCF, vec![stamp(10, 100)]),
            impronta_bcf(&bcf2, vec![stamp(10, 100)])
        );
    }

    #[test]
    fn impronta_cambia_se_il_bib_viene_modificato() {
        let a = impronta_bcf(BCF, vec![stamp(10, 100)]);
        assert_ne!(a, impronta_bcf(BCF, vec![stamp(11, 100)]));
        assert_ne!(a, impronta_bcf(BCF, vec![stamp(10, 101)]));
    }

    #[test]
    fn salta_solo_con_bbl_valido_e_impronta_invariata() {
        let a = impronta_bcf(BCF, vec![stamp(10, 100)]);
        let b = impronta_bcf(BCF, vec![stamp(11, 100)]);
        assert!(!deve_eseguire_bib(false, true, &a, Some(&a)));
        assert!(deve_eseguire_bib(false, false, &a, Some(&a)));
        assert!(deve_eseguire_bib(false, true, &a, Some(&b)));
        assert!(deve_eseguire_bib(false, true, &a, None));
    }

    #[test]
    fn la_richiesta_esplicita_del_log_forza_l_esecuzione() {
        let a = impronta_bcf(BCF, vec![stamp(10, 100)]);
        assert!(deve_eseguire_bib(true, true, &a, Some(&a)));
    }
}

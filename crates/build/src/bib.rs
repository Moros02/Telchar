//! Rilevamento della bibliografia e cache dell'impronta delle citazioni (funzioni pure).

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
pub fn rileva_post_step(aux: Option<&str>, bcf: Option<&str>) -> Option<PostStep> {
    if bcf.is_some_and(bcf_usa_biber) {
        return Some(PostStep::Biber);
    }
    if aux.is_some_and(aux_usa_bibtex) {
        return Some(PostStep::Bibtex);
    }
    None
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

/// File `.bib` dichiarati nel `.aux` (bibtex) o nel `.bcf` (biber).
pub fn nomi_bib(post: &PostStep, aux: Option<&str>, bcf: Option<&str>) -> Vec<String> {
    match post {
        PostStep::Biber => bcf.map(bib_da_bcf).unwrap_or_default(),
        PostStep::Bibtex => aux.map(bib_da_aux).unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn hash_righe<'a>(righe: impl Iterator<Item = &'a str>) -> u64 {
    let mut h = DefaultHasher::new();
    for r in righe {
        r.hash(&mut h);
    }
    h.finish()
}

/// Hash delle sole righe che determinano il `.bbl`: citazioni, stile e sorgenti.
pub fn hash_citazioni(post: &PostStep, aux: Option<&str>, bcf: Option<&str>) -> u64 {
    match post {
        PostStep::Biber => hash_righe(
            bcf.unwrap_or("")
                .lines()
                .map(str::trim)
                .filter(|l| l.starts_with("<bcf:citekey") || l.starts_with("<bcf:datasource")),
        ),
        PostStep::Bibtex => hash_righe(aux.unwrap_or("").lines().map(str::trim_end).filter(|l| {
            l.starts_with("\\citation{")
                || l.starts_with("\\bibstyle{")
                || l.starts_with("\\bibdata{")
        })),
        _ => 0,
    }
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
    post: &PostStep,
    aux: Option<&str>,
    bcf: Option<&str>,
    bib: Vec<BibStamp>,
) -> AuxFingerprint {
    AuxFingerprint {
        citazioni: hash_citazioni(post, aux, bcf),
        bib,
    }
}

/// `bibtex`/`biber` si saltano solo se il `.bbl` esiste gia' e l'impronta e' invariata.
pub fn deve_eseguire_bib(
    bbl_esiste: bool,
    nuova: &AuxFingerprint,
    precedente: Option<&AuxFingerprint>,
) -> bool {
    !(bbl_esiste && precedente == Some(nuova))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    const AUX_BIBTEX: &str = "\\relax\n\\citation{knuth84}\n\\citation{lamport94}\n\\bibstyle{plain}\n\\bibdata{refs,altri.bib}\n";
    const BCF: &str = "<bcf:controlfile>\n  <bcf:datasource type=\"file\" datatype=\"bibtex\" glob=\"false\">references.bib</bcf:datasource>\n  <bcf:citekey order=\"1\" intorder=\"1\">knuth84</bcf:citekey>\n</bcf:controlfile>\n";
    const BCF_VUOTO: &str = "<bcf:controlfile>\n  <bcf:datasource type=\"file\">references.bib</bcf:datasource>\n</bcf:controlfile>\n";

    fn stamp(secondi: u64, dimensione: u64) -> BibStamp {
        BibStamp {
            path: PathBuf::from("refs.bib"),
            modificato: Some(UNIX_EPOCH + Duration::from_secs(secondi)),
            dimensione: Some(dimensione),
        }
    }

    #[test]
    fn rileva_biber_con_citekey() {
        assert_eq!(rileva_post_step(None, Some(BCF)), Some(PostStep::Biber));
    }

    #[test]
    fn bcf_senza_citekey_non_attiva_biber() {
        assert!(!bcf_usa_biber(BCF_VUOTO));
        assert_eq!(rileva_post_step(Some("\\relax\n"), Some(BCF_VUOTO)), None);
    }

    #[test]
    fn rileva_bibtex_con_bibdata_e_bibstyle() {
        assert_eq!(rileva_post_step(Some(AUX_BIBTEX), None), Some(PostStep::Bibtex));
    }

    #[test]
    fn bibtex_richiede_entrambe_le_direttive() {
        assert!(!aux_usa_bibtex("\\bibdata{refs}\n"));
        assert!(!aux_usa_bibtex("\\bibstyle{plain}\n"));
        assert_eq!(rileva_post_step(Some("\\bibdata{refs}\n"), None), None);
    }

    #[test]
    fn senza_file_nessun_post_step() {
        assert_eq!(rileva_post_step(None, None), None);
    }

    #[test]
    fn biber_ha_la_precedenza_su_bibtex() {
        assert_eq!(
            rileva_post_step(Some(AUX_BIBTEX), Some(BCF)),
            Some(PostStep::Biber)
        );
    }

    #[test]
    fn nomi_bib_da_aux_e_bcf() {
        assert_eq!(
            nomi_bib(&PostStep::Bibtex, Some(AUX_BIBTEX), None),
            vec!["refs.bib".to_string(), "altri.bib".to_string()]
        );
        assert_eq!(
            nomi_bib(&PostStep::Biber, None, Some(BCF)),
            vec!["references.bib".to_string()]
        );
        assert!(nomi_bib(&PostStep::Makeindex, Some(AUX_BIBTEX), Some(BCF)).is_empty());
    }

    #[test]
    fn hash_ignora_righe_non_bibliografiche() {
        let altro = format!("{AUX_BIBTEX}\\newlabel{{a}}{{{{1}}{{1}}}}\n");
        assert_eq!(
            hash_citazioni(&PostStep::Bibtex, Some(AUX_BIBTEX), None),
            hash_citazioni(&PostStep::Bibtex, Some(&altro), None)
        );
    }

    #[test]
    fn hash_cambia_con_le_citazioni() {
        let altro = AUX_BIBTEX.replace("knuth84", "altro84");
        assert_ne!(
            hash_citazioni(&PostStep::Bibtex, Some(AUX_BIBTEX), None),
            hash_citazioni(&PostStep::Bibtex, Some(&altro), None)
        );
        let bcf2 = BCF.replace("knuth84", "altro84");
        assert_ne!(
            hash_citazioni(&PostStep::Biber, None, Some(BCF)),
            hash_citazioni(&PostStep::Biber, None, Some(&bcf2))
        );
    }

    #[test]
    fn impronta_uguale_se_nulla_cambia() {
        let a = costruisci_impronta(&PostStep::Bibtex, Some(AUX_BIBTEX), None, vec![stamp(10, 100)]);
        let b = costruisci_impronta(&PostStep::Bibtex, Some(AUX_BIBTEX), None, vec![stamp(10, 100)]);
        assert_eq!(a, b);
    }

    #[test]
    fn impronta_cambia_se_il_bib_viene_modificato() {
        let a = costruisci_impronta(&PostStep::Bibtex, Some(AUX_BIBTEX), None, vec![stamp(10, 100)]);
        let mtime = costruisci_impronta(&PostStep::Bibtex, Some(AUX_BIBTEX), None, vec![stamp(11, 100)]);
        let size = costruisci_impronta(&PostStep::Bibtex, Some(AUX_BIBTEX), None, vec![stamp(10, 101)]);
        assert_ne!(a, mtime);
        assert_ne!(a, size);
    }

    #[test]
    fn salta_solo_con_bbl_e_impronta_invariata() {
        let a = costruisci_impronta(&PostStep::Bibtex, Some(AUX_BIBTEX), None, vec![stamp(10, 100)]);
        let b = costruisci_impronta(&PostStep::Bibtex, Some(AUX_BIBTEX), None, vec![stamp(11, 100)]);
        assert!(!deve_eseguire_bib(true, &a, Some(&a)));
        assert!(deve_eseguire_bib(false, &a, Some(&a)));
        assert!(deve_eseguire_bib(true, &a, Some(&b)));
        assert!(deve_eseguire_bib(true, &a, None));
    }
}

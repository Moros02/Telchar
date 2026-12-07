use crate::magic::parse_magic_comments;
use crate::paths::{normalize_path, resolve_in};
use crate::profile::Engine;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Project {
    /// File radice da compilare (puo' differire dal file aperto nell'editor).
    /// Sempre assoluto e normalizzato quando costruito con [`Project::new`].
    pub root: PathBuf,
}

impl Project {
    /// Normalizza la radice (lessicalmente): `Project::root` coincide cosi' con i percorsi
    /// dei buffer e con `Diagnostic.file`.
    pub fn new(root: PathBuf) -> Self {
        Self {
            root: normalize_path(&root),
        }
    }

    pub fn dir(&self) -> &Path {
        self.root
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
    }

    /// `true` se `file` sta dentro la cartella del progetto (sottocartelle incluse).
    pub fn contains(&self, file: &Path) -> bool {
        normalize_path(file).starts_with(self.dir())
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MagicComments {
    pub root: Option<PathBuf>,
    pub program: Option<Engine>,
    pub encoding: Option<String>,
}

/// Taglia la parte di riga dopo il primo `%` non preceduto da `\`.
fn senza_commento(riga: &str) -> &str {
    let mut backslash = false;
    for (i, c) in riga.char_indices() {
        if c == '%' && !backslash {
            return &riga[..i];
        }
        backslash = c == '\\' && !backslash;
    }
    riga
}

/// Il testo contiene un `\documentclass` fuori dai commenti? (= e' un file principale)
pub fn contiene_documentclass(testo: &str) -> bool {
    testo
        .lines()
        .any(|l| senza_commento(l).contains("\\documentclass"))
}

/// Radice di compilazione del file `file` (assoluta e normalizzata se `file` e' assoluto):
/// 1. `% !TeX root = ...` (relativo alla cartella del file);
/// 2. senza magic comment e senza `\documentclass`, se un progetto e' gia' aperto: la sua radice;
/// 3. altrimenti il file stesso.
pub fn risolvi_radice(file: &Path, testo: &str, radice_corrente: Option<&Path>) -> PathBuf {
    if let Some(r) = parse_magic_comments(testo).root {
        let cartella = file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        return resolve_in(cartella, &r);
    }
    if !contiene_documentclass(testo) {
        if let Some(corrente) = radice_corrente {
            return normalize_path(corrente);
        }
    }
    normalize_path(file)
}

/// File che il pannello progetto elenca: `.tex` e `.bib`.
pub fn is_project_source(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("tex") || e.eq_ignore_ascii_case("bib"))
}

/// Filtra (`.tex`/`.bib`), normalizza, toglie i doppioni e ordina: prima i file nella cartella
/// del progetto, poi le sottocartelle; a pari profondita' per percorso relativo (senza maiuscole).
pub fn ordina_sorgenti(files: Vec<PathBuf>, dir: &Path) -> Vec<PathBuf> {
    let dir = normalize_path(dir);
    let mut v: Vec<(usize, String, PathBuf)> = files
        .into_iter()
        .filter(|p| is_project_source(p))
        .map(|p| normalize_path(&p))
        .map(|p| {
            let rel = p.strip_prefix(&dir).unwrap_or(&p);
            let profondita = rel.components().count();
            let chiave = rel.to_string_lossy().replace('\\', "/").to_lowercase();
            (profondita, chiave, p)
        })
        .collect();
    v.sort();
    v.dedup();
    v.into_iter().map(|(_, _, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_normalizza_la_radice() {
        let p = Project::new(PathBuf::from("/tmp/doc/sez/../main.tex"));
        assert_eq!(p.root, PathBuf::from("/tmp/doc/main.tex"));
        assert_eq!(p.dir(), Path::new("/tmp/doc"));
    }

    #[test]
    fn dir_di_una_radice_senza_cartella() {
        assert_eq!(Project::new(PathBuf::from("main.tex")).dir(), Path::new("."));
    }

    #[test]
    fn contains_include_le_sottocartelle() {
        let p = Project::new(PathBuf::from("/tmp/doc/main.tex"));
        assert!(p.contains(Path::new("/tmp/doc/sez/a.tex")));
        assert!(p.contains(Path::new("/tmp/doc/./x.tex")));
        assert!(!p.contains(Path::new("/tmp/altro/a.tex")));
        assert!(!p.contains(Path::new("/tmp/doc/../altro/a.tex")));
    }

    #[test]
    fn documentclass_ignora_i_commenti() {
        assert!(contiene_documentclass("\\documentclass{article}\n"));
        assert!(contiene_documentclass("% x\n  \\documentclass[a4paper]{book}\n"));
        assert!(!contiene_documentclass("% \\documentclass{article}\n"));
        assert!(!contiene_documentclass("\\section{A}\n"));
        assert!(contiene_documentclass("50\\% \\documentclass{a}\n"));
        assert!(!contiene_documentclass("a \\\\% \\documentclass{a}\n"));
    }

    #[test]
    fn radice_senza_magic_e_il_file_stesso() {
        let f = Path::new("/tmp/doc/main.tex");
        assert_eq!(risolvi_radice(f, "\\documentclass{article}\n", None), f);
    }

    #[test]
    fn root_relativo_si_risolve_e_si_normalizza() {
        let f = Path::new("/tmp/doc/sez/intro.tex");
        assert_eq!(
            risolvi_radice(f, "% !TeX root = ../main.tex\n\\section{A}\n", None),
            PathBuf::from("/tmp/doc/main.tex")
        );
    }

    #[test]
    fn root_nella_stessa_cartella_e_assoluto() {
        assert_eq!(
            risolvi_radice(Path::new("/tmp/doc/cap1.tex"), "%!TEX root = main.tex\n", None),
            PathBuf::from("/tmp/doc/main.tex")
        );
    }

    #[test]
    fn magic_root_vince_sul_progetto_corrente() {
        assert_eq!(
            risolvi_radice(
                Path::new("/tmp/doc/c.tex"),
                "% !TeX root = main.tex\n",
                Some(Path::new("/tmp/altro/x.tex"))
            ),
            PathBuf::from("/tmp/doc/main.tex")
        );
    }

    #[test]
    fn file_incluso_senza_magic_segue_il_progetto_aperto() {
        let corrente = Path::new("/tmp/doc/main.tex");
        assert_eq!(
            risolvi_radice(Path::new("/tmp/doc/sez/a.tex"), "\\section{A}\n", Some(corrente)),
            corrente
        );
    }

    #[test]
    fn file_con_documentclass_non_segue_il_progetto() {
        let f = Path::new("/tmp/doc/altro.tex");
        assert_eq!(
            risolvi_radice(f, "\\documentclass{article}\n", Some(Path::new("/tmp/doc/main.tex"))),
            f
        );
    }

    #[test]
    fn senza_progetto_un_file_incluso_e_la_propria_radice() {
        let f = Path::new("/tmp/doc/a.tex");
        assert_eq!(risolvi_radice(f, "\\section{A}\n", None), f);
    }

    #[test]
    fn magic_oltre_le_prime_50_righe_si_ignora() {
        let mut testo = "\n".repeat(60);
        testo.push_str("% !TeX root = altro.tex\n");
        let f = Path::new("/tmp/doc/main.tex");
        assert_eq!(risolvi_radice(f, &testo, None), f);
    }

    #[test]
    fn sorgenti_del_progetto() {
        assert!(is_project_source(Path::new("a.tex")));
        assert!(is_project_source(Path::new("refs.BIB")));
        assert!(!is_project_source(Path::new("a.pdf")));
        assert!(!is_project_source(Path::new("tex")));
    }

    #[test]
    fn ordinamento_dei_sorgenti() {
        let dir = Path::new("/p");
        let v = ordina_sorgenti(
            vec![
                PathBuf::from("/p/sez/b.tex"),
                PathBuf::from("/p/refs.bib"),
                PathBuf::from("/p/Main.tex"),
                PathBuf::from("/p/img/a.png"),
                PathBuf::from("/p/./refs.bib"),
                PathBuf::from("/p/sez/a.tex"),
            ],
            dir,
        );
        assert_eq!(
            v,
            vec![
                PathBuf::from("/p/Main.tex"),
                PathBuf::from("/p/refs.bib"),
                PathBuf::from("/p/sez/a.tex"),
                PathBuf::from("/p/sez/b.tex"),
            ]
        );
    }
}

use crate::profile::Engine;
use crate::project::MagicComments;
use std::path::PathBuf;

/// Solo le prime righe del file possono contenere magic comments.
const MAX_RIGHE: usize = 50;

fn senza_prefisso_ci<'a>(s: &'a str, prefisso: &str) -> Option<&'a str> {
    let n = prefisso.len();
    match s.get(..n) {
        Some(p) if p.eq_ignore_ascii_case(prefisso) => Some(&s[n..]),
        _ => None,
    }
}

/// Pura. Legge `% !TeX root|program|encoding = valore` (compatibile con TeXstudio)
/// nelle prime 50 righe. Vince la prima occorrenza di ogni chiave.
pub fn parse_magic_comments(source: &str) -> MagicComments {
    let mut mc = MagicComments::default();

    for line in source.lines().take(MAX_RIGHE) {
        let Some(resto) = line.trim_start().strip_prefix('%') else {
            continue;
        };
        let Some(resto) = resto.trim_start().strip_prefix('!') else {
            continue;
        };
        let Some(resto) = senza_prefisso_ci(resto.trim_start(), "tex") else {
            continue;
        };
        let Some((chiave, valore)) = resto.split_once('=') else {
            continue;
        };
        let chiave = chiave.trim().to_ascii_lowercase();
        let valore = valore.trim();
        if valore.is_empty() {
            continue;
        }

        match chiave.as_str() {
            "root" => {
                if mc.root.is_none() {
                    mc.root = Some(PathBuf::from(valore));
                }
            }
            "program" | "ts-program" => {
                if mc.program.is_none() {
                    mc.program = Engine::from_name(valore);
                }
            }
            "encoding" => {
                if mc.encoding.is_none() {
                    mc.encoding = Some(valore.to_string());
                }
            }
            _ => {}
        }
    }

    mc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_e_root() {
        let mc = parse_magic_comments(
            "% !TeX program = xelatex\n% !TeX root = main.tex\n\\documentclass{article}\n",
        );
        assert_eq!(mc.program, Some(Engine::XeLatex));
        assert_eq!(mc.root, Some(PathBuf::from("main.tex")));
        assert_eq!(mc.encoding, None);
    }

    #[test]
    fn spazi_e_maiuscole() {
        let mc = parse_magic_comments("%!TEX   Program=LuaLaTeX\n  %  !tex root =  ../main.tex  \n");
        assert_eq!(mc.program, Some(Engine::LuaLatex));
        assert_eq!(mc.root, Some(PathBuf::from("../main.tex")));
    }

    #[test]
    fn spazio_dopo_il_punto_esclamativo() {
        let mc = parse_magic_comments("%! TeX program = pdflatex\n");
        assert_eq!(mc.program, Some(Engine::PdfLatex));
    }

    #[test]
    fn ts_program_ed_encoding() {
        let mc = parse_magic_comments("% !TEX TS-program = latexmk\n% !TeX encoding = UTF-8\n");
        assert_eq!(mc.program, Some(Engine::Latexmk));
        assert_eq!(mc.encoding.as_deref(), Some("UTF-8"));
    }

    #[test]
    fn programma_sconosciuto_e_ignorato() {
        let mc = parse_magic_comments("% !TeX program = foolatex\n");
        assert_eq!(mc.program, None);
    }

    #[test]
    fn vince_la_prima_occorrenza() {
        let mc = parse_magic_comments("% !TeX root = a.tex\n% !TeX root = b.tex\n");
        assert_eq!(mc.root, Some(PathBuf::from("a.tex")));
    }

    #[test]
    fn oltre_le_prime_50_righe_si_ignora() {
        let mut src = "\n".repeat(50);
        src.push_str("% !TeX program = xelatex\n");
        assert_eq!(parse_magic_comments(&src), MagicComments::default());
    }

    #[test]
    fn alla_riga_50_si_legge() {
        let mut src = "\n".repeat(49);
        src.push_str("% !TeX program = xelatex\n");
        assert_eq!(parse_magic_comments(&src).program, Some(Engine::XeLatex));
    }

    #[test]
    fn commenti_normali_e_senza_valore() {
        let mc = parse_magic_comments("% commento\n% !TeX root =\n% !TeX program\n\\input{x}\n");
        assert_eq!(mc, MagicComments::default());
    }
}

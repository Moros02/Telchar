use std::fmt;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Engine {
    PdfLatex,
    XeLatex,
    LuaLatex,
    Tectonic,
    Latexmk,
}

impl Engine {
    pub const ALL: [Engine; 5] = [
        Engine::PdfLatex,
        Engine::XeLatex,
        Engine::LuaLatex,
        Engine::Tectonic,
        Engine::Latexmk,
    ];

    pub fn program(&self) -> &'static str {
        match self {
            Engine::PdfLatex => "pdflatex",
            Engine::XeLatex => "xelatex",
            Engine::LuaLatex => "lualatex",
            Engine::Tectonic => "tectonic",
            Engine::Latexmk => "latexmk",
        }
    }

    /// Nome usato nei magic comments (`% !TeX program = xelatex`).
    pub fn from_name(nome: &str) -> Option<Engine> {
        match nome.trim().to_ascii_lowercase().as_str() {
            "pdflatex" => Some(Engine::PdfLatex),
            "xelatex" => Some(Engine::XeLatex),
            "lualatex" => Some(Engine::LuaLatex),
            "tectonic" => Some(Engine::Tectonic),
            "latexmk" => Some(Engine::Latexmk),
            _ => None,
        }
    }

    pub fn supports_synctex(&self) -> bool {
        true
    }

    pub fn supports_draftmode(&self) -> bool {
        matches!(self, Engine::PdfLatex | Engine::LuaLatex)
    }

    /// Motori che gestiscono da soli passate, bibliografia e rerun: una sola esecuzione.
    pub fn is_atomic(&self) -> bool {
        matches!(self, Engine::Tectonic | Engine::Latexmk)
    }
}

impl fmt::Display for Engine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let etichetta = match self {
            Engine::PdfLatex => "pdfLaTeX",
            Engine::XeLatex => "XeLaTeX",
            Engine::LuaLatex => "LuaLaTeX",
            Engine::Tectonic => "Tectonic",
            Engine::Latexmk => "latexmk",
        };
        write!(f, "{etichetta}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostStep {
    Bibtex,
    Biber,
    Makeindex,
    Custom { program: String, args: Vec<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preset {
    Final,
    Draft,
    Fast,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Final, Preset::Draft, Preset::Fast];

    pub fn name(&self) -> &'static str {
        match self {
            Preset::Final => "final",
            Preset::Draft => "draft",
            Preset::Fast => "fast",
        }
    }

    pub fn from_name(nome: &str) -> Option<Preset> {
        match nome.trim().to_ascii_lowercase().as_str() {
            "final" => Some(Preset::Final),
            "draft" => Some(Preset::Draft),
            "fast" => Some(Preset::Fast),
            _ => None,
        }
    }
}

impl fmt::Display for Preset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let etichetta = match self {
            Preset::Final => "Final",
            Preset::Draft => "Draft",
            Preset::Fast => "Fast",
        };
        write!(f, "{etichetta}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildProfile {
    pub name: String,
    pub preset: Preset,
    pub engine: Engine,
    pub extra_args: Vec<String>,
    /// Righe TeX iniettate prima di \input (solo motori della famiglia pdfTeX).
    pub inject_before_input: Vec<String>,
    pub output_dir: Option<PathBuf>,
    pub jobname: Option<String>,
    /// Timeout per ogni singolo passo.
    pub timeout_secs: u64,
}

impl BuildProfile {
    pub fn from_preset(preset: Preset) -> Self {
        Self {
            name: preset.name().to_string(),
            preset,
            engine: Engine::PdfLatex,
            extra_args: Vec::new(),
            inject_before_input: match preset {
                Preset::Draft => vec![r"\PassOptionsToPackage{draft}{graphicx}".to_string()],
                Preset::Final | Preset::Fast => Vec::new(),
            },
            output_dir: None,
            jobname: None,
            timeout_secs: match preset {
                Preset::Final => 120,
                Preset::Draft | Preset::Fast => 60,
            },
        }
    }

    pub fn builtin_final() -> Self {
        Self::from_preset(Preset::Final)
    }

    pub fn builtin_draft() -> Self {
        Self::from_preset(Preset::Draft)
    }

    pub fn builtin_fast() -> Self {
        Self::from_preset(Preset::Fast)
    }

    pub fn with_engine(mut self, engine: Engine) -> Self {
        self.engine = engine;
        self
    }

    /// Pipeline adattiva (bibliografia + rerun): solo `Final` con un motore TeX non atomico.
    pub fn is_adaptive(&self) -> bool {
        self.preset == Preset::Final && !self.engine.is_atomic()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_draft_inietta_graphicx_draft() {
        let p = BuildProfile::builtin_draft();
        assert_eq!(p.preset, Preset::Draft);
        assert_eq!(
            p.inject_before_input,
            vec![r"\PassOptionsToPackage{draft}{graphicx}".to_string()]
        );
    }

    #[test]
    fn preset_final_e_fast_non_iniettano() {
        assert!(BuildProfile::builtin_final().inject_before_input.is_empty());
        assert!(BuildProfile::builtin_fast().inject_before_input.is_empty());
    }

    #[test]
    fn solo_final_con_motore_tex_e_adattivo() {
        assert!(BuildProfile::builtin_final().is_adaptive());
        assert!(BuildProfile::builtin_final().with_engine(Engine::XeLatex).is_adaptive());
        assert!(BuildProfile::builtin_final().with_engine(Engine::LuaLatex).is_adaptive());
        assert!(!BuildProfile::builtin_final().with_engine(Engine::Tectonic).is_adaptive());
        assert!(!BuildProfile::builtin_final().with_engine(Engine::Latexmk).is_adaptive());
        assert!(!BuildProfile::builtin_draft().is_adaptive());
        assert!(!BuildProfile::builtin_fast().is_adaptive());
    }

    #[test]
    fn motori_atomici() {
        assert!(Engine::Tectonic.is_atomic());
        assert!(Engine::Latexmk.is_atomic());
        assert!(!Engine::PdfLatex.is_atomic());
    }

    #[test]
    fn nomi_motori_e_preset() {
        assert_eq!(Engine::from_name(" XeLaTeX "), Some(Engine::XeLatex));
        assert_eq!(Engine::from_name("foo"), None);
        for e in Engine::ALL {
            assert_eq!(Engine::from_name(e.program()), Some(e));
        }
        for p in Preset::ALL {
            assert_eq!(Preset::from_name(p.name()), Some(p));
        }
        assert_eq!(Preset::from_name("boh"), None);
    }
}

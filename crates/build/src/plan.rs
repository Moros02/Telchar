use std::path::{Path, PathBuf};
use telchar_core::{BuildArtifacts, BuildProfile, Engine, PostStep};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
}

fn cartella_lavoro(root: &Path) -> PathBuf {
    match root.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn nome_file(root: &Path) -> Option<String> {
    root.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// Tectonic non supporta `-jobname`: il nome e' sempre quello del file.
fn jobname_effettivo(profile: &BuildProfile) -> Option<&String> {
    if profile.engine == Engine::Tectonic {
        None
    } else {
        profile.jobname.as_ref()
    }
}

fn nome_job(root: &Path, profile: &BuildProfile) -> String {
    jobname_effettivo(profile).cloned().unwrap_or_else(|| {
        root.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    })
}

/// `max_print_line` evita che il log vada a capo a 79 colonne (invariante I3).
fn env_build() -> Vec<(String, String)> {
    vec![("max_print_line".to_string(), "1000".to_string())]
}

fn argomenti_tex(profile: &BuildProfile, file_name: &str) -> Vec<String> {
    let mut args = vec![
        "-interaction=nonstopmode".to_string(),
        "-file-line-error".to_string(),
    ];
    if profile.engine.supports_synctex() {
        args.push("-synctex=1".to_string());
    }
    args.extend(profile.extra_args.iter().cloned());
    if let Some(dir) = &profile.output_dir {
        args.push(format!("-output-directory={}", dir.display()));
    }
    if let Some(nome) = &profile.jobname {
        args.push(format!("-jobname={nome}"));
    }
    args.push(if profile.inject_before_input.is_empty() {
        file_name.to_string()
    } else {
        format!(
            "{}\\input{{{}}}",
            profile.inject_before_input.concat(),
            file_name
        )
    });
    args
}

fn argomenti_latexmk(profile: &BuildProfile, file_name: &str) -> Vec<String> {
    let mut args = vec![
        "-synctex=1".to_string(),
        "-interaction=nonstopmode".to_string(),
        "-file-line-error".to_string(),
        "-pdf".to_string(),
    ];
    if let Some(dir) = &profile.output_dir {
        args.push(format!("-outdir={}", dir.display()));
    }
    if let Some(nome) = &profile.jobname {
        args.push(format!("-jobname={nome}"));
    }
    args.extend(profile.extra_args.iter().cloned());
    args.push(file_name.to_string());
    args
}

fn argomenti_tectonic(profile: &BuildProfile, file_name: &str) -> Vec<String> {
    let mut args = vec!["--synctex".to_string(), "--keep-logs".to_string()];
    if let Some(dir) = &profile.output_dir {
        args.push("--outdir".to_string());
        args.push(dir.display().to_string());
    }
    args.extend(profile.extra_args.iter().cloned());
    args.push(file_name.to_string());
    args
}

/// Piano a priori: la prima (e, per i profili non adattivi e i motori atomici, unica)
/// esecuzione. Per `BuildProfile::is_adaptive` le passate successive e i post-step
/// si decidono a runtime con `comando_post` e `log::needs_rerun`.
pub fn plan(root: &Path, profile: &BuildProfile) -> Vec<CommandSpec> {
    let Some(file_name) = nome_file(root) else {
        return Vec::new();
    };
    let args = match profile.engine {
        Engine::Latexmk => argomenti_latexmk(profile, &file_name),
        Engine::Tectonic => argomenti_tectonic(profile, &file_name),
        Engine::PdfLatex | Engine::XeLatex | Engine::LuaLatex => argomenti_tex(profile, &file_name),
    };
    vec![CommandSpec {
        program: profile.engine.program().to_string(),
        args,
        env: env_build(),
        cwd: cartella_lavoro(root),
    }]
}

/// Comando di un post-step bibliografico/indice.
pub fn comando_post(root: &Path, profile: &BuildProfile, post: &PostStep) -> Option<CommandSpec> {
    nome_file(root)?;
    let job = nome_job(root, profile);
    let base = match &profile.output_dir {
        Some(d) => d.join(&job).to_string_lossy().into_owned(),
        None => job.clone(),
    };
    let (program, args) = match post {
        PostStep::Bibtex => ("bibtex".to_string(), vec![base]),
        PostStep::Biber => {
            let mut args = Vec::new();
            if let Some(d) = &profile.output_dir {
                args.push(format!("--input-directory={}", d.display()));
                args.push(format!("--output-directory={}", d.display()));
            }
            args.push(job.clone());
            ("biber".to_string(), args)
        }
        PostStep::Makeindex => ("makeindex".to_string(), vec![base]),
        PostStep::Custom { program, args } => (program.clone(), args.clone()),
    };
    Some(CommandSpec {
        program,
        args,
        env: env_build(),
        cwd: cartella_lavoro(root),
    })
}

/// Percorsi di output attesi, calcolati dallo stesso input di `plan`.
pub fn expected_artifacts(root: &Path, profile: &BuildProfile) -> BuildArtifacts {
    if profile.output_dir.is_none() && jobname_effettivo(profile).is_none() {
        return BuildArtifacts {
            pdf: root.with_extension("pdf"),
            log: root.with_extension("log"),
            synctex: root.with_extension("synctex.gz"),
            aux: root.with_extension("aux"),
            bcf: root.with_extension("bcf"),
            bbl: root.with_extension("bbl"),
        };
    }

    let cartella = cartella_lavoro(root);
    let base = match &profile.output_dir {
        Some(d) if d.is_absolute() => d.clone(),
        Some(d) => cartella.join(d),
        None => cartella,
    };
    let job = nome_job(root, profile);
    BuildArtifacts {
        pdf: base.join(format!("{job}.pdf")),
        log: base.join(format!("{job}.log")),
        synctex: base.join(format!("{job}.synctex.gz")),
        aux: base.join(format!("{job}.aux")),
        bcf: base.join(format!("{job}.bcf")),
        bbl: base.join(format!("{job}.bbl")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "/tmp/doc/main.tex";

    #[test]
    fn plan_final_pdflatex() {
        let specs = plan(Path::new(ROOT), &BuildProfile::builtin_final());
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].program, "pdflatex");
        assert_eq!(
            specs[0].args,
            vec![
                "-interaction=nonstopmode",
                "-file-line-error",
                "-synctex=1",
                "main.tex"
            ]
        );
        assert_eq!(specs[0].cwd, PathBuf::from("/tmp/doc"));
        assert!(specs[0]
            .env
            .contains(&("max_print_line".to_string(), "1000".to_string())));
    }

    #[test]
    fn plan_draft_inietta_prima_di_input() {
        let specs = plan(Path::new(ROOT), &BuildProfile::builtin_draft());
        assert_eq!(
            specs[0].args.last().unwrap(),
            r"\PassOptionsToPackage{draft}{graphicx}\input{main.tex}"
        );
    }

    #[test]
    fn plan_e_una_sola_esecuzione_per_ogni_preset_e_motore() {
        for preset in telchar_core::Preset::ALL {
            for motore in Engine::ALL {
                let p = BuildProfile::from_preset(preset).with_engine(motore);
                assert_eq!(plan(Path::new(ROOT), &p).len(), 1);
            }
        }
    }

    #[test]
    fn plan_usa_il_programma_del_motore() {
        let p = BuildProfile::builtin_final().with_engine(Engine::XeLatex);
        assert_eq!(plan(Path::new(ROOT), &p)[0].program, "xelatex");
        let p = BuildProfile::builtin_final().with_engine(Engine::LuaLatex);
        assert_eq!(plan(Path::new(ROOT), &p)[0].program, "lualatex");
    }

    #[test]
    fn plan_latexmk_e_atomico() {
        let p = BuildProfile::builtin_final().with_engine(Engine::Latexmk);
        let specs = plan(Path::new(ROOT), &p);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].program, "latexmk");
        assert!(specs[0].args.contains(&"-pdf".to_string()));
        assert_eq!(specs[0].args.last().unwrap(), "main.tex");
        assert!(specs[0]
            .env
            .contains(&("max_print_line".to_string(), "1000".to_string())));
    }

    #[test]
    fn plan_tectonic_e_atomico() {
        let p = BuildProfile::builtin_final().with_engine(Engine::Tectonic);
        let specs = plan(Path::new(ROOT), &p);
        assert_eq!(specs[0].program, "tectonic");
        assert_eq!(specs[0].args, vec!["--synctex", "--keep-logs", "main.tex"]);
    }

    #[test]
    fn plan_motori_atomici_ignorano_l_iniezione_draft() {
        for motore in [Engine::Latexmk, Engine::Tectonic] {
            let p = BuildProfile::builtin_draft().with_engine(motore);
            assert_eq!(plan(Path::new(ROOT), &p)[0].args.last().unwrap(), "main.tex");
        }
    }

    #[test]
    fn plan_con_output_dir_e_jobname() {
        let profile = BuildProfile {
            output_dir: Some(PathBuf::from("out")),
            jobname: Some("tesi".to_string()),
            ..BuildProfile::builtin_final()
        };
        let specs = plan(Path::new(ROOT), &profile);
        assert!(specs[0].args.contains(&"-output-directory=out".to_string()));
        assert!(specs[0].args.contains(&"-jobname=tesi".to_string()));

        let mk = BuildProfile {
            engine: Engine::Latexmk,
            ..profile
        };
        let specs = plan(Path::new(ROOT), &mk);
        assert!(specs[0].args.contains(&"-outdir=out".to_string()));
        assert!(specs[0].args.contains(&"-jobname=tesi".to_string()));
    }

    #[test]
    fn plan_senza_nome_file_e_vuoto() {
        assert!(plan(Path::new("/"), &BuildProfile::builtin_final()).is_empty());
        assert!(comando_post(Path::new("/"), &BuildProfile::builtin_final(), &PostStep::Bibtex).is_none());
    }

    #[test]
    fn comando_post_bibtex_e_biber() {
        let p = BuildProfile::builtin_final();
        let root = Path::new(ROOT);

        let b = comando_post(root, &p, &PostStep::Bibtex).unwrap();
        assert_eq!(b.program, "bibtex");
        assert_eq!(b.args, vec!["main"]);
        assert_eq!(b.cwd, PathBuf::from("/tmp/doc"));

        let b = comando_post(root, &p, &PostStep::Biber).unwrap();
        assert_eq!(b.program, "biber");
        assert_eq!(b.args, vec!["main"]);
        assert!(b
            .env
            .contains(&("max_print_line".to_string(), "1000".to_string())));
    }

    #[test]
    fn comando_post_con_output_dir() {
        let p = BuildProfile {
            output_dir: Some(PathBuf::from("out")),
            ..BuildProfile::builtin_final()
        };
        let root = Path::new(ROOT);

        let atteso = PathBuf::from("out").join("main").to_string_lossy().into_owned();
        assert_eq!(comando_post(root, &p, &PostStep::Bibtex).unwrap().args, vec![atteso]);
        assert_eq!(
            comando_post(root, &p, &PostStep::Biber).unwrap().args,
            vec!["--input-directory=out", "--output-directory=out", "main"]
        );
    }

    #[test]
    fn comando_post_personalizzato() {
        let post = PostStep::Custom {
            program: "makeglossaries".to_string(),
            args: vec!["main".to_string()],
        };
        let c = comando_post(Path::new(ROOT), &BuildProfile::builtin_final(), &post).unwrap();
        assert_eq!(c.program, "makeglossaries");
        assert_eq!(c.args, vec!["main"]);
    }

    #[test]
    fn artefatti_predefiniti() {
        let a = expected_artifacts(Path::new(ROOT), &BuildProfile::builtin_final());
        assert_eq!(a.pdf, PathBuf::from("/tmp/doc/main.pdf"));
        assert_eq!(a.log, PathBuf::from("/tmp/doc/main.log"));
        assert_eq!(a.synctex, PathBuf::from("/tmp/doc/main.synctex.gz"));
        assert_eq!(a.aux, PathBuf::from("/tmp/doc/main.aux"));
        assert_eq!(a.bcf, PathBuf::from("/tmp/doc/main.bcf"));
        assert_eq!(a.bbl, PathBuf::from("/tmp/doc/main.bbl"));
    }

    #[test]
    fn artefatti_con_output_dir_e_jobname() {
        let profile = BuildProfile {
            output_dir: Some(PathBuf::from("out")),
            jobname: Some("tesi".to_string()),
            ..BuildProfile::builtin_final()
        };
        let a = expected_artifacts(Path::new(ROOT), &profile);
        assert_eq!(a.pdf, PathBuf::from("/tmp/doc/out/tesi.pdf"));
        assert_eq!(a.log, PathBuf::from("/tmp/doc/out/tesi.log"));
        assert_eq!(a.synctex, PathBuf::from("/tmp/doc/out/tesi.synctex.gz"));
        assert_eq!(a.aux, PathBuf::from("/tmp/doc/out/tesi.aux"));
        assert_eq!(a.bcf, PathBuf::from("/tmp/doc/out/tesi.bcf"));
        assert_eq!(a.bbl, PathBuf::from("/tmp/doc/out/tesi.bbl"));
    }

    #[test]
    fn artefatti_con_output_dir_assoluto() {
        let profile = BuildProfile {
            output_dir: Some(PathBuf::from("/var/build")),
            ..BuildProfile::builtin_final()
        };
        let a = expected_artifacts(Path::new(ROOT), &profile);
        assert_eq!(a.pdf, PathBuf::from("/var/build/main.pdf"));
    }

    #[test]
    fn artefatti_tectonic_ignora_il_jobname() {
        let profile = BuildProfile {
            jobname: Some("tesi".to_string()),
            ..BuildProfile::builtin_final().with_engine(Engine::Tectonic)
        };
        let a = expected_artifacts(Path::new(ROOT), &profile);
        assert_eq!(a.pdf, PathBuf::from("/tmp/doc/main.pdf"));
    }
}

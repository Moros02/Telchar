//! Ricerca e avvio del language server.
//!
//! Stesse garanzie dell'invariante I2 (nessuna console su Windows, `kill_on_drop`): `telchar-build`
//! non e' una dipendenza consentita, quindi la creazione del sottoprocesso e' ripetuta qui.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::{Child, Command};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `texlab` -> `texlab.exe` su Windows.
pub fn executable_name(base: &str) -> String {
    if cfg!(windows) && !base.to_ascii_lowercase().ends_with(".exe") {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

/// Prima accanto all'eseguibile di Telchar (invariante I10), poi nelle cartelle del `PATH`.
pub fn find_program(
    base: &str,
    exe_dir: Option<&Path>,
    path_var: Option<&OsStr>,
) -> Option<PathBuf> {
    let nome = executable_name(base);
    if let Some(dir) = exe_dir {
        let candidato = dir.join(&nome);
        if candidato.is_file() {
            return Some(candidato);
        }
    }
    let path_var = path_var?;
    std::env::split_paths(path_var)
        .map(|d| d.join(&nome))
        .find(|c| c.is_file())
}

/// Avvia il server con stdin/stdout in pipe; stderr scartato (altrimenti un pipe pieno
/// bloccherebbe il server).
pub fn spawn(program: &Path, args: &[String]) -> std::io::Result<Child> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    cmd.spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cartella_temporanea(nome: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("telchar_lsp_{nome}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn nome_eseguibile_per_piattaforma() {
        let n = executable_name("texlab");
        if cfg!(windows) {
            assert_eq!(n, "texlab.exe");
            assert_eq!(executable_name("texlab.exe"), "texlab.exe");
        } else {
            assert_eq!(n, "texlab");
        }
    }

    #[test]
    fn accanto_all_eseguibile_ha_la_precedenza() {
        let accanto = cartella_temporanea("accanto");
        let nel_path = cartella_temporanea("nel_path");
        let nome = executable_name("telchar_finto_a");
        std::fs::write(accanto.join(&nome), b"").unwrap();
        std::fs::write(nel_path.join(&nome), b"").unwrap();
        let path_var = std::env::join_paths([&nel_path]).unwrap();

        let trovato = find_program("telchar_finto_a", Some(&accanto), Some(&path_var));
        assert_eq!(trovato, Some(accanto.join(&nome)));

        let _ = std::fs::remove_dir_all(&accanto);
        let _ = std::fs::remove_dir_all(&nel_path);
    }

    #[test]
    fn ripiega_sul_path() {
        let vuota = cartella_temporanea("vuota");
        let nel_path = cartella_temporanea("path2");
        let nome = executable_name("telchar_finto_b");
        std::fs::write(nel_path.join(&nome), b"").unwrap();
        let path_var = std::env::join_paths([PathBuf::from("/telchar_inesistente"), nel_path.clone()])
            .unwrap();

        let trovato = find_program("telchar_finto_b", Some(&vuota), Some(&path_var));
        assert_eq!(trovato, Some(nel_path.join(&nome)));

        let _ = std::fs::remove_dir_all(&vuota);
        let _ = std::fs::remove_dir_all(&nel_path);
    }

    #[test]
    fn non_trovato() {
        assert_eq!(find_program("telchar_non_esiste_zzz", None, None), None);
        let path_var = std::env::join_paths([PathBuf::from("/telchar_inesistente")]).unwrap();
        assert_eq!(
            find_program("telchar_non_esiste_zzz", None, Some(&path_var)),
            None
        );
    }
}

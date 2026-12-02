//! Esecuzione del CLI `synctex` senza finestre console, con stdin chiuso e `kill_on_drop`
//! (stesse garanzie dell'invariante I2; `telchar-build` non e' una dipendenza consentita).

use crate::SyncTexError;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const TIMEOUT: Duration = Duration::from_secs(15);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
const NOME_PROGRAMMA: &str = "synctex.exe";
#[cfg(not(windows))]
const NOME_PROGRAMMA: &str = "synctex";

/// `synctex` accanto all'eseguibile (invariante I10) se esiste, altrimenti dal `PATH`.
pub(crate) fn programma_in(cartella_exe: Option<&Path>) -> PathBuf {
    if let Some(dir) = cartella_exe {
        let candidato = dir.join(NOME_PROGRAMMA);
        if candidato.is_file() {
            return candidato;
        }
    }
    PathBuf::from(NOME_PROGRAMMA)
}

fn programma() -> PathBuf {
    let exe = std::env::current_exe().ok();
    programma_in(exe.as_deref().and_then(Path::parent))
}

pub(crate) async fn esegui(args: &[String], cwd: Option<&Path>) -> Result<String, SyncTexError> {
    let programma = programma();
    let mut cmd = Command::new(&programma);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let uscita = match tokio::time::timeout(TIMEOUT, cmd.output()).await {
        Err(_) => return Err(SyncTexError::Io("timeout di synctex".into())),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(SyncTexError::NotAvailable(format!(
                "{} non trovato accanto all'eseguibile né nel PATH",
                programma.display()
            )))
        }
        Ok(Err(e)) => return Err(SyncTexError::Io(e.to_string())),
        Ok(Ok(o)) => o,
    };

    let stdout = String::from_utf8_lossy(&uscita.stdout).into_owned();
    if stdout.trim().is_empty() && !uscita.status.success() {
        let stderr = String::from_utf8_lossy(&uscita.stderr);
        return Err(SyncTexError::Io(stderr.trim().to_string()));
    }
    Ok(stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn senza_cartella_usa_il_path() {
        assert_eq!(programma_in(None), PathBuf::from(NOME_PROGRAMMA));
    }

    #[test]
    fn cartella_senza_il_binario_ripiega_sul_path() {
        let dir = Path::new("/telchar_cartella_inesistente");
        assert_eq!(programma_in(Some(dir)), PathBuf::from(NOME_PROGRAMMA));
    }

    #[test]
    fn binario_accanto_all_eseguibile_ha_la_precedenza() {
        let dir = std::env::temp_dir().join("telchar_synctex_test_bin");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(NOME_PROGRAMMA);
        std::fs::write(&file, b"").unwrap();
        assert_eq!(programma_in(Some(&dir)), file);
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }
}

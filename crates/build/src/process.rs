use std::process::Stdio;
use tokio::process::Command;

/// Unico punto in cui si creano i sottoprocessi (pdflatex, bibtex, biber, latexmk, taskkill...).
/// Garantisce: nessuna console su Windows, stdin chiuso, processo ucciso se il
/// future viene abbandonato (es. timeout), un gruppo di processi dedicato su Unix.
pub fn comando(programma: &str) -> Command {
    let mut cmd = Command::new(programma);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    // CREATE_NO_WINDOW: evita il lampo di console quando l'app e' in modalita' "windows".
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    // Ogni processo guida un proprio gruppo: la cancellazione termina l'intero albero.
    #[cfg(unix)]
    cmd.process_group(0);

    cmd
}

/// Termina il processo `pid` e tutti i suoi discendenti.
/// Windows: `taskkill /T /F`. Unix: SIGKILL all'intero gruppo di processi.
pub async fn termina_albero(pid: u32) {
    #[cfg(windows)]
    {
        let pid = pid.to_string();
        let _ = comando("taskkill")
            .args(["/PID", pid.as_str(), "/T", "/F"])
            .output()
            .await;
    }

    #[cfg(unix)]
    {
        // SAFETY: kill(2) con pid negativo segnala un gruppo di processi e non tocca la memoria.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
}

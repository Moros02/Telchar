//! Gestione della shell persistente integrata nel pannello inferiore e sanitizzazione ANSI.

use crate::app::{Message, Telchar, TerminaleEvent, TerminaleMessage};
use iced::futures::stream::{self, Stream};
use iced::widget::text_editor::{self, Action, Motion};
use iced::Task;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};

/// Limite massimo di caratteri mantenuti nel buffer testuale del terminale.
const MAX_CARATTERI_TERMINALE: usize = 200_000;

/// Rimuove sequenze di escape ANSI (CSI, OSC, escape brevi) e normalizza i ritorni a capo
/// affinche' l'output di processi e shell sia leggibile e sicuro dentro `text_editor::Content`.
pub(crate) fn pulisci_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.peek().copied() {
                // CSI: ESC [ <parametri 0x30..=0x3F> <intermedi 0x20..=0x2F> <finale 0x40..=0x7E>
                Some('[') => {
                    chars.next();
                    while let Some(&next) = chars.peek() {
                        chars.next();
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                // OSC: ESC ] ... (terminato da BEL '\x07' o ST 'ESC \\')
                Some(']') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\x07' {
                            break;
                        }
                        if next == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                // Altra sequenza ESC a 2 byte (es. ESC ( B, ESC =, ESC >)
                Some('(') | Some(')') | Some('*') | Some('+') => {
                    chars.next();
                    chars.next();
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            },
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                    out.push('\n');
                }
            }
            '\n' | '\t' => out.push(c),
            // Scarta altri caratteri di controllo C0 (BEL, BS, ecc.)
            c if (c as u32) < 0x20 || c == '\x7f' => {}
            _ => out.push(c),
        }
    }

    out
}

fn flusso_eventi(
    rx: mpsc::UnboundedReceiver<TerminaleEvent>,
) -> impl Stream<Item = TerminaleEvent> {
    stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|e| (e, rx)) })
}

/// Rileva il programma e gli argomenti della shell di sistema.
fn comando_shell() -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        let shell = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string());
        (shell, Vec::new())
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        (shell, Vec::new())
    }
}

/// Legge continuamente da uno stream asincrono decodificando UTF-8 anche se un carattere
/// multi-byte viene spezzato tra due letture consecutive.
async fn inoltra_stream<R: AsyncRead + Unpin>(
    mut reader: R,
    tx: mpsc::UnboundedSender<TerminaleEvent>,
) {
    let mut buf = [0u8; 4096];
    let mut pendenti: Vec<u8> = Vec::new();

    loop {
        match reader.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => {
                pendenti.extend_from_slice(&buf[..n]);
                let mut valid_up_to = 0;
                loop {
                    match std::str::from_utf8(&pendenti[valid_up_to..]) {
                        Ok(s) => {
                            valid_up_to += s.len();
                            break;
                        }
                        Err(e) => {
                            valid_up_to += e.valid_up_to();
                            match e.error_len() {
                                Some(len) => {
                                    // Byte non valido: sostituisci e avanza
                                    let testo = String::from_utf8_lossy(
                                        &pendenti[..valid_up_to + len],
                                    )
                                    .into_owned();
                                    let _ = tx.send(TerminaleEvent::Output(testo));
                                    pendenti.drain(..valid_up_to + len);
                                    valid_up_to = 0;
                                }
                                None => {
                                    // Sequenza UTF-8 incompleta a fine chunk: attendi il prossimo
                                    break;
                                }
                            }
                        }
                    }
                }
                if valid_up_to > 0 {
                    let testo =
                        String::from_utf8_lossy(&pendenti[..valid_up_to]).into_owned();
                    let _ = tx.send(TerminaleEvent::Output(testo));
                    pendenti.drain(..valid_up_to);
                }
            }
            Err(err) => {
                let _ = tx.send(TerminaleEvent::Errore(format!(
                    "Errore lettura output shell: {err}"
                )));
                break;
            }
        }
    }

    if !pendenti.is_empty() {
        let testo = String::from_utf8_lossy(&pendenti).into_owned();
        let _ = tx.send(TerminaleEvent::Output(testo));
    }
}

async fn esegui_shell_persistente(
    cwd: Option<PathBuf>,
    mut stdin_rx: mpsc::UnboundedReceiver<String>,
    mut kill_rx: oneshot::Receiver<()>,
    evt_tx: mpsc::UnboundedSender<TerminaleEvent>,
) {
    let (programma, args) = comando_shell();
    let mut cmd = Command::new(&programma);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    if let Some(dir) = cwd {
        if dir.is_dir() {
            cmd.current_dir(dir);
        }
    }

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let _ = evt_tx.send(TerminaleEvent::Errore(format!(
                "Impossibile avviare '{programma}': {err}"
            )));
            return;
        }
    };

    if let Some(stdout) = child.stdout.take() {
        let tx_out = evt_tx.clone();
        tokio::spawn(async move {
            inoltra_stream(stdout, tx_out).await;
        });
    }

    if let Some(stderr) = child.stderr.take() {
        let tx_err = evt_tx.clone();
        tokio::spawn(async move {
            inoltra_stream(stderr, tx_err).await;
        });
    }

    if let Some(mut stdin) = child.stdin.take() {
        tokio::spawn(async move {
            while let Some(riga) = stdin_rx.recv().await {
                #[cfg(windows)]
                let payload = format!("{riga}\r\n");
                #[cfg(not(windows))]
                let payload = format!("{riga}\n");

                if stdin.write_all(payload.as_bytes()).await.is_err() {
                    break;
                }
                let _ = stdin.flush().await;
            }
        });
    }

    tokio::select! {
        stato = child.wait() => {
            match stato {
                Ok(status) => {
                    let _ = evt_tx.send(TerminaleEvent::Terminato(status.code()));
                }
                Err(err) => {
                    let _ = evt_tx.send(TerminaleEvent::Errore(format!(
                        "Errore attesa processo shell: {err}"
                    )));
                }
            }
        }
        _ = &mut kill_rx => {
            #[cfg(windows)]
            if let Some(pid) = child.id() {
                        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
            }
            let _ = child.kill().await;
        }
    }
}

fn tronca_se_necessario(buffer: &mut String) {
    if buffer.len() <= MAX_CARATTERI_TERMINALE {
        return;
    }
    let eccesso = buffer.len() - MAX_CARATTERI_TERMINALE;
    let mut inizio = eccesso;
    while inizio < buffer.len() && !buffer.is_char_boundary(inizio) {
        inizio += 1;
    }
    if let Some(pos_newline) = buffer[inizio..].find('\n') {
        inizio += pos_newline + 1;
    }
    buffer.drain(..inizio);
}

impl Telchar {
    fn aggiungi_output_terminale(&mut self, testo: &str) {
        self.terminale.buffer.push_str(testo);
        tronca_se_necessario(&mut self.terminale.buffer);
        self.terminale.contenuto = text_editor::Content::with_text(&self.terminale.buffer);
        self.terminale
            .contenuto
            .perform(Action::Move(Motion::DocumentEnd));
    }

    fn arresta_processo_terminale(&mut self) {
        self.terminale.generazione += 1;
        self.terminale.stdin_tx = None;
        if let Some(kill_tx) = self.terminale.kill_tx.take() {
            let _ = kill_tx.send(());
        }
        self.terminale.attivo = false;
    }

    /// Avvia una nuova istanza della shell persistente nella cartella del progetto/file corrente.
    pub(crate) fn avvia_terminale(&mut self) -> Task<Message> {
        self.arresta_processo_terminale();

        let generazione = self.terminale.generazione;
        let (stdin_tx, stdin_rx) = mpsc::unbounded_channel();
        let (kill_tx, kill_rx) = oneshot::channel();
        let (evt_tx, evt_rx) = mpsc::unbounded_channel();

        self.terminale.attivo = true;
        self.terminale.stdin_tx = Some(stdin_tx);
        self.terminale.kill_tx = Some(kill_tx);

        if self.terminale.buffer.is_empty() {
            let (programma, _) = comando_shell();
            let dir_label = self
                .cartella_base()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "cartella corrente".to_string());
            self.aggiungi_output_terminale(&format!(
                "[Shell avviata: {programma} in {dir_label}]\n"
            ));
        }

        let cwd = self.cartella_base();
        tokio::spawn(async move {
            esegui_shell_persistente(cwd, stdin_rx, kill_rx, evt_tx).await;
        });

        Task::run(flusso_eventi(evt_rx), move |evento| {
            Message::Terminale(TerminaleMessage::Evento(generazione, evento))
        })
    }

    /// Termina il processo della shell persistente lasciando visibile il buffer corrente.
    pub(crate) fn termina_terminale(&mut self) {
        if !self.terminale.attivo && self.terminale.kill_tx.is_none() {
            return;
        }
        self.arresta_processo_terminale();
        self.aggiungi_output_terminale("\n[Terminale terminato]\n");
    }

    /// Arresta la shell corrente, pulisce il buffer e avvia una nuova istanza.
    pub(crate) fn riavvia_terminale(&mut self) -> Task<Message> {
        self.arresta_processo_terminale();
        self.terminale.buffer.clear();
        self.terminale.contenuto = text_editor::Content::new();
        self.avvia_terminale()
    }

    /// Svuota l'area testuale del terminale senza interrompere la shell in esecuzione.
    pub(crate) fn pulisci_terminale(&mut self) {
        self.terminale.buffer.clear();
        self.terminale.contenuto = text_editor::Content::new();
    }

    pub(crate) fn update_terminale(&mut self, messaggio: TerminaleMessage) -> Task<Message> {
        match messaggio {
            TerminaleMessage::Action(azione) => {
                // Invariante I7: l'area output del terminale e' selezionabile/copiabile ma read-only.
                if !matches!(azione, Action::Edit(_)) {
                    self.terminale.contenuto.perform(azione);
                }
                Task::none()
            }
            TerminaleMessage::InputChanged(testo) => {
                self.terminale.input = testo;
                Task::none()
            }
            TerminaleMessage::InviaComando => {
                let comando = std::mem::take(&mut self.terminale.input);
                let task_avvio = if !self.terminale.attivo || self.terminale.stdin_tx.is_none() {
                    self.avvia_terminale()
                } else {
                    Task::none()
                };

                #[cfg(not(windows))]
                {
                    self.aggiungi_output_terminale(&format!("$ {comando}\n"));
                }

                if let Some(tx) = &self.terminale.stdin_tx {
                    if tx.send(comando).is_err() {
                        self.terminale.attivo = false;
                        self.terminale.stdin_tx = None;
                        self.aggiungi_output_terminale(
                            "\n[Impossibile inviare il comando: terminale chiuso]\n",
                        );
                    }
                }
                task_avvio
            }
            TerminaleMessage::Evento(generazione, evento) => {
                if generazione != self.terminale.generazione {
                    return Task::none();
                }
                match evento {
                    TerminaleEvent::Output(chunk) => {
                        let pulito = pulisci_ansi(&chunk);
                        if !pulito.is_empty() {
                            self.aggiungi_output_terminale(&pulito);
                        }
                    }
                    TerminaleEvent::Terminato(codice) => {
                        self.terminale.attivo = false;
                        self.terminale.stdin_tx = None;
                        self.terminale.kill_tx = None;
                        let dettaglio = codice
                            .map(|c| format!("codice {c}"))
                            .unwrap_or_else(|| "segnale".to_string());
                        self.aggiungi_output_terminale(&format!(
                            "\n[Processo shell terminato ({dettaglio})]\n"
                        ));
                    }
                    TerminaleEvent::Errore(err) => {
                        self.terminale.attivo = false;
                        self.terminale.stdin_tx = None;
                        self.terminale.kill_tx = None;
                        self.aggiungi_output_terminale(&format!("\n[Errore terminale: {err}]\n"));
                    }
                }
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulizia_sequenze_ansi_csi_e_osc() {
        let grezzo = "\x1b]0;Titolo Terminale\x07\x1b[1;32mOk:\x1b[0m compilazione completata\r\n";
        assert_eq!(pulisci_ansi(grezzo), "Ok: compilazione completata\n");
    }

    #[test]
    fn pulizia_preserva_unicode_e_tab() {
        let testo = "Riga 1:\taccenti àèéìòù «virgolette»\r\nRiga 2\x07";
        assert_eq!(
            pulisci_ansi(testo),
            "Riga 1:\taccenti àèéìòù «virgolette»\nRiga 2"
        );
    }

    #[test]
    fn pulizia_gestisce_escape_troncato() {
        assert_eq!(pulisci_ansi("abc\x1b"), "abc");
        assert_eq!(pulisci_ansi("abc\x1b[31"), "abc");
    }
}

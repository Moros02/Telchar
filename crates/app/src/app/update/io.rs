use crate::app::{IoMessage, Message, SalvatiProgetto, Telchar};
use crate::dialogs;
use crate::io::{leggi, scrivi, IoError};
use iced::Task;
use std::path::{Path, PathBuf};
use telchar_core::{ordina_sorgenti, risolvi_radice};

/// Profondita' massima della scansione del progetto (cartella del progetto = 0).
const PROFONDITA_SCANSIONE: usize = 4;

// --- Funzioni pure ---

/// PDF atteso accanto alla radice di compilazione (profili predefiniti: nessun
/// `-output-directory` ne' `-jobname`).
pub(crate) fn pdf_atteso(radice: &Path) -> PathBuf {
    radice.with_extension("pdf")
}

/// Cartelle che la scansione salta: nascoste (`.git`...) e le piu' comuni di dipendenze.
fn cartella_da_saltare(nome: &str) -> bool {
    nome.starts_with('.') || matches!(nome, "node_modules" | "target")
}

fn scansiona(dir: &Path, profondita: usize, out: &mut Vec<PathBuf>) {
    let Ok(voci) = std::fs::read_dir(dir) else {
        return;
    };
    for voce in voci.flatten() {
        let path = voce.path();
        let Ok(tipo) = voce.file_type() else { continue };
        if tipo.is_dir() {
            let nome = voce.file_name();
            if profondita < PROFONDITA_SCANSIONE && !cartella_da_saltare(&nome.to_string_lossy()) {
                scansiona(&path, profondita + 1, out);
            }
        } else {
            out.push(path);
        }
    }
}

/// `.tex`/`.bib` sotto `dir` (ordinati: vedi `ordina_sorgenti`). Gira su un thread dedicato.
pub(crate) async fn elenca_sorgenti(dir: PathBuf) -> Vec<PathBuf> {
    tokio::task::spawn_blocking(move || {
        let mut trovati = Vec::new();
        scansiona(&dir, 0, &mut trovati);
        ordina_sorgenti(trovati, &dir)
    })
    .await
    .unwrap_or_default()
}

// --- Operazioni asincrone composte (dialogo + file system) ---

async fn apri() -> Result<(PathBuf, String), IoError> {
    let path = dialogs::scegli_file_da_aprire()
        .await
        .ok_or(IoError::Annullato)?;
    let testo = leggi(&path).await?;
    Ok((path, testo))
}

pub(crate) async fn salva(
    path_esistente: Option<PathBuf>,
    testo: String,
) -> Result<PathBuf, IoError> {
    let path = match path_esistente {
        Some(p) => p,
        None => dialogs::scegli_file_da_salvare()
            .await
            .ok_or(IoError::Annullato)?,
    };
    scrivi(&path, testo).await?;
    Ok(path)
}

/// Salva prima gli altri buffer modificati del progetto, poi quello attivo (che puo' chiedere
/// il percorso). Se un salvataggio fallisce ci si ferma: la build non parte.
pub(crate) async fn salva_progetto(
    attivo: Option<PathBuf>,
    testo: String,
    altri: Vec<(PathBuf, String)>,
) -> Result<SalvatiProgetto, IoError> {
    let mut salvati = Vec::with_capacity(altri.len());
    for (path, testo) in altri {
        scrivi(&path, testo).await?;
        salvati.push(path);
    }
    let attivo = salva(attivo, testo).await?;
    Ok(SalvatiProgetto {
        attivo,
        altri: salvati,
    })
}

impl Telchar {
    pub(crate) fn apri_file(&self) -> Task<Message> {
        Task::perform(apri(), |r| Message::Io(IoMessage::FileAperto(r)))
    }

    pub(crate) fn salva_file(&mut self) -> Task<Message> {
        let testo = self.contenuto.text();
        // Ricorda cio' che stiamo per scrivere: l'evento del watcher non e' una modifica esterna.
        if let Some(p) = &self.file_corrente {
            self.registro_fs.registra_scrittura(p, &testo);
        }
        Task::perform(salva(self.file_corrente.clone(), testo), |r| {
            Message::Io(IoMessage::FileSalvato(r))
        })
    }

    /// Dopo un salvataggio del buffer attivo: stato, scheda, server LSP, progetto.
    pub(crate) fn dopo_salvataggio_attivo(&mut self, path: PathBuf) -> Task<Message> {
        self.stato = path.display().to_string();
        self.file_corrente = Some(path.clone());
        self.modificato = false;
        self.conflitti.retain(|c| c.path != path);
        self.lsp_dopo_salvataggio(&path);
        if self.progetto.is_none() {
            let radice = risolvi_radice(&path, &self.contenuto.text(), None);
            return self.imposta_progetto(radice);
        }
        Task::none()
    }

    pub(crate) fn update_io(&mut self, messaggio: IoMessage) -> Task<Message> {
        match messaggio {
            IoMessage::FileAperto(Ok((path, testo))) => self.apri_in_scheda(path, testo),
            IoMessage::FileAperto(Err(IoError::Annullato)) => {
                self.riga_pendente = None;
                Task::none()
            }
            IoMessage::FileAperto(Err(e)) => {
                self.riga_pendente = None;
                self.stato = e.to_string();
                Task::none()
            }
            IoMessage::FileSalvato(Ok(path)) => self.dopo_salvataggio_attivo(path),
            IoMessage::FileSalvato(Err(IoError::Annullato)) => Task::none(),
            IoMessage::FileSalvato(Err(e)) => {
                self.stato = e.to_string();
                Task::none()
            }
            IoMessage::SalvatoPerCompilare(id, risultato) => {
                self.salvato_per_compilare(id, risultato)
            }
            altro @ (IoMessage::Fs(_)
            | IoMessage::FsDebounce(..)
            | IoMessage::FsSorgenteLetto(..)
            | IoMessage::FsPdfLetto(..)
            | IoMessage::ElencoProgetto(_)
            | IoMessage::ConfigProgetto(_)) => self.update_fs(altro),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_atteso_accanto_alla_radice() {
        assert_eq!(
            pdf_atteso(Path::new("/tmp/doc/main.tex")),
            PathBuf::from("/tmp/doc/main.pdf")
        );
        assert_eq!(pdf_atteso(Path::new("main.tex")), PathBuf::from("main.pdf"));
    }

    #[test]
    fn la_radice_segue_i_magic_comments_ed_e_normalizzata() {
        // Stessa regola usata da `avvia_esecuzione` (telchar_core::risolvi_radice).
        let radice = risolvi_radice(
            Path::new("/tmp/doc/sez/a.tex"),
            "% !TeX root = ../main.tex\n",
            None,
        );
        assert_eq!(pdf_atteso(&radice), PathBuf::from("/tmp/doc/main.pdf"));
    }

    #[test]
    fn cartelle_saltate_dalla_scansione() {
        assert!(cartella_da_saltare(".git"));
        assert!(cartella_da_saltare("node_modules"));
        assert!(!cartella_da_saltare("sezioni"));
    }

    #[test]
    fn scansione_di_una_cartella_reale() {
        let base = std::env::temp_dir().join("telchar_scansione_test");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("sez")).unwrap();
        std::fs::create_dir_all(base.join(".git")).unwrap();
        std::fs::write(base.join("main.tex"), "").unwrap();
        std::fs::write(base.join("main.aux"), "").unwrap();
        std::fs::write(base.join("refs.bib"), "").unwrap();
        std::fs::write(base.join("sez").join("a.tex"), "").unwrap();
        std::fs::write(base.join(".git").join("x.tex"), "").unwrap();

        let mut trovati = Vec::new();
        scansiona(&base, 0, &mut trovati);
        let v = ordina_sorgenti(trovati, &base);
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(
            v,
            vec![base.join("main.tex"), base.join("refs.bib"), base.join("sez").join("a.tex")]
        );
    }
}

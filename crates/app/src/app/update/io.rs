use super::editor::stesso_file;
use crate::app::{IoMessage, Message, SalvatiProgetto, Telchar};
use crate::dialogs;
use crate::io::{leggi, scrivi, IoError};
use iced::Task;
use std::path::{Path, PathBuf};
use telchar_core::{normalize_path, parse_magic_comments};

// --- Funzioni pure ---

/// Radice di compilazione di un `.tex` appena aperto: `% !TeX root = ...` (relativo alla
/// cartella del file) oppure il file stesso. Stessa regola usata da `avvia_esecuzione`.
pub(crate) fn radice_per(path: &Path, testo: &str) -> PathBuf {
    match parse_magic_comments(testo).root {
        Some(r) => match path.parent() {
            Some(cartella) => cartella.join(r),
            None => r,
        },
        None => path.to_path_buf(),
    }
}

/// Elenca ricorsivamente i file `.tex`, `.bib`, `.sty`, `.cls` nella cartella `dir`.
pub(crate) async fn elenca_sorgenti(dir: PathBuf) -> Vec<PathBuf> {
    let mut risultati = Vec::new();
    let mut coda = vec![dir];

    while let Some(corrente) = coda.pop() {
        let Ok(entries) = std::fs::read_dir(&corrente) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let nome = entry.file_name();
            let nome_str = nome.to_string_lossy();
            if nome_str.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                coda.push(path);
            } else if path.is_file() {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(ext.as_str(), "tex" | "bib" | "sty" | "cls") {
                    risultati.push(normalize_path(&path));
                }
            }
        }
    }

    risultati.sort();
    risultati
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

pub(crate) async fn salva_progetto(
    attivo_esistente: Option<PathBuf>,
    attivo_testo: String,
    altre: Vec<(PathBuf, String)>,
) -> Result<SalvatiProgetto, IoError> {
    let attivo = salva(attivo_esistente, attivo_testo).await?;
    let mut altri = Vec::with_capacity(altre.len());
    for (path, testo) in altre {
        scrivi(&path, testo).await?;
        altri.push(path);
    }
    Ok(SalvatiProgetto { attivo, altri })
}

impl Telchar {
    pub(crate) fn apri_file(&self) -> Task<Message> {
        Task::perform(apri(), |r| Message::Io(IoMessage::FileAperto(r)))
    }

    pub(crate) fn salva_file(&self) -> Task<Message> {
        let testo = self.contenuto.text();
        let path = self.file_corrente.clone();
        Task::perform(salva(path, testo.clone()), move |r| {
            Message::Io(IoMessage::FileSalvato(r))
        })
    }

    pub(crate) fn update_io(&mut self, messaggio: IoMessage) -> Task<Message> {
        match messaggio {
            IoMessage::FileAperto(Ok((path, testo))) => {
                self.apri_in_scheda_sostituendo_vuota(path, testo)
            }
            IoMessage::FileAperto(Err(IoError::Annullato)) => {
                self.riga_pendente = None;
                Task::none()
            }
            IoMessage::FileAperto(Err(e)) => {
                self.riga_pendente = None;
                self.stato = e.to_string();
                Task::none()
            }
            IoMessage::FileSalvato(Ok(path)) => {
                let path = normalize_path(&path);
                let testo = self.contenuto.text();
                self.registro_fs.registra_scrittura(&path, &testo);
                self.conflitti.retain(|c| !stesso_file(&c.path, &path));
                self.stato = path.display().to_string();
                self.file_corrente = Some(path.clone());
                self.modificato = false;
                if self.cwl.ricarica_se_file_utente(&path) {
                    self.stato = format!("Configurazione CWL ricaricata: {}", path.display());
                }
                self.lsp_dopo_salvataggio(&path);
                if self.progetto.is_none() {
                    let radice = radice_per(&path, &testo);
                    return self.imposta_progetto(radice);
                }
                Task::none()
            }
            IoMessage::FileSalvato(Err(IoError::Annullato)) => Task::none(),
            IoMessage::FileSalvato(Err(e)) => {
                self.stato = e.to_string();
                Task::none()
            }
            IoMessage::SalvatoPerCompilare(id, risultato) => {
                self.salvato_per_compilare(id, risultato)
            }
            IoMessage::NuovoTcwlScelto(Some(path)) => {
                let nome = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("nuovo_dizionario");
                match self.cwl.crea_tcwl_vuoto(nome) {
                    Ok(creato) => self.apri_file_config_cwl(creato),
                    Err(e) => {
                        self.stato = format!("Errore creazione .tcwl: {e}");
                        Task::none()
                    }
                }
            }
            IoMessage::NuovoTcwlScelto(None) => Task::none(),

            IoMessage::CartellaImportScelta(Some(dir)) => {
                match self.cwl.importa_preset_utente(&dir) {
                    Ok(n) => {
                        self.stato = format!("Importati {n} file preset in user_cwl");
                    }
                    Err(e) => {
                        self.stato = format!("Errore importazione preset: {e}");
                    }
                }
                Task::none()
            }
            IoMessage::CartellaImportScelta(None) => Task::none(),

            IoMessage::TemaScelto(path) => self.gestisci_tema_scelto(path),

            IoMessage::FileExportTemaScelto {
                path: Some(destinazione),
                toml,
            } => Task::perform(
                crate::settings_io::esporta_tema_su_file(destinazione, toml),
                |res| Message::Io(IoMessage::TemaEsportato(res)),
            ),
            IoMessage::FileExportTemaScelto { path: None, .. } => Task::none(),
            IoMessage::TemaEsportato(Ok(path)) => {
                self.stato = format!("Tema esportato in {}", path.display());
                Task::none()
            }
            IoMessage::TemaEsportato(Err(err)) => {
                self.stato = format!("Esportazione tema fallita: {err}");
                Task::none()
            }

            IoMessage::CartellaExportScelta {
                cartella: Some(dir),
                come_cwl,
            } => {
                match self.cwl.esporta_preset_utente(&dir, come_cwl) {
                    Ok(n) => {
                        let fmt = if come_cwl { ".cwl" } else { ".tcwl" };
                        self.stato = format!("Esportati {n} file ({fmt}) in {}", dir.display());
                    }
                    Err(e) => {
                        self.stato = format!("Errore esportazione preset: {e}");
                    }
                }
                Task::none()
            }
            IoMessage::CartellaExportScelta {
                cartella: None, ..
            } => Task::none(),

            altro => self.update_fs(altro),
        }
    }
}

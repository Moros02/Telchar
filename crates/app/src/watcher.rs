//! Osservatore del file system (`notify`) -> `FsEvent` dentro il ciclo Elm di iced.
//! La parte pura (classificazione, filtri, decisioni) sta in `fs_logic`.

use crate::fs_logic::{classifica, FsEvent};
use iced::futures::SinkExt;
use iced::Subscription;
use notify::{EventKind, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};

/// Traduce un evento di `notify` negli `FsEvent` che interessano (solo `.tex`, `.bib`, `.pdf`,
/// `telchar.toml`). Gli accessi in sola lettura si scartano; i rename (salvataggio atomico
/// degli altri editor) contano come `Changed` e la lettura successiva dira' se il file esiste.
pub fn mappa_evento(kind: &EventKind, paths: &[PathBuf]) -> Vec<FsEvent> {
    let rimosso = match kind {
        EventKind::Remove(_) => true,
        EventKind::Create(_) | EventKind::Modify(_) => false,
        _ => return Vec::new(),
    };
    paths
        .iter()
        .filter(|p| classifica(p).is_some())
        .map(|p| {
            if rimosso {
                FsEvent::Removed(p.clone())
            } else {
                FsEvent::Changed(p.clone())
            }
        })
        .collect()
}

/// Osserva ricorsivamente `dir`. L'identita' della subscription e' la cartella: cambiando
/// progetto iced ferma il vecchio osservatore e ne avvia uno nuovo.
pub fn subscription(dir: PathBuf) -> Subscription<FsEvent> {
    Subscription::run_with_id(
        dir.clone(),
        iced::stream::channel(64, move |mut uscita| async move {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let watcher = notify::recommended_watcher(move |r: notify::Result<notify::Event>| {
                let _ = tx.send(r);
            });
            let mut watcher = match watcher {
                Ok(w) => w,
                Err(_) => return futures_pendente().await,
            };
            if watcher.watch(Path::new(&dir), RecursiveMode::Recursive).is_err() {
                return futures_pendente().await;
            }
            while let Some(r) = rx.recv().await {
                let Ok(ev) = r else { continue };
                for e in mappa_evento(&ev.kind, &ev.paths) {
                    if uscita.send(e).await.is_err() {
                        return;
                    }
                }
            }
        }),
    )
}

/// Osservatore non avviabile: lo stream resta aperto (la subscription non si riavvia in ciclo)
/// senza produrre eventi.
async fn futures_pendente() {
    std::future::pending::<()>().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, ModifyKind, RemoveKind};

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn modifica_e_creazione_sono_changed() {
        let v = mappa_evento(&EventKind::Modify(ModifyKind::Any), &[p("/p/a.tex")]);
        assert_eq!(v, vec![FsEvent::Changed(p("/p/a.tex"))]);
        let v = mappa_evento(&EventKind::Create(CreateKind::File), &[p("/p/refs.bib")]);
        assert_eq!(v, vec![FsEvent::Changed(p("/p/refs.bib"))]);
    }

    #[test]
    fn rimozione_e_removed() {
        let v = mappa_evento(&EventKind::Remove(RemoveKind::File), &[p("/p/a.tex")]);
        assert_eq!(v, vec![FsEvent::Removed(p("/p/a.tex"))]);
    }

    #[test]
    fn accessi_e_file_irrilevanti_si_scartano() {
        assert!(mappa_evento(&EventKind::Access(AccessKind::Any), &[p("/p/a.tex")]).is_empty());
        assert!(mappa_evento(&EventKind::Modify(ModifyKind::Any), &[p("/p/a.aux")]).is_empty());
        assert!(mappa_evento(&EventKind::Other, &[p("/p/a.tex")]).is_empty());
    }

    #[test]
    fn piu_percorsi_si_filtrano_uno_a_uno() {
        let v = mappa_evento(
            &EventKind::Modify(ModifyKind::Any),
            &[p("/p/a.tex"), p("/p/a.tmp"), p("/p/main.pdf")],
        );
        assert_eq!(v.len(), 2);
    }
}

use crate::app::{id_scroll_pdf, MenuPdf, Message, PdfEventMsg, PdfScroll, Telchar};
use crate::dialogs;
use crate::fs_logic::hash_bytes;
use iced::futures::stream::{self, Stream};
use iced::widget::{image, scrollable};
use iced::{Point, Task};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use telchar_core::{BuildArtifacts, PdfLocation};
use telchar_pdf::units::{self, pt_to_px, px_to_pt, PageLayout, DPI_BASE};
use telchar_pdf::{EventReceiver, PdfEvent, PdfOverlay, PdfRequest, PdfWorker};
use telchar_synctex::{forward, inverse, SyncTexError};

const DURATA_OVERLAY_MS: u64 = 2500;
/// Pagine adiacenti precaricate per lato oltre a quelle visibili.
const BUFFER_PAGINE: usize = 1;

/// Cartella da cui far partire il dialogo "Apri PDF": quella della radice dell'ultima build,
/// altrimenti quella del file aperto. `None` se nessuna delle due e' nota.
pub(crate) fn cartella_dialogo(radice: Option<&Path>, file: Option<&Path>) -> Option<PathBuf> {
    [radice, file].into_iter().flatten().find_map(|p| {
        p.parent()
            .filter(|cartella| !cartella.as_os_str().is_empty())
            .map(Path::to_path_buf)
    })
}

/// `true` se il punto (coordinate nel contenuto dello scrollable) cade su una pagina.
pub(crate) fn punto_su_pagina(layout: &PageLayout, punto: Point) -> bool {
    layout.hit_test(punto.x, punto.y).is_some()
}

fn flusso_eventi(rx: EventReceiver) -> impl Stream<Item = PdfEvent> {
    stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|e| (e, rx)) })
}

async fn leggi_pdf(
    generation: u64,
    artifacts: BuildArtifacts,
) -> Result<(u64, BuildArtifacts, Arc<[u8]>), String> {
    let bytes = tokio::fs::read(&artifacts.pdf)
        .await
        .map_err(|e| format!("Impossibile leggere {}: {e}", artifacts.pdf.display()))?;
    Ok((generation, artifacts, Arc::from(bytes)))
}

impl Telchar {
    /// Avvia il worker pdfium (una sola volta, all'avvio) e il flusso dei suoi eventi.
    pub(crate) fn avvia_worker_pdf() -> (Option<PdfWorker>, Task<Message>, Option<String>) {
        match PdfWorker::spawn() {
            Ok((worker, rx)) => (
                Some(worker),
                Task::run(flusso_eventi(rx), |e| Message::Pdf(PdfEventMsg::Worker(e))),
                None,
            ),
            Err(e) => (None, Task::none(), Some(e)),
        }
    }

    pub(crate) fn update_pdf(&mut self, messaggio: PdfEventMsg) -> Task<Message> {
        match messaggio {
            PdfEventMsg::FileLetto(risultato) => self.pdf_letto(risultato),
            PdfEventMsg::PdfScelto(scelta) => match scelta {
                Some(path) => self.apri_pdf_da_file(path),
                None => Task::none(),
            },
            PdfEventMsg::Worker(evento) => self.evento_worker(evento),
            PdfEventMsg::Scrolled(vp) => {
                self.pdf_scroll = PdfScroll {
                    x: vp.absolute_offset().x,
                    y: vp.absolute_offset().y,
                    altezza: vp.bounds().height,
                };
                // Il menu e' ancorato al pannello, non al contenuto: scorrendo non ha piu' senso.
                self.menu_pdf = None;
                self.aggiorna_pagina_corrente();
                self.solicita_visibili();
                Task::none()
            }
            PdfEventMsg::Moved(punto) => {
                self.pdf_cursor = Some(punto);
                Task::none()
            }
            PdfEventMsg::MovedPannello(punto) => {
                self.pdf_cursor_pannello = Some(punto);
                Task::none()
            }
            PdfEventMsg::RightClicked => {
                self.apri_menu_pdf();
                Task::none()
            }
            PdfEventMsg::VaiAlSorgente => {
                let Some(menu) = self.menu_pdf.take() else {
                    return Task::none();
                };
                self.inverse_search(menu.contenuto)
            }
            PdfEventMsg::ChiudiMenu => {
                self.menu_pdf = None;
                Task::none()
            }
            PdfEventMsg::ForwardResult(r) => self.forward_risultato(r),
            PdfEventMsg::InverseResult(r) => match r {
                Ok(posizione) => self.vai_a_sorgente(posizione),
                Err(e) => {
                    self.stato = format!("SyncTeX: {e}");
                    Task::none()
                }
            },
            PdfEventMsg::OverlayScaduto(token) => {
                if token == self.overlay_token {
                    self.overlay = None;
                }
                Task::none()
            }
        }
    }

    // ------------------------------------------------------------------ apertura manuale

    /// Dialogo "Apri PDF", a partire dalla cartella del file/progetto corrente.
    pub(crate) fn apri_pdf(&self) -> Task<Message> {
        let cartella = cartella_dialogo(self.radice_build.as_deref(), self.file_corrente.as_deref());
        Task::perform(dialogs::scegli_pdf(cartella), |r| {
            Message::Pdf(PdfEventMsg::PdfScelto(r))
        })
    }

    /// Carica un PDF scelto a mano: gli altri artefatti (`.synctex.gz`, `.log`...) si
    /// ricavano accanto al PDF.
    fn apri_pdf_da_file(&mut self, path: PathBuf) -> Task<Message> {
        if self.pdf_worker.is_none() {
            self.stato = "Visualizzatore PDF non disponibile".into();
            return Task::none();
        }
        self.stato = format!("PDF: {}", path.display());
        self.azzera_pdf();
        let carica = self.carica_pdf(BuildArtifacts::from_pdf(path));
        let in_cima = scrollable::scroll_to(
            id_scroll_pdf(),
            scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
        );
        Task::batch([carica, in_cima])
    }

    // ------------------------------------------------------------------ menu contestuale

    /// Apre "Vai al sorgente" solo se il clic destro e' caduto su una pagina.
    fn apri_menu_pdf(&mut self) {
        let sopra_una_pagina = match (self.pdf_cursor, self.pdf_layout.as_ref()) {
            (Some(punto), Some(layout)) => punto_su_pagina(layout, punto),
            _ => false,
        };
        match (self.pdf_cursor, self.pdf_cursor_pannello) {
            (Some(contenuto), Some(pannello)) if sopra_una_pagina => {
                self.menu_editor = None;
                self.menu_pdf = Some(MenuPdf {
                    pannello,
                    contenuto,
                });
            }
            _ => self.menu_pdf = None,
        }
    }

    // ------------------------------------------------------------------ caricamento

    /// Al termine di una build: nuova generazione e lettura del PDF intero in RAM (I1).
    pub(crate) fn carica_pdf(&mut self, artifacts: BuildArtifacts) -> Task<Message> {
        if self.pdf_worker.is_none() {
            return Task::none();
        }
        self.pdf_generation += 1;
        Task::perform(leggi_pdf(self.pdf_generation, artifacts), |r| {
            Message::Pdf(PdfEventMsg::FileLetto(r))
        })
    }

    fn pdf_letto(
        &mut self,
        risultato: Result<(u64, BuildArtifacts, Arc<[u8]>), String>,
    ) -> Task<Message> {
        match risultato {
            Ok((generation, artifacts, bytes)) => {
                // Superato da una build piu' recente.
                if generation != self.pdf_generation {
                    return Task::none();
                }
                self.pdf_artifacts = Some(artifacts);
                // Serve a riconoscere come "nostri" gli eventi del file system su questo PDF.
                self.pdf_hash = Some(hash_bytes(&bytes));
                if let Some(worker) = &self.pdf_worker {
                    worker.send(PdfRequest::Load { generation, bytes });
                }
            }
            Err(e) => self.errore_pdf = Some(e),
        }
        Task::none()
    }

    fn evento_worker(&mut self, evento: PdfEvent) -> Task<Message> {
        match evento {
            PdfEvent::Loaded { generation, info } => {
                if generation != self.pdf_generation {
                    return Task::none();
                }
                self.total_pages = info.page_count();
                self.pdf_pagine = info.pages;
                let layout = PageLayout::new(&self.pdf_pagine, self.zoom_milli);
                self.pdf_scroll.y = self
                    .pdf_scroll
                    .y
                    .clamp(0.0, layout.max_scroll(self.pdf_scroll.altezza));
                self.pdf_layout = Some(layout);
                self.pagine_richieste.clear();
                self.errore_pdf = None;
                self.aggiorna_pagina_corrente();
                self.solicita_visibili();
            }
            PdfEvent::Rendered {
                generation,
                page,
                zoom_milli,
                data,
            } => {
                // Scarta i risultati superati (nuova build, cambio zoom): invariante I5.
                if generation != self.pdf_generation || zoom_milli != self.zoom_milli {
                    return Task::none();
                }
                self.pagine_richieste.remove(&page);
                // Una sola copia per pagina renderizzata: da qui in poi l'handle si clona a costo zero.
                let handle = image::Handle::from_rgba(data.width, data.height, data.pixels.to_vec());
                self.pagine_pdf.insert(page, (generation, handle));
                self.errore_pdf = None;
            }
            PdfEvent::Failed {
                generation,
                message,
            } => {
                if generation == self.pdf_generation {
                    self.errore_pdf = Some(message);
                }
            }
            _ => {}
        }
        Task::none()
    }

    pub(crate) fn azzera_pdf(&mut self) {
        self.pdf_generation += 1;
        self.pdf_artifacts = None;
        self.pdf_hash = None;
        self.pdf_pagine.clear();
        self.pdf_layout = None;
        self.pagine_pdf.clear();
        self.pagine_richieste.clear();
        self.pdf_scroll = PdfScroll::default();
        self.pdf_cursor = None;
        self.pdf_cursor_pannello = None;
        self.menu_pdf = None;
        self.overlay = None;
        self.pagina_corrente = 0;
        self.total_pages = 0;
        self.errore_pdf = None;
    }

    // ------------------------------------------------------------------ virtualizzazione

    /// Chiede al worker solo le pagine visibili piu' il buffer, ed espelle le raster lontane.
    pub(crate) fn solicita_visibili(&mut self) {
        let (Some(worker), Some(layout)) = (&self.pdf_worker, &self.pdf_layout) else {
            return;
        };
        let intervallo =
            layout.buffered_range(self.pdf_scroll.y, self.pdf_scroll.altezza, BUFFER_PAGINE);
        let inizio = intervallo.start.saturating_sub(1);
        let fine = (intervallo.end + 1).min(layout.len());
        self.pagine_pdf.retain(|p, _| (inizio..fine).contains(p));

        for pagina in intervallo {
            let fresca = self
                .pagine_pdf
                .get(&pagina)
                .is_some_and(|(g, _)| *g == self.pdf_generation);
            if !fresca && !self.pagine_richieste.contains(&pagina) {
                worker.send(PdfRequest::Render {
                    generation: self.pdf_generation,
                    page: pagina,
                    zoom_milli: self.zoom_milli,
                });
                self.pagine_richieste.insert(pagina);
            }
        }
    }

    fn aggiorna_pagina_corrente(&mut self) {
        if let Some(layout) = &self.pdf_layout {
            if let Some(p) =
                layout.page_at_offset(self.pdf_scroll.y + self.pdf_scroll.altezza / 2.0)
            {
                self.pagina_corrente = p;
            }
        }
    }

    fn scorri_a(&mut self, y: f32) -> Task<Message> {
        self.pdf_scroll.y = y;
        self.aggiorna_pagina_corrente();
        self.solicita_visibili();
        scrollable::scroll_to(
            id_scroll_pdf(),
            scrollable::AbsoluteOffset {
                x: self.pdf_scroll.x,
                y,
            },
        )
    }

    // ------------------------------------------------------------------ navigazione e zoom

    fn vai_a_pagina(&mut self, pagina: usize) -> Task<Message> {
        let Some(top) = self.pdf_layout.as_ref().and_then(|l| l.page_top(pagina)) else {
            return Task::none();
        };
        let y = (top - units::MARGINE_PX).max(0.0);
        self.pagina_corrente = pagina;
        self.scorri_a(y)
    }

    pub(crate) fn pagina_precedente(&mut self) -> Task<Message> {
        if self.pagina_corrente > 0 {
            return self.vai_a_pagina(self.pagina_corrente - 1);
        }
        Task::none()
    }

    pub(crate) fn pagina_successiva(&mut self) -> Task<Message> {
        if self.pagina_corrente + 1 < self.total_pages {
            return self.vai_a_pagina(self.pagina_corrente + 1);
        }
        Task::none()
    }

    pub(crate) fn zoom_in(&mut self) -> Task<Message> {
        self.cambia_zoom(units::zoom_in(self.zoom_milli))
    }

    pub(crate) fn zoom_out(&mut self) -> Task<Message> {
        self.cambia_zoom(units::zoom_out(self.zoom_milli))
    }

    fn cambia_zoom(&mut self, nuovo: u32) -> Task<Message> {
        if nuovo == self.zoom_milli {
            return Task::none();
        }
        let vecchia_altezza = self.pdf_layout.as_ref().map(PageLayout::total_height);
        self.zoom_milli = nuovo;
        self.pagine_pdf.clear();
        self.pagine_richieste.clear();
        if self.pdf_pagine.is_empty() {
            return Task::none();
        }
        let layout = PageLayout::new(&self.pdf_pagine, nuovo);
        // Mantiene la posizione relativa nel documento.
        let rapporto = match vecchia_altezza {
            Some(h) if h > 0.0 => self.pdf_scroll.y / h,
            _ => 0.0,
        };
        let y = (rapporto * layout.total_height())
            .clamp(0.0, layout.max_scroll(self.pdf_scroll.altezza));
        self.pdf_layout = Some(layout);
        self.scorri_a(y)
    }

    // ------------------------------------------------------------------ SyncTeX

    /// Editor -> PDF, dal cursore.
    pub(crate) fn forward_search(&mut self) -> Task<Message> {
        let Some(artifacts) = self.pdf_artifacts.clone() else {
            self.stato = "SyncTeX: compila il documento o apri un PDF prima".into();
            return Task::none();
        };
        let Some(posizione) = self.posizione_cursore() else {
            self.stato = "SyncTeX: salva il file prima".into();
            return Task::none();
        };
        Task::perform(
            async move { forward(&artifacts, &posizione).await },
            |r| Message::Pdf(PdfEventMsg::ForwardResult(r)),
        )
    }

    fn forward_risultato(&mut self, risultato: Result<Vec<PdfLocation>, SyncTexError>) -> Task<Message> {
        match risultato {
            Ok(posizioni) => match posizioni.first().copied() {
                Some(p) => self.mostra_posizione(p),
                None => {
                    self.stato = "SyncTeX: nessuna corrispondenza nel PDF".into();
                    Task::none()
                }
            },
            Err(e) => {
                self.stato = format!("SyncTeX: {e}");
                Task::none()
            }
        }
    }

    /// Scorre fino alla `PdfLocation` e accende l'overlay giallo.
    fn mostra_posizione(&mut self, posizione: PdfLocation) -> Task<Message> {
        let y_px = pt_to_px(posizione.y_pt, self.zoom_milli, DPI_BASE);
        let Some(y) = self
            .pdf_layout
            .as_ref()
            .and_then(|l| l.scroll_offset_for(posizione.page, y_px, self.pdf_scroll.altezza))
        else {
            return Task::none();
        };
        self.pagina_corrente = posizione.page;
        self.overlay_token += 1;
        let token = self.overlay_token;
        self.overlay = Some(PdfOverlay {
            rect: posizione,
            expires_ms: Some(DURATA_OVERLAY_MS),
        });
        let scorrimento = self.scorri_a(y);
        let scadenza = Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(DURATA_OVERLAY_MS)).await;
                token
            },
            |t| Message::Pdf(PdfEventMsg::OverlayScaduto(t)),
        );
        Task::batch([scorrimento, scadenza])
    }

    /// PDF -> Editor, dal punto cliccato (coordinate nel contenuto dello scrollable):
    /// hit-test verticale, px -> pt, `synctex edit`.
    fn inverse_search(&mut self, punto: Point) -> Task<Message> {
        let (Some(layout), Some(artifacts)) = (self.pdf_layout.as_ref(), self.pdf_artifacts.clone())
        else {
            return Task::none();
        };
        let Some(colpo) = layout.hit_test(punto.x, punto.y) else {
            return Task::none();
        };
        let x_pt = px_to_pt(colpo.x_px, self.zoom_milli, DPI_BASE);
        let y_pt = px_to_pt(colpo.y_px, self.zoom_milli, DPI_BASE);
        Task::perform(
            async move { inverse(&artifacts, colpo.page, x_pt, y_pt).await },
            |r| Message::Pdf(PdfEventMsg::InverseResult(r)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use telchar_pdf::PageSize;

    fn una_pagina() -> PageLayout {
        PageLayout::new(
            &[PageSize {
                width_pt: 72.0,
                height_pt: 72.0,
            }],
            1000,
        )
    }

    #[test]
    fn cartella_dialogo_preferisce_la_radice() {
        let radice = Path::new("/tmp/progetto/main.tex");
        let file = Path::new("/tmp/progetto/sez/a.tex");
        assert_eq!(
            cartella_dialogo(Some(radice), Some(file)),
            Some(PathBuf::from("/tmp/progetto"))
        );
    }

    #[test]
    fn cartella_dialogo_ripiega_sul_file_aperto() {
        let file = Path::new("/tmp/progetto/sez/a.tex");
        assert_eq!(
            cartella_dialogo(None, Some(file)),
            Some(PathBuf::from("/tmp/progetto/sez"))
        );
    }

    #[test]
    fn cartella_dialogo_senza_informazioni() {
        assert_eq!(cartella_dialogo(None, None), None);
    }

    #[test]
    fn cartella_dialogo_ignora_i_percorsi_senza_cartella() {
        assert_eq!(cartella_dialogo(Some(Path::new("main.tex")), None), None);
        assert_eq!(
            cartella_dialogo(Some(Path::new("main.tex")), Some(Path::new("/x/y.tex"))),
            Some(PathBuf::from("/x"))
        );
    }

    #[test]
    fn il_menu_si_apre_solo_su_una_pagina() {
        let l = una_pagina();
        assert!(punto_su_pagina(&l, Point::new(50.0, 50.0)));
        assert!(!punto_su_pagina(&l, Point::new(4.0, 4.0)));
        assert!(!punto_su_pagina(&l, Point::new(500.0, 50.0)));
    }
}

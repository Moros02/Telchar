use crate::app::{id_scroll_pdf, Message, PdfEventMsg, PdfScroll, Telchar};
use iced::futures::stream::{self, Stream};
use iced::widget::{image, scrollable};
use iced::{Point, Task};
use std::sync::Arc;
use std::time::{Duration, Instant};
use telchar_core::{BuildArtifacts, PdfLocation};
use telchar_pdf::units::{self, pt_to_px, px_to_pt, PageLayout, DPI_BASE};
use telchar_pdf::{EventReceiver, PdfEvent, PdfOverlay, PdfRequest, PdfWorker};
use telchar_synctex::{forward, inverse, SyncTexError};

const DURATA_OVERLAY_MS: u64 = 2500;
/// Pagine adiacenti precaricate per lato oltre a quelle visibili.
const BUFFER_PAGINE: usize = 1;
const SOGLIA_DOPPIO_CLIC: Duration = Duration::from_millis(400);
const TOLLERANZA_DOPPIO_CLIC_PX: f32 = 6.0;

pub(crate) fn e_doppio_clic(dt: Duration, p1: Point, p2: Point) -> bool {
    dt <= SOGLIA_DOPPIO_CLIC && (p2.x - p1.x).hypot(p2.y - p1.y) <= TOLLERANZA_DOPPIO_CLIC_PX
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
            PdfEventMsg::Worker(evento) => self.evento_worker(evento),
            PdfEventMsg::Scrolled(vp) => {
                self.pdf_scroll = PdfScroll {
                    x: vp.absolute_offset().x,
                    y: vp.absolute_offset().y,
                    altezza: vp.bounds().height,
                };
                self.aggiorna_pagina_corrente();
                self.solicita_visibili();
                Task::none()
            }
            PdfEventMsg::Moved(punto) => {
                self.pdf_cursor = Some(punto);
                Task::none()
            }
            PdfEventMsg::Clicked => {
                let Some(punto) = self.pdf_cursor else {
                    return Task::none();
                };
                let ora = Instant::now();
                let doppio = self
                    .ultimo_click_pdf
                    .is_some_and(|(t, p)| e_doppio_clic(ora.saturating_duration_since(t), p, punto));
                if doppio {
                    self.ultimo_click_pdf = None;
                    self.inverse_search()
                } else {
                    self.ultimo_click_pdf = Some((ora, punto));
                    Task::none()
                }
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
        self.pdf_pagine.clear();
        self.pdf_layout = None;
        self.pagine_pdf.clear();
        self.pagine_richieste.clear();
        self.pdf_scroll = PdfScroll::default();
        self.pdf_cursor = None;
        self.ultimo_click_pdf = None;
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
            self.stato = "SyncTeX: compila il documento prima".into();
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

    /// PDF -> Editor, dal doppio clic: hit-test verticale, px -> pt, `synctex edit`.
    fn inverse_search(&mut self) -> Task<Message> {
        let (Some(layout), Some(punto), Some(artifacts)) = (
            self.pdf_layout.as_ref(),
            self.pdf_cursor,
            self.pdf_artifacts.clone(),
        ) else {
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

    #[test]
    fn riconosce_doppio_clic_ravvicinato() {
        let a = Point::new(100.0, 200.0);
        let b = Point::new(103.0, 202.0);
        assert!(e_doppio_clic(Duration::from_millis(200), a, b));
    }

    #[test]
    fn scarta_clic_lenti_o_lontani() {
        let a = Point::new(100.0, 200.0);
        assert!(!e_doppio_clic(Duration::from_millis(600), a, a));
        assert!(!e_doppio_clic(
            Duration::from_millis(150),
            a,
            Point::new(120.0, 200.0)
        ));
    }
}

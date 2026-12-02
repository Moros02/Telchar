//! Worker pdfium: un unico thread dedicato lega la libreria UNA volta, possiede l'istanza
//! `Pdfium` e il documento corrente, e comunica con `app` solo tramite canali.

use crate::cache::{PageCache, PageKey, CAPACITA_PREDEFINITA};
use crate::render::{collega_pdfium, page_sizes, render_page, PdfPageData};
use crate::{PdfEvent, PdfInfo, PdfRequest};
use pdfium_render::prelude::{PdfDocument, Pdfium};
use std::sync::mpsc;
use tokio::sync::mpsc as tokio_mpsc;

const CAPACITA_EVENTI: usize = 64;

pub struct PdfWorker {
    tx: mpsc::Sender<PdfRequest>,
}

impl PdfWorker {
    /// Lega pdfium UNA volta, sul thread del worker. Blocca finche' il collegamento non e'
    /// riuscito o fallito, cosi' l'errore e' riportato subito all'avvio.
    pub fn spawn() -> Result<(PdfWorker, tokio_mpsc::Receiver<PdfEvent>), String> {
        let (req_tx, req_rx) = mpsc::channel::<PdfRequest>();
        let (ev_tx, ev_rx) = tokio_mpsc::channel::<PdfEvent>(CAPACITA_EVENTI);
        let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();

        std::thread::Builder::new()
            .name("telchar-pdfium".into())
            .spawn(move || {
                let pdfium = match collega_pdfium() {
                    Ok(p) => {
                        let _ = init_tx.send(Ok(()));
                        p
                    }
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };
                esegui(&pdfium, req_rx, ev_tx);
            })
            .map_err(|e| format!("Impossibile avviare il thread PDF: {e}"))?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok((PdfWorker { tx: req_tx }, ev_rx)),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("Il thread PDF e' terminato durante l'avvio".into()),
        }
    }

    pub fn send(&self, req: PdfRequest) {
        let _ = self.tx.send(req);
    }
}

fn emetti(tx: &tokio_mpsc::Sender<PdfEvent>, evento: PdfEvent) -> bool {
    tx.blocking_send(evento).is_ok()
}

fn esegui(
    pdfium: &Pdfium,
    rx: mpsc::Receiver<PdfRequest>,
    tx: tokio_mpsc::Sender<PdfEvent>,
) {
    let mut documento: Option<PdfDocument<'_>> = None;
    let mut generazione_corrente: u64 = 0;
    let mut cache: PageCache<PdfPageData> = PageCache::new(CAPACITA_PREDEFINITA);

    while let Ok(prima) = rx.recv() {
        let mut lotto = vec![prima];
        lotto.extend(rx.try_iter());
        // Nel lotto contano solo i render all'ultimo zoom richiesto: gli altri sono superati.
        let ultimo_zoom = lotto.iter().rev().find_map(|r| match r {
            PdfRequest::Render { zoom_milli, .. } => Some(*zoom_milli),
            PdfRequest::Load { .. } => None,
        });

        for req in lotto {
            match req {
                PdfRequest::Load { generation, bytes } => {
                    cache.clear();
                    documento = None;
                    generazione_corrente = generation;
                    // Il documento possiede la sua copia in RAM: nessun file resta aperto (I1).
                    let evento = match pdfium.load_pdf_from_byte_vec(bytes.to_vec(), None) {
                        Ok(doc) => match page_sizes(&doc) {
                            Ok(pages) => {
                                documento = Some(doc);
                                PdfEvent::Loaded {
                                    generation,
                                    info: PdfInfo { pages },
                                }
                            }
                            Err(message) => PdfEvent::Failed {
                                generation,
                                message,
                            },
                        },
                        Err(e) => PdfEvent::Failed {
                            generation,
                            message: format!("PDF non valido: {e}"),
                        },
                    };
                    if !emetti(&tx, evento) {
                        return;
                    }
                }
                PdfRequest::Render {
                    generation,
                    page,
                    zoom_milli,
                } => {
                    if generation != generazione_corrente || Some(zoom_milli) != ultimo_zoom {
                        continue;
                    }
                    let chiave = PageKey {
                        generation,
                        page,
                        zoom_milli,
                    };
                    let dati = match cache.get(&chiave) {
                        Some(d) => Ok(d),
                        None => {
                            let Some(doc) = documento.as_ref() else {
                                continue;
                            };
                            render_page(doc, page, zoom_milli).inspect(|d| {
                                cache.insert(chiave, d.clone());
                            })
                        }
                    };
                    let evento = match dati {
                        Ok(data) => PdfEvent::Rendered {
                            generation,
                            page,
                            zoom_milli,
                            data,
                        },
                        Err(message) => PdfEvent::Failed {
                            generation,
                            message,
                        },
                    };
                    if !emetti(&tx, evento) {
                        return;
                    }
                }
            }
        }
    }
}

use crate::app::{Message, PdfEventMsg, Telchar};
use iced::widget::image;
use iced::Task;
use std::path::PathBuf;
use std::sync::Arc;
use telchar_pdf::{carica_e_renderizza, render_da_memoria, PdfPageData};

const ZOOM_MIN: f32 = 0.5;
const ZOOM_MAX: f32 = 3.0;
const ZOOM_PASSO: f32 = 0.25;

impl Telchar {
    pub(crate) fn update_pdf(&mut self, messaggio: PdfEventMsg) -> Task<Message> {
        match messaggio {
            PdfEventMsg::Loaded(Ok((bytes, dati))) => {
                self.pdf_bytes = Some(bytes);
                self.applica_pagina(dati);
                Task::none()
            }
            PdfEventMsg::Loaded(Err(e)) => {
                self.errore_pdf = Some(e);
                Task::none()
            }
            PdfEventMsg::Rendered(Ok(dati)) => {
                // Scarta i risultati superati (es. clic rapidi su pagina/zoom).
                if dati.pagina == self.pagina_corrente && (dati.zoom - self.zoom).abs() < 1e-3 {
                    self.applica_pagina(dati);
                }
                Task::none()
            }
            PdfEventMsg::Rendered(Err(e)) => {
                self.errore_pdf = Some(e);
                Task::none()
            }
        }
    }

    pub(crate) fn carica_pdf(&self, path: PathBuf) -> Task<Message> {
        Task::perform(
            carica_e_renderizza(path, self.pagina_corrente, self.zoom),
            |r| Message::Pdf(PdfEventMsg::Loaded(r)),
        )
    }

    /// Ri-renderizza la pagina corrente dai byte gia' in RAM (cambio pagina / zoom).
    fn task_render_da_memoria(&self) -> Task<Message> {
        match &self.pdf_bytes {
            Some(bytes) => Task::perform(
                render_da_memoria(Arc::clone(bytes), self.pagina_corrente, self.zoom),
                |r| Message::Pdf(PdfEventMsg::Rendered(r)),
            ),
            None => Task::none(),
        }
    }

    fn applica_pagina(&mut self, dati: PdfPageData) {
        self.pagina_corrente = dati.pagina;
        self.total_pages = dati.totale;
        self.pagina_handle = Some(image::Handle::from_rgba(
            dati.width,
            dati.height,
            dati.pixels,
        ));
        self.errore_pdf = None;
    }

    pub(crate) fn azzera_pdf(&mut self) {
        self.pdf_bytes = None;
        self.pagina_handle = None;
        self.pagina_corrente = 0;
        self.total_pages = 0;
        self.errore_pdf = None;
    }

    pub(crate) fn pagina_precedente(&mut self) -> Task<Message> {
        if self.pagina_corrente > 0 {
            self.pagina_corrente -= 1;
            return self.task_render_da_memoria();
        }
        Task::none()
    }

    pub(crate) fn pagina_successiva(&mut self) -> Task<Message> {
        if self.pagina_corrente + 1 < self.total_pages {
            self.pagina_corrente += 1;
            return self.task_render_da_memoria();
        }
        Task::none()
    }

    pub(crate) fn zoom_in(&mut self) -> Task<Message> {
        self.zoom = (self.zoom + ZOOM_PASSO).min(ZOOM_MAX);
        self.task_render_da_memoria()
    }

    pub(crate) fn zoom_out(&mut self) -> Task<Message> {
        self.zoom = (self.zoom - ZOOM_PASSO).max(ZOOM_MIN);
        self.task_render_da_memoria()
    }
}

mod completion;
mod editor;
pub mod layout;
mod log_panel;
mod outline;
mod pdf_viewer;
pub mod stile;
mod toolbar;

use crate::app::{Message, Telchar};
use iced::mouse;
use iced::widget::{column, container, mouse_area, responsive, Row};
use iced::{Element, Fill, Length, Size};
use layout::{divisore_orizzontale, divisore_verticale, Divisore, LayoutMessage, ALTEZZA_INTESTAZIONE};

pub fn view(app: &Telchar) -> Element<'_, Message> {
    responsive(move |dimensione_finestra| {
        let dimensione_corpo = Size::new(
            dimensione_finestra.width,
            (dimensione_finestra.height - ALTEZZA_INTESTAZIONE).max(0.0),
        );
        let geo = app
            .layout
            .calcola_geometria(dimensione_corpo, app.mostra_outline);
        let attivo = app.layout.trascinamento;

        let mut corpo: Row<'_, Message> = Row::new().spacing(0).width(Fill).height(Fill);

        // 1. Outline + divisore sinistro
        if app.mostra_outline {
            corpo = corpo
                .push(
                    container(outline::view(app))
                        .width(Length::Fixed(geo.larghezza_outline))
                        .height(Fill),
                )
                .push(divisore_verticale(
                    Divisore::Outline,
                    attivo == Some(Divisore::Outline),
                ));
        }

        // 2. Colonna centrale: Editor + divisore orizzontale + Terminale
        let colonna_centrale = column![
            container(editor::view(app))
                .width(Fill)
                .height(Length::Fixed(geo.altezza_editor))
                .style(stile::contenitore_editor),
            divisore_orizzontale(
                Divisore::EditorTerminale,
                attivo == Some(Divisore::EditorTerminale),
            ),
            container(log_panel::view(app))
                .width(Fill)
                .height(Length::Fixed(geo.altezza_terminale)),
        ]
        .spacing(0)
        .width(Length::Fixed(geo.larghezza_editor))
        .height(Fill);

        // 3. Divisore destro + Viewer PDF
        let colonna_pdf = container(pdf_viewer::view(app))
            .width(Length::Fixed(geo.larghezza_pdf))
            .height(Fill);

        corpo = corpo
            .push(colonna_centrale)
            .push(divisore_verticale(
                Divisore::EditorPdf,
                attivo == Some(Divisore::EditorPdf),
            ))
            .push(colonna_pdf);

        let pagina = column![
            toolbar::barra_navigazione(app),
            toolbar::pulsanti_rapidi(app),
            corpo,
        ]
        .spacing(0)
        .padding(0)
        .width(Fill)
        .height(Fill);

        // Quando un trascinamento è in corso, cattura movimento e rilascio su tutta la finestra.
        if let Some(divisore_attivo) = attivo {
            let cursore = match divisore_attivo {
                Divisore::Outline | Divisore::EditorPdf => mouse::Interaction::ResizingHorizontally,
                Divisore::EditorTerminale => mouse::Interaction::ResizingVertically,
            };
            mouse_area(pagina)
                .on_move(move |punto| {
                    Message::Layout(LayoutMessage::Muovi {
                        punto,
                        dimensione_corpo,
                    })
                })
                .on_release(Message::Layout(LayoutMessage::TerminaTrascinamento))
                .interaction(cursore)
                .into()
        } else {
            pagina.into()
        }
    })
    .into()
}
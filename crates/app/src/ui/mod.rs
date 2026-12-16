pub mod color_picker;
pub mod compilazione;
mod completion;
mod editor;
pub mod finestra;
pub mod keybindings;
pub mod layout;
mod log_panel;
mod outline;
mod pdf_viewer;
mod progetto;
pub(crate) mod ricerca;
mod schede;
mod sidebar;
pub mod stile;
pub mod temi;
mod toolbar;

use crate::app::{Message, Telchar};
use iced::widget::{column, container, responsive, Row, Stack};
use iced::{Element, Fill, Length, Size};
use layout::{divisore_orizzontale, divisore_verticale, Divisore, ALTEZZA_INTESTAZIONE};

pub fn view(app: &Telchar) -> Element<'_, Message> {
    responsive(move |dimensione_finestra| {
        let dimensione_corpo = Size::new(
            dimensione_finestra.width,
            (dimensione_finestra.height - ALTEZZA_INTESTAZIONE).max(0.0),
        );
        let geo = app
            .layout
            .calcola_geometria(dimensione_corpo, app.mostra_outline);
        let attivo = app.layout.trascinamento.map(|(d, _)| d);

        let mut corpo: Row<'_, Message> = Row::new().spacing(0).width(Fill).height(Fill);

        // 1. Outline + divisore sinistro
        if app.mostra_outline {
            corpo = corpo
                .push(
                    container(sidebar::view(app))
                        .width(Length::Fixed(geo.larghezza_outline))
                        .height(Fill),
                )
                .push(divisore_verticale(
                    Divisore::Outline,
                    attivo == Some(Divisore::Outline),
                    dimensione_corpo,
                ));
        }

        let tema_editor = app.tema_editor();

        // 2. Colonna centrale: Editor + divisore orizzontale + Pannello inferiore (se aperto)
        let colonna_centrale = if app.pannello_inferiore_aperto {
            column![
                container(editor::view(app))
                    .width(Fill)
                    .height(Length::Fixed(geo.altezza_editor))
                    .style(move |t| stile::contenitore_editor(t, &tema_editor)),
                divisore_orizzontale(
                    Divisore::EditorTerminale,
                    attivo == Some(Divisore::EditorTerminale),
                    dimensione_corpo,
                ),
                container(log_panel::view(app))
                    .width(Fill)
                    .height(Length::Fixed(geo.altezza_terminale)),
            ]
            .spacing(0)
            .width(Length::Fixed(geo.larghezza_editor))
            .height(Fill)
        } else {
            column![
                container(editor::view(app))
                    .width(Fill)
                    .height(Fill)
                    .style(move |t| stile::contenitore_editor(t, &tema_editor)),
            ]
            .spacing(0)
            .width(Length::Fixed(geo.larghezza_editor))
            .height(Fill)
        };

        // 3. Divisore destro + Viewer PDF
        let colonna_pdf = container(pdf_viewer::view(app))
            .width(Length::Fixed(geo.larghezza_pdf))
            .height(Fill);

        corpo = corpo
            .push(colonna_centrale)
            .push(divisore_verticale(
                Divisore::EditorPdf,
                attivo == Some(Divisore::EditorPdf),
                dimensione_corpo,
            ))
            .push(colonna_pdf);

        let base: Element<'_, Message> = column![
            toolbar::barra_navigazione(app),
            toolbar::pulsanti_rapidi(app),
            corpo,
        ]
        .spacing(0)
        .padding(0)
        .width(Fill)
        .height(Fill)
        .into();

        let mut strati: Vec<Element<'_, Message>> = vec![base];

        if let Some(comp) = &app.finestra_compilazione {
            strati.push(compilazione::view_con_viewport(
                app,
                comp,
                dimensione_finestra,
            ));
        }

        if let Some(temi_state) = &app.finestra_temi {
            strati.push(temi::view_con_viewport(
                app,
                temi_state,
                dimensione_finestra,
            ));
        }

        if let Some(kb_state) = &app.finestra_keybindings {
            strati.push(keybindings::view_con_viewport(
                kb_state,
                dimensione_finestra,
            ));
        }

        if let Some(avviso) = &app.avviso_sovrascrittura_tema {
            strati.push(toolbar::modale_sovrascrittura_tema(
                avviso,
                dimensione_finestra,
            ));
        }

        if app.menu_visualizza {
            strati.push(toolbar::menu_visualizza_classico(
                app.pannello_inferiore_aperto,
                app.scheda_inferiore,
                app.impostazioni.mostra_warning_sintassi,
                app.mostra_outline,
                &app.mappa_keybindings(),
            ));
        }

        if app.menu_opzioni {
            strati.push(toolbar::menu_opzioni_classico(
                app.cwl.lock_scores,
                app.menu_temi_aperto,
                &app.impostazioni.available_themes(),
                &app.impostazioni.editor_theme,
                &app.mappa_keybindings(),
            ));
        }

        if strati.len() == 1 {
            strati.pop().unwrap()
        } else {
            Stack::with_children(strati).into()
        }
    })
    .into()
}

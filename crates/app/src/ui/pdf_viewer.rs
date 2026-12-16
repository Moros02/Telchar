use super::stile;
use super::toolbar::{con_tooltip, strato_menu};
use crate::app::{id_scroll_pdf, Message, PdfEventMsg, Telchar};
use crate::command::{self, Command};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::{
    button, column, container, horizontal_space, image, mouse_area, row, scrollable, text,
    tooltip, Column, Space, Stack,
};
use iced::{Alignment, Background, Color, Element, Fill, Length, Padding};
use telchar_pdf::units::{
    pt_to_px, PageLayout, DPI_BASE, MARGINE_PX, SPAZIO_PAGINE_PX,
};

/// Pagine adiacenti a quelle visibili mostrate (e richieste al worker).
const BUFFER_PAGINE: usize = 1;

fn barra() -> Scrollbar {
    Scrollbar::new().width(4.0).scroller_width(4.0)
}

pub fn etichetta_zoom(zoom_milli: u32) -> String {
    format!("{}%", zoom_milli / 10)
}

fn vista_pagina<'a>(
    app: &'a Telchar,
    pagina: usize,
    larghezza: f32,
    altezza: f32,
) -> Element<'a, Message> {
    let base: Element<'a, Message> = match app.pagine_pdf.get(&pagina) {
        Some((_, handle)) => image(handle.clone())
            .width(Length::Fixed(larghezza))
            .height(Length::Fixed(altezza))
            .into(),
        None => container(text(format!("Pagina {}", pagina + 1)).size(12))
            .width(Length::Fixed(larghezza))
            .height(Length::Fixed(altezza))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .style(container::bordered_box)
            .into(),
    };

    match &app.overlay {
        Some(overlay) if overlay.rect.page == pagina => {
            let r = overlay.rect;
            let x = pt_to_px(r.x_pt, app.zoom_milli, DPI_BASE);
            let y = pt_to_px(r.y_pt, app.zoom_milli, DPI_BASE);
            let w = pt_to_px(r.width_pt, app.zoom_milli, DPI_BASE).max(4.0);
            let h = pt_to_px(r.height_pt, app.zoom_milli, DPI_BASE).max(4.0);

            let riquadro = container(Space::new(Length::Fixed(w), Length::Fixed(h))).style(|_| {
                container::Style {
                    background: Some(Background::Color(Color {
                        r: 1.0,
                        g: 0.92,
                        b: 0.0,
                        a: 0.4,
                    })),
                    ..container::Style::default()
                }
            });
            let strato = container(riquadro)
                .padding(Padding {
                    top: y,
                    right: 0.0,
                    bottom: 0.0,
                    left: x,
                })
                .width(Length::Fixed(larghezza))
                .height(Length::Fixed(altezza));

            Stack::new()
                .push(base)
                .push(strato)
                .width(Length::Fixed(larghezza))
                .height(Length::Fixed(altezza))
                .into()
        }
        _ => base,
    }
}

fn contenuto<'a>(app: &'a Telchar, layout: &PageLayout) -> Element<'a, Message> {
    let intervallo =
        layout.buffered_range(app.pdf_scroll.y, app.pdf_scroll.altezza, BUFFER_PAGINE);

    let mut pagine: Column<'a, Message> = Column::new()
        .spacing(SPAZIO_PAGINE_PX)
        .padding(MARGINE_PX)
        .align_x(Alignment::Center);

    for i in 0..layout.len() {
        let (w, h) = layout.page_size_px(i).unwrap_or((0.0, 0.0));
        if intervallo.contains(&i) {
            pagine = pagine.push(vista_pagina(app, i, w, h));
        } else {
            pagine = pagine.push(Space::new(Length::Fixed(w), Length::Fixed(h)));
        }
    }

    let area = mouse_area(pagine)
        .on_move(|p| Message::Pdf(PdfEventMsg::Moved(p)))
        .on_right_press(Message::Pdf(PdfEventMsg::RightClicked));

    scrollable(area)
        .id(id_scroll_pdf())
        .direction(Direction::Both {
            vertical: barra(),
            horizontal: barra(),
        })
        .on_scroll(|vp| Message::Pdf(PdfEventMsg::Scrolled(vp)))
        .width(Fill)
        .height(Fill)
        .into()
}

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let kb_map = app.mappa_keybindings();
    let layout = app.pdf_layout.as_ref();
    let ha_pdf = layout.is_some_and(|l| !l.is_empty());

    let etichetta_pagina = if ha_pdf {
        format!("Pagina {} / {}", app.pagina_corrente + 1, app.total_pages)
    } else {
        "Pagina - / -".to_string()
    };

    let btn_apri_pdf = con_tooltip(
        button(text("Apri PDF").size(12))
            .padding([3, 8])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::OpenPdf)),
        command::etichetta_con_scorciatoia("Apri PDF", &Command::OpenPdf, &kb_map),
        tooltip::Position::Bottom,
    );

    let btn_prev_page = con_tooltip(
        button(text("<").size(12))
            .padding([3, 8])
            .style(stile::bottone_barra)
            .on_press_maybe(
                (ha_pdf && app.pagina_corrente > 0)
                    .then_some(Message::Command(Command::PdfPrevPage)),
            ),
        command::etichetta_con_scorciatoia("Pagina precedente", &Command::PdfPrevPage, &kb_map),
        tooltip::Position::Bottom,
    );

    let btn_next_page = con_tooltip(
        button(text(">").size(12))
            .padding([3, 8])
            .style(stile::bottone_barra)
            .on_press_maybe(
                (ha_pdf && app.pagina_corrente + 1 < app.total_pages)
                    .then_some(Message::Command(Command::PdfNextPage)),
            ),
        command::etichetta_con_scorciatoia("Pagina successiva", &Command::PdfNextPage, &kb_map),
        tooltip::Position::Bottom,
    );

    let btn_zoom_out = con_tooltip(
        button(text("-").size(12))
            .padding([3, 8])
            .style(stile::bottone_barra)
            .on_press_maybe(ha_pdf.then_some(Message::Command(Command::PdfZoomOut))),
        command::etichetta_con_scorciatoia("Riduci zoom", &Command::PdfZoomOut, &kb_map),
        tooltip::Position::Bottom,
    );

    let btn_zoom_in = con_tooltip(
        button(text("+").size(12))
            .padding([3, 8])
            .style(stile::bottone_barra)
            .on_press_maybe(ha_pdf.then_some(Message::Command(Command::PdfZoomIn))),
        command::etichetta_con_scorciatoia("Aumenta zoom", &Command::PdfZoomIn, &kb_map),
        tooltip::Position::Bottom,
    );

    let pulsanti = row![
        btn_apri_pdf,
        btn_prev_page,
        text(etichetta_pagina).size(12).color(stile::TESTO_CHIARO),
        btn_next_page,
        horizontal_space(),
        btn_zoom_out,
        text(etichetta_zoom(app.zoom_milli))
            .size(12)
            .color(stile::TESTO_CHIARO),
        btn_zoom_in,
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let corpo: Element<'_, Message> = match layout {
        Some(l) if !l.is_empty() => contenuto(app, l),
        _ => {
            let testo_vuoto = match command::scorciatoia_per_comando(&Command::Build, &kb_map) {
                Some(sc) => format!("Nessun PDF: compila il documento con {sc} oppure usa Apri PDF."),
                None => "Nessun PDF: compila il documento oppure usa Apri PDF.".to_string(),
            };
            container(
                text(testo_vuoto)
                    .size(13)
                    .color(Color::from_rgb(0.20, 0.22, 0.24)),
            )
            .width(Fill)
            .height(Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .into()
        }
    };

    // Superficie interna grigia (#A7A7A7)
    let viewport_grigio = container(corpo)
        .width(Fill)
        .height(Fill)
        .style(stile::area_pdf);

    let mut pannello = column![pulsanti].spacing(6).height(Fill);
    if let Some(errore) = &app.errore_pdf {
        pannello = pannello.push(
            text(format!("Errore PDF: {errore}"))
                .size(12)
                .color(Color::from_rgb(1.0, 0.55, 0.55)),
        );
    }
    pannello = pannello.push(viewport_grigio);

    // Cornice esterna da 10 px in #34454C come da specifica (`border: 10px solid #34454C`).
    let riquadro = container(pannello)
        .padding(10)
        .width(Fill)
        .height(Fill)
        .style(stile::cornice_pdf);

    let base = mouse_area(riquadro).on_move(|p| Message::Pdf(PdfEventMsg::MovedPannello(p)));

    let mut pila = Stack::new().push(base).width(Fill).height(Fill);
    if let Some(menu) = &app.menu_pdf {
        pila = pila.push(strato_menu(
            menu.pannello,
            "Vai al sorgente",
            Message::Pdf(PdfEventMsg::VaiAlSorgente),
            Message::Pdf(PdfEventMsg::ChiudiMenu),
        ));
    }
    pila.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etichetta_zoom_in_percentuale() {
        assert_eq!(etichetta_zoom(1000), "100%");
        assert_eq!(etichetta_zoom(1250), "125%");
        assert_eq!(etichetta_zoom(500), "50%");
    }
}

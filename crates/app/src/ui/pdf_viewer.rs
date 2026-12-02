use crate::app::{Message, Telchar};
use crate::command::Command;
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::{
    button, column, container, horizontal_space, image, row, scrollable, text,
};
use iced::{Alignment, Element, Fill};

fn barra() -> Scrollbar {
    Scrollbar::new().width(4.0).scroller_width(4.0)
}

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let ha_pdf = app.pagina_handle.is_some();

    let etichetta_pagina = if ha_pdf {
        format!("Pagina {} / {}", app.pagina_corrente + 1, app.total_pages)
    } else {
        "Pagina - / -".to_string()
    };

    let pulsanti = row![
        button("<").padding([4, 10]).on_press_maybe(
            (ha_pdf && app.pagina_corrente > 0)
                .then_some(Message::Command(Command::PdfPrevPage))
        ),
        text(etichetta_pagina).size(13),
        button(">").padding([4, 10]).on_press_maybe(
            (ha_pdf && app.pagina_corrente + 1 < app.total_pages)
                .then_some(Message::Command(Command::PdfNextPage))
        ),
        horizontal_space(),
        button("-")
            .padding([4, 10])
            .on_press_maybe(ha_pdf.then_some(Message::Command(Command::PdfZoomOut))),
        text(format!("{:.0}%", app.zoom * 100.0)).size(13),
        button("+")
            .padding([4, 10])
            .on_press_maybe(ha_pdf.then_some(Message::Command(Command::PdfZoomIn))),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let corpo: Element<'_, Message> = match &app.pagina_handle {
        Some(handle) => scrollable(image(handle.clone()))
            .direction(Direction::Both {
                vertical: barra(),
                horizontal: barra(),
            })
            .width(Fill)
            .height(Fill)
            .into(),
        None => text("Nessun PDF: compila il documento con F5.")
            .size(13)
            .into(),
    };

    let mut pannello = column![pulsanti].spacing(6);
    if let Some(errore) = &app.errore_pdf {
        pannello = pannello.push(text(format!("Errore PDF: {errore}")).size(12));
    }
    pannello = pannello.push(corpo);

    container(pannello)
        .padding(4)
        .width(Fill)
        .height(Fill)
        .style(container::bordered_box)
        .into()
}

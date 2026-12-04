mod completion;
mod editor;
mod log_panel;
mod outline;
mod pdf_viewer;
mod toolbar;

use crate::app::{Message, Telchar};
use iced::widget::{column, container, Row};
use iced::{Element, Fill, Length};

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let mut centro: Row<'_, Message> = Row::new().spacing(8).height(Fill);

    // Pannello Outline attivabile da `Command::ToggleOutline`.
    if app.mostra_outline {
        centro = centro.push(outline::view(app));
    }

    centro = centro
        .push(
            container(editor::view(app))
                .width(Length::FillPortion(1))
                .height(Fill),
        )
        .push(
            container(pdf_viewer::view(app))
                .width(Length::FillPortion(1))
                .height(Fill),
        );

    column![toolbar::view(app), centro, log_panel::view(app)]
        .spacing(8)
        .padding(10)
        .into()
}

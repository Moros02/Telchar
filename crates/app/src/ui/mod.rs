mod editor;
mod log_panel;
mod pdf_viewer;
mod toolbar;

use crate::app::{Message, Telchar};
use iced::widget::{column, container, row};
use iced::{Element, Fill, Length};

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let centro = row![
        container(editor::view(app))
            .width(Length::FillPortion(1))
            .height(Fill),
        container(pdf_viewer::view(app))
            .width(Length::FillPortion(1))
            .height(Fill),
    ]
    .spacing(8)
    .height(Fill);

    column![toolbar::view(app), centro, log_panel::view(app)]
        .spacing(8)
        .padding(10)
        .into()
}

//! Pannello "File": i `.tex`/`.bib` della cartella del progetto, cliccabili.

use super::stile;
use crate::app::{Message, Telchar};
use crate::command::Command;
use iced::widget::{button, column, container, scrollable, text};
use iced::{Element, Fill, Padding};

pub fn view(app: &Telchar) -> Element<'_, Message> {
    let corpo: Element<'_, Message> = if app.elenco_progetto.is_empty() {
        text("Nessun file di progetto")
            .size(12)
            .color(stile::TESTO_ATTENUATO)
            .into()
    } else {
        let base = app.progetto.as_ref().map(|p| p.dir().to_path_buf());
        let voci: Vec<Element<'_, Message>> = app
            .elenco_progetto
            .iter()
            .map(|p| {
                let relativo = base
                    .as_deref()
                    .and_then(|b| p.strip_prefix(b).ok())
                    .unwrap_or(p.as_path())
                    .to_string_lossy()
                    .replace('\\', "/");
                // `*` modificato, `>` aperto in una scheda.
                let marca = match app.indice_scheda(p) {
                    Some(i) if app.scheda_modificata(i) => "* ",
                    Some(_) => "> ",
                    None => "  ",
                };
                let radice = app.progetto.as_ref().is_some_and(|pr| pr.root == *p);
                let etichetta = format!("{marca}{relativo}{}", if radice { "  (root)" } else { "" });
                button(text(etichetta).size(12).color(stile::TESTO_CHIARO))
                    .style(button::text)
                    .padding(Padding {
                        top: 3.0,
                        right: 6.0,
                        bottom: 3.0,
                        left: 6.0,
                    })
                    .width(Fill)
                    .on_press(Message::Command(Command::OpenProjectFile(p.clone())))
                    .into()
            })
            .collect();
        scrollable(column(voci).width(Fill)).height(Fill).into()
    };

    container(column![text("File del progetto").size(13).color(stile::TESTO_CHIARO), corpo].spacing(8))
        .padding(10)
        .width(Fill)
        .height(Fill)
        .style(stile::contenitore_slate)
        .into()
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod command;
mod dialogs;
mod editor;
mod fs_logic;
mod io;
mod settings_io;
mod ui;
mod watcher;

use app::Telchar;
use iced::Theme;

pub fn main() -> iced::Result {
    installa_crash_log();

    iced::application(Telchar::title, Telchar::update, ui::view)
        .theme(|_| Theme::Dark)
        .subscription(Telchar::subscription)
        .run_with(Telchar::new)
}

/// In release su Windows non c'e' console: i panic andrebbero persi.
/// Li scriviamo in `<temp>/telchar-crash.log`.
fn installa_crash_log() {
    let predefinito = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        let percorso = std::env::temp_dir().join("telchar-crash.log");
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(percorso)
        {
            let _ = writeln!(f, "{info}\n{}\n", std::backtrace::Backtrace::force_capture());
        }
        predefinito(info);
    }));
}

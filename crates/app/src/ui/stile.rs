use iced::widget::{button, container, text_editor};
use iced::{Background, Border, Color, Shadow, Theme};

/// Colore principale di barre, outline, terminale e cornice PDF (#34454C).
pub const SLATE_SCURO: Color = Color::from_rgb(0x34 as f32 / 255.0, 0x45 as f32 / 255.0, 0x4C as f32 / 255.0);

/// Sfondo dell'area di editing centrale (#12354E).
pub const BLU_EDITOR: Color = Color::from_rgb(0x12 as f32 / 255.0, 0x35 as f32 / 255.0, 0x4E as f32 / 255.0);

/// Sfondo dell'area di anteprima PDF (#A7A7A7).
pub const GRIGIO_PDF: Color = Color::from_rgb(0xA7 as f32 / 255.0, 0xA7 as f32 / 255.0, 0xA7 as f32 / 255.0);

/// Filetto sottile per separare barre e pannelli adiacenti dello stesso colore.
pub const BORDO_SEPARATORE: Color = Color::from_rgb(0x49 as f32 / 255.0, 0x5D as f32 / 255.0, 0x66 as f32 / 255.0);

/// Testo principale chiaro su sfondi scuri.
pub const TESTO_CHIARO: Color = Color::from_rgb(0.92, 0.94, 0.96);

/// Testo secondario / etichette.
pub const TESTO_ATTENUATO: Color = Color::from_rgb(0.72, 0.77, 0.80);

pub fn contenitore_slate(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SLATE_SCURO)),
        border: Border {
            color: BORDO_SEPARATORE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(TESTO_CHIARO),
        ..container::Style::default()
    }
}

pub fn contenitore_editor(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BLU_EDITOR)),
        border: Border {
            color: BORDO_SEPARATORE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(TESTO_CHIARO),
        ..container::Style::default()
    }
}

/// Cornice esterna da 10 px in #34454C attorno al viewer PDF.
pub fn cornice_pdf(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SLATE_SCURO)),
        border: Border {
            color: BORDO_SEPARATORE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(TESTO_CHIARO),
        ..container::Style::default()
    }
}

/// Area interna del PDF con sfondo #A7A7A7.
pub fn area_pdf(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(GRIGIO_PDF)),
        border: Border::default(),
        text_color: Some(Color::from_rgb(0.15, 0.17, 0.19)),
        ..container::Style::default()
    }
}

pub fn stile_text_editor(_theme: &Theme, _status: text_editor::Status) -> text_editor::Style {
    text_editor::Style {
        background: Background::Color(BLU_EDITOR),
        border: Border::default(),
        icon: TESTO_ATTENUATO,
        placeholder: TESTO_ATTENUATO,
        value: TESTO_CHIARO,
        selection: Color::from_rgba(0.26, 0.52, 0.78, 0.45),
    }
}

pub fn stile_terminale(_theme: &Theme, _status: text_editor::Status) -> text_editor::Style {
    text_editor::Style {
        background: Background::Color(SLATE_SCURO),
        border: Border::default(),
        icon: TESTO_ATTENUATO,
        placeholder: TESTO_ATTENUATO,
        value: TESTO_CHIARO,
        selection: Color::from_rgba(0.35, 0.55, 0.65, 0.45),
    }
}

pub fn bottone_barra(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Some(Background::Color(Color::from_rgb(0.26, 0.35, 0.39))),
        button::Status::Pressed => Some(Background::Color(BLU_EDITOR)),
        button::Status::Disabled => Some(Background::Color(Color::from_rgba(0.20, 0.27, 0.30, 0.5))),
        button::Status::Active => Some(Background::Color(Color::from_rgb(0.23, 0.31, 0.35))),
    };
    let text_color = match status {
        button::Status::Disabled => Color::from_rgba(0.72, 0.77, 0.80, 0.45),
        _ => TESTO_CHIARO,
    };
    button::Style {
        background: bg,
        text_color,
        border: Border {
            color: BORDO_SEPARATORE,
            width: 1.0,
            radius: 3.0.into(),
        },
        shadow: Shadow::default(),
    }
}
pub fn stile_divisore(_theme: &Theme, attivo: bool) -> container::Style {
    let colore = if attivo {
        Color::from_rgb(0x5C as f32 / 255.0, 0x87 as f32 / 255.0, 0x99 as f32 / 255.0)
    } else {
        SLATE_SCURO
    };
    container::Style {
        background: Some(Background::Color(colore)),
        border: Border {
            color: BORDO_SEPARATORE,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    }
}
/// Contenitore di una scheda (attiva piu' chiara).
pub fn contenitore_scheda(_theme: &Theme, attiva: bool) -> container::Style {
    let sfondo = if attiva {
        BLU_EDITOR
    } else {
        Color::from_rgb(0.23, 0.31, 0.35)
    };
    container::Style {
        background: Some(Background::Color(sfondo)),
        border: Border {
            color: if attiva {
                Color::from_rgb(0x5C as f32 / 255.0, 0x87 as f32 / 255.0, 0x99 as f32 / 255.0)
            } else {
                BORDO_SEPARATORE
            },
            width: 1.0,
            radius: 3.0.into(),
        },
        text_color: Some(TESTO_CHIARO),
        ..container::Style::default()
    }
}

/// Bottoni dentro una scheda (nome e chiusura): trasparenti, evidenziati al passaggio.
pub fn bottone_scheda(_theme: &Theme, status: button::Status, attiva: bool) -> button::Style {
    let sfondo = match status {
        button::Status::Hovered | button::Status::Pressed => {
            Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.10)))
        }
        _ => None,
    };
    button::Style {
        background: sfondo,
        text_color: if attiva { TESTO_CHIARO } else { TESTO_ATTENUATO },
        border: Border::default(),
        shadow: Shadow::default(),
    }
}

/// Banner non bloccante "file modificato su disco".
pub fn banner(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgb(0.40, 0.33, 0.12))),
        border: Border {
            color: Color::from_rgb(0.75, 0.62, 0.20),
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(TESTO_CHIARO),
        ..container::Style::default()
    }
}

/// Barra Find & Replace.
pub fn barra_ricerca(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SLATE_SCURO)),
        border: Border {
            color: BORDO_SEPARATORE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(TESTO_CHIARO),
        ..container::Style::default()
    }
}

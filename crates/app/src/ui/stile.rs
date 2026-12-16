use iced::widget::{button, container, text_editor};
use iced::{Background, Border, Color, Shadow, Theme, Vector};
use telchar_core::{EditorTheme, RgbColor, RgbaColor, TokenStyleFlags};
use telchar_syntax::highlight::SyntaxTokenKind;

/// Colore principale di barre, outline, terminale e cornice PDF (#34454C).
pub const SLATE_SCURO: Color =
    Color::from_rgb(0x34 as f32 / 255.0, 0x45 as f32 / 255.0, 0x4C as f32 / 255.0);

/// Sfondo blu ardesia di riferimento per controlli UI (#12354E).
pub const BLU_EDITOR: Color =
    Color::from_rgb(0x12 as f32 / 255.0, 0x35 as f32 / 255.0, 0x4E as f32 / 255.0);

/// Sfondo dell'area di anteprima PDF (#A7A7A7).
pub const GRIGIO_PDF: Color =
    Color::from_rgb(0xA7 as f32 / 255.0, 0xA7 as f32 / 255.0, 0xA7 as f32 / 255.0);

/// Filetto sottile per separare barre e pannelli adiacenti dello stesso colore.
pub const BORDO_SEPARATORE: Color =
    Color::from_rgb(0x49 as f32 / 255.0, 0x5D as f32 / 255.0, 0x66 as f32 / 255.0);

/// Testo principale chiaro su sfondi scuri.
pub const TESTO_CHIARO: Color = Color::from_rgb(0.92, 0.94, 0.96);

/// Testo secondario / etichette.
pub const TESTO_ATTENUATO: Color = Color::from_rgb(0.72, 0.77, 0.80);

pub fn rgb_to_color(c: RgbColor) -> Color {
    Color::from_rgb8(c.r, c.g, c.b)
}

pub fn rgba_to_color(c: RgbaColor) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a as f32 / 255.0)
}

/// Risolve il colore `iced` di un token sintattico in base al tema dell'editor.
pub fn colore_token(tema: &EditorTheme, kind: SyntaxTokenKind) -> Color {
    let s = &tema.syntax;
    let rgb = match kind {
        SyntaxTokenKind::Text => tema.surface.foreground,
        SyntaxTokenKind::MathText => s.math_text,
        SyntaxTokenKind::MathDelimiter => s.math_delimiter,
        SyntaxTokenKind::MathCommand => s.math_command,
        SyntaxTokenKind::EnvCommand => s.env_command,
        SyntaxTokenKind::EnvName => s.env_name,
        SyntaxTokenKind::StructureCommand => s.structure_command,
        SyntaxTokenKind::Command => s.command,
        SyntaxTokenKind::LineBreak => s.line_break,
        SyntaxTokenKind::SpecialChar => s.special_char,
        SyntaxTokenKind::Braces => s.braces,
        SyntaxTokenKind::Comment => s.comment,
    };
    rgb_to_color(rgb)
}

/// Risolve gli attributi tipografici (`bold`, `italic`) di un token sintattico in base al tema.
pub fn stile_token(tema: &EditorTheme, kind: SyntaxTokenKind) -> TokenStyleFlags {
    let s = &tema.syntax_styles;
    match kind {
        SyntaxTokenKind::Text => s.text,
        SyntaxTokenKind::MathText => s.math_text,
        SyntaxTokenKind::MathDelimiter => s.math_delimiter,
        SyntaxTokenKind::MathCommand => s.math_command,
        SyntaxTokenKind::EnvCommand => s.env_command,
        SyntaxTokenKind::EnvName => s.env_name,
        SyntaxTokenKind::StructureCommand => s.structure_command,
        SyntaxTokenKind::Command => s.command,
        SyntaxTokenKind::LineBreak => s.line_break,
        SyntaxTokenKind::SpecialChar => s.special_char,
        SyntaxTokenKind::Braces => s.braces,
        SyntaxTokenKind::Comment => s.comment,
    }
}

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

pub fn contenitore_editor(_theme: &Theme, tema_editor: &EditorTheme) -> container::Style {
    container::Style {
        background: Some(Background::Color(rgb_to_color(
            tema_editor.surface.background,
        ))),
        border: Border {
            color: rgb_to_color(tema_editor.surface.border),
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(rgb_to_color(tema_editor.surface.foreground)),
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

/// Cornice esterna di una finestra flottante ridimensionabile e trascinabile.
pub fn cornice_finestra_flottante(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SLATE_SCURO)),
        border: Border {
            color: Color::from_rgb(0x5C as f32 / 255.0, 0x87 as f32 / 255.0, 0x99 as f32 / 255.0),
            width: 1.5,
            radius: 4.0.into(),
        },
        text_color: Some(TESTO_CHIARO),
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 14.0,
        },
    }
}

/// Barra del titolo superiore trascinabile di una finestra flottante.
pub fn barra_titolo_finestra(_theme: &Theme) -> container::Style {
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

/// Area interna del PDF con sfondo #A7A7A7.
pub fn area_pdf(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(GRIGIO_PDF)),
        border: Border::default(),
        text_color: Some(Color::from_rgb(0.15, 0.17, 0.19)),
        ..container::Style::default()
    }
}

pub fn stile_text_editor(
    _theme: &Theme,
    _status: text_editor::Status,
    tema_editor: &EditorTheme,
) -> text_editor::Style {
    let fg = rgb_to_color(tema_editor.surface.foreground);
    let gutter_fg = rgb_to_color(tema_editor.surface.gutter_foreground);
    text_editor::Style {
        background: Background::Color(rgb_to_color(tema_editor.surface.background)),
        border: Border::default(),
        icon: gutter_fg,
        placeholder: gutter_fg,
        value: fg,
        selection: rgba_to_color(tema_editor.surface.selection),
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

/// Voce di menu a tendina con evidenziazione al passaggio del mouse o se attiva.
pub fn bottone_voce_menu(_theme: &Theme, status: button::Status, evidenziata: bool) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => {
            Some(Background::Color(Color::from_rgba(0.28, 0.48, 0.66, 0.35)))
        }
        _ if evidenziata => Some(Background::Color(Color::from_rgba(0.28, 0.48, 0.66, 0.22))),
        _ => None,
    };
    button::Style {
        background: bg,
        text_color: TESTO_CHIARO,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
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

/// Contenitore per tooltip con scorciatoia dinamica.
pub fn contenitore_tooltip(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgb8(34, 44, 50))),
        border: Border {
            color: BORDO_SEPARATORE,
            width: 1.0,
            radius: 4.0.into(),
        },
        text_color: Some(TESTO_CHIARO),
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 6.0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_name_usa_colore_e_stile_dedicati_in_tutti_i_temi_builtin() {
        for tema in EditorTheme::builtin_themes() {
            let colore = colore_token(&tema, SyntaxTokenKind::EnvName);
            assert_eq!(colore, rgb_to_color(tema.syntax.env_name));
            assert_ne!(colore, colore_token(&tema, SyntaxTokenKind::Comment));

            let flags = stile_token(&tema, SyntaxTokenKind::EnvName);
            assert_eq!(flags, tema.syntax_styles.env_name);
        }
    }
}

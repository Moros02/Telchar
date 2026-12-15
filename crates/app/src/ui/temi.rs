//! Schermata modale "Opzioni — Personalizzazione Temi":
//! - Tabella raggruppata per Superfici Editor e Token Sintattici LaTeX (con toggle B / I)
//! - Ispettore colore con campo esadecimale, slider RGB(A) e palette rapida
//! - Anteprima LaTeX dal vivo e salvataggio/esportazione in `.toml`

use super::finestra::{finestra_flottante, FinestraId};
use super::stile;
use crate::app::{
    colore_rgb_elemento, colore_rgba_elemento, stile_elemento, FinestraTemiState, Message,
    Telchar,
};
use crate::command::{Command, ThemeElement};
use iced::font::{Family, Style, Weight};
use iced::widget::{
    button, column, container, horizontal_space, mouse_area, pick_list, row, scrollable, slider,
    text, text_input, Column, Row, Space, Stack,
};
use iced::{Alignment, Background, Border, Color, Element, Fill, Font, Length, Size};
use std::fmt;
use telchar_core::{EditorTheme, RgbColor, RgbaColor};

const PALETTE_RAPIDA: [u32; 16] = [
    0xFFFFFF, 0x1E1F22, 0x12354E, 0xD4D4D4, 0xB00000, 0xF44747, 0x008000, 0x6A9955,
    0x006644, 0x4EC9B0, 0x0000CC, 0x569CD6, 0x800080, 0xC586C0, 0xD03000, 0xF2CC60,
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct OpzioneTema {
    id: String,
    name: String,
}

impl fmt::Display for OpzioneTema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}

fn separatore_orizzontale() -> Element<'static, Message> {
    container(Space::new(Fill, Length::Fixed(1.0)))
        .width(Fill)
        .height(Length::Fixed(1.0))
        .style(|_t| container::Style {
            background: Some(Background::Color(stile::BORDO_SEPARATORE)),
            ..container::Style::default()
        })
        .into()
}

fn intestazione_gruppo(titolo: &'static str) -> Element<'static, Message> {
    container(text(titolo).size(12).color(stile::TESTO_CHIARO))
        .padding([5, 10])
        .width(Fill)
        .style(|_t| container::Style {
            background: Some(Background::Color(Color::from_rgb8(49, 63, 71))),
            border: Border {
                color: stile::BORDO_SEPARATORE,
                width: 1.0,
                radius: 2.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

fn font_per_stile(bold: bool, italic: bool) -> Font {
    Font {
        family: Family::Monospace,
        weight: if bold { Weight::Bold } else { Weight::Normal },
        style: if italic { Style::Italic } else { Style::Normal },
        ..Font::MONOSPACE
    }
}

fn campione_elemento(el: ThemeElement) -> &'static str {
    match el {
        ThemeElement::SurfaceBackground => "Sfondo",
        ThemeElement::SurfaceForeground => "Testo normale",
        ThemeElement::SurfaceSelection => "Selezione",
        ThemeElement::SurfaceGutterForeground => "  42",
        ThemeElement::SurfaceBorder => "Bordo",
        ThemeElement::Comment => "% commento",
        ThemeElement::MathDelimiter => "$ ... $",
        ThemeElement::MathText => "x^2 + y^2",
        ThemeElement::MathCommand => "\\alpha \\frac",
        ThemeElement::EnvCommand => "\\begin \\end",
        ThemeElement::EnvName => "{equation}",
        ThemeElement::StructureCommand => "\\section",
        ThemeElement::Command => "\\textbf",
        ThemeElement::LineBreak => "\\\\",
        ThemeElement::SpecialChar => "& ~ # %",
        ThemeElement::Braces => "{ [ ] }",
    }
}

fn fonde_su_sfondo(fg: RgbaColor, bg: RgbColor) -> Color {
    let alpha = fg.a as f32 / 255.0;
    let inv = 1.0 - alpha;
    let r = (fg.r as f32 * alpha + bg.r as f32 * inv) / 255.0;
    let g = (fg.g as f32 * alpha + bg.g as f32 * inv) / 255.0;
    let b = (fg.b as f32 * alpha + bg.b as f32 * inv) / 255.0;
    Color::from_rgb(r, g, b)
}

fn riga_tabella_elemento(
    bozza: &EditorTheme,
    el: ThemeElement,
    selezionato: bool,
) -> Element<'static, Message> {
    let flags = stile_elemento(bozza, el);
    let rgba = colore_rgba_elemento(bozza, el);
    let swatch_color = if el.ha_alpha() {
        fonde_su_sfondo(rgba, bozza.surface.background)
    } else {
        stile::rgb_to_color(colore_rgb_elemento(bozza, el))
    };

    let btn_b: Element<'static, Message> = if el.supporta_stile_testo() {
        button(
            text("B")
                .size(11)
                .font(font_per_stile(true, false))
                .color(if flags.bold {
                    Color::from_rgb8(255, 214, 102)
                } else {
                    stile::TESTO_ATTENUATO
                }),
        )
        .padding([2, 7])
        .style(move |t, s| stile::bottone_voce_menu(t, s, flags.bold))
        .on_press(Message::Command(Command::ToggleThemeElementBold(el)))
        .into()
    } else {
        container(text("—").size(11).color(stile::TESTO_ATTENUATO))
            .width(Length::Fixed(24.0))
            .center_x(Length::Fixed(24.0))
            .into()
    };

    let btn_i: Element<'static, Message> = if el.supporta_stile_testo() {
        button(
            text("I")
                .size(11)
                .font(font_per_stile(false, true))
                .color(if flags.italic {
                    Color::from_rgb8(255, 214, 102)
                } else {
                    stile::TESTO_ATTENUATO
                }),
        )
        .padding([2, 8])
        .style(move |t, s| stile::bottone_voce_menu(t, s, flags.italic))
        .on_press(Message::Command(Command::ToggleThemeElementItalic(el)))
        .into()
    } else {
        container(text("—").size(11).color(stile::TESTO_ATTENUATO))
            .width(Length::Fixed(24.0))
            .center_x(Length::Fixed(24.0))
            .into()
    };

    let riquadro_colore = container(Space::new(Length::Fixed(24.0), Length::Fixed(16.0)))
        .width(Length::Fixed(24.0))
        .height(Length::Fixed(16.0))
        .style(move |_t| container::Style {
            background: Some(Background::Color(swatch_color)),
            border: Border {
                color: stile::BORDO_SEPARATORE,
                width: 1.0,
                radius: 2.0.into(),
            },
            ..container::Style::default()
        });

    let sfondo_campione = stile::rgb_to_color(bozza.surface.background);
    let colore_testo_campione = if el == ThemeElement::SurfaceBackground {
        stile::rgb_to_color(bozza.surface.foreground)
    } else {
        swatch_color
    };

    let pillola_campione = container(
        text(campione_elemento(el))
            .size(11)
            .font(font_per_stile(flags.bold, flags.italic))
            .color(colore_testo_campione),
    )
    .padding([2, 8])
    .width(Length::Fixed(118.0))
    .style(move |_t| container::Style {
        background: Some(Background::Color(sfondo_campione)),
        border: Border {
            color: stile::BORDO_SEPARATORE,
            width: 1.0,
            radius: 3.0.into(),
        },
        ..container::Style::default()
    });

    let hex_etichetta = if el.ha_alpha() {
        rgba.to_hex_string()
    } else {
        colore_rgb_elemento(bozza, el).to_hex_string()
    };

    let riga = row![
        container(
            text(el.identificatore())
                .size(12)
                .color(stile::TESTO_CHIARO)
        )
        .width(Fill),
        btn_b,
        btn_i,
        riquadro_colore,
        container(text(hex_etichetta).size(11).color(stile::TESTO_ATTENUATO))
            .width(Length::Fixed(70.0)),
        pillola_campione,
    ]
    .spacing(8)
    .padding([4, 8])
    .align_y(Alignment::Center)
    .width(Fill);

    let contenitore_riga = container(riga).width(Fill).style(move |_t| {
        if selezionato {
            container::Style {
                background: Some(Background::Color(Color::from_rgba(0.28, 0.48, 0.66, 0.32))),
                border: Border {
                    color: Color::from_rgb8(92, 148, 196),
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..container::Style::default()
            }
        } else {
            container::Style {
                background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.02))),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..container::Style::default()
            }
        }
    });

    mouse_area(contenitore_riga)
        .on_press(Message::Command(Command::SelectThemeElement(el)))
        .into()
}

fn riga_slider_canale(
    etichetta: &'static str,
    valore: u8,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
    canale: char,
) -> Element<'static, Message> {
    row![
        container(text(etichetta).size(12).color(stile::TESTO_CHIARO))
            .width(Length::Fixed(22.0)),
        slider(0..=255u8, valore, move |v| {
            let (nr, ng, nb, na) = match canale {
                'R' => (v, g, b, a),
                'G' => (r, v, b, a),
                'B' => (r, g, v, a),
                _ => (r, g, b, v),
            };
            Message::Command(Command::UpdateThemeElementChannel {
                r: nr,
                g: ng,
                b: nb,
                a: na,
            })
        })
        .width(Fill),
        container(text(format!("{valore:3}")).size(11).color(stile::TESTO_ATTENUATO))
            .width(Length::Fixed(30.0)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill)
    .into()
}

fn anteprima_latex_dal_vivo(bozza: &EditorTheme) -> Element<'static, Message> {
    let bg = stile::rgb_to_color(bozza.surface.background);
    let border = stile::rgb_to_color(bozza.surface.border);
    let gutter_fg = stile::rgb_to_color(bozza.surface.gutter_foreground);
    let fg = stile::rgb_to_color(bozza.surface.foreground);
    let sel_bg = fonde_su_sfondo(bozza.surface.selection, bozza.surface.background);
    let text_flags = bozza.syntax_styles.text;

    let tok = |col: RgbColor, flags: telchar_core::TokenStyleFlags, s: &'static str| {
        text(s)
            .size(12)
            .font(font_per_stile(flags.bold, flags.italic))
            .color(stile::rgb_to_color(col))
    };

    let frammento_selezionato = container(
        text("selezione")
            .size(12)
            .font(font_per_stile(text_flags.bold, text_flags.italic))
            .color(fg),
    )
    .padding([0, 3])
    .style(move |_t| container::Style {
        background: Some(Background::Color(sel_bg)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 2.0.into(),
        },
        ..container::Style::default()
    });

    let righe = column![
        row![
            text("1 ").size(12).font(Font::MONOSPACE).color(gutter_fg),
            tok(
                bozza.syntax.comment,
                bozza.syntax_styles.comment,
                "% Anteprima tema personalizzato"
            ),
        ],
        row![
            text("2 ").size(12).font(Font::MONOSPACE).color(gutter_fg),
            tok(
                bozza.syntax.structure_command,
                bozza.syntax_styles.structure_command,
                "\\section"
            ),
            tok(bozza.syntax.braces, bozza.syntax_styles.braces, "{"),
            text("Introduzione")
                .size(12)
                .font(font_per_stile(text_flags.bold, text_flags.italic))
                .color(fg),
            tok(bozza.syntax.braces, bozza.syntax_styles.braces, "}"),
        ],
        row![
            text("3 ").size(12).font(Font::MONOSPACE).color(gutter_fg),
            text("Testo ")
                .size(12)
                .font(font_per_stile(text_flags.bold, text_flags.italic))
                .color(fg),
            tok(bozza.syntax.command, bozza.syntax_styles.command, "\\textbf"),
            tok(bozza.syntax.braces, bozza.syntax_styles.braces, "{"),
            text("chiaro")
                .size(12)
                .font(font_per_stile(text_flags.bold, text_flags.italic))
                .color(fg),
            tok(bozza.syntax.braces, bozza.syntax_styles.braces, "}"),
            text(" ")
                .size(12)
                .font(Font::MONOSPACE)
                .color(fg),
            frammento_selezionato,
            text(" ")
                .size(12)
                .font(Font::MONOSPACE)
                .color(fg),
            tok(
                bozza.syntax.math_delimiter,
                bozza.syntax_styles.math_delimiter,
                "$"
            ),
            tok(
                bozza.syntax.math_text,
                bozza.syntax_styles.math_text,
                "E=mc^2"
            ),
            tok(
                bozza.syntax.math_delimiter,
                bozza.syntax_styles.math_delimiter,
                "$"
            ),
        ]
        .align_y(Alignment::Center),
        row![
            text("4 ").size(12).font(Font::MONOSPACE).color(gutter_fg),
            tok(
                bozza.syntax.env_command,
                bozza.syntax_styles.env_command,
                "\\begin"
            ),
            tok(bozza.syntax.braces, bozza.syntax_styles.braces, "{"),
            tok(
                bozza.syntax.env_name,
                bozza.syntax_styles.env_name,
                "equation"
            ),
            tok(bozza.syntax.braces, bozza.syntax_styles.braces, "}"),
        ],
        row![
            text("5 ").size(12).font(Font::MONOSPACE).color(gutter_fg),
            text("  ")
                .size(12)
                .font(Font::MONOSPACE)
                .color(fg),
            tok(
                bozza.syntax.math_command,
                bozza.syntax_styles.math_command,
                "\\alpha"
            ),
            tok(
                bozza.syntax.special_char,
                bozza.syntax_styles.special_char,
                " & "
            ),
            tok(
                bozza.syntax.math_text,
                bozza.syntax_styles.math_text,
                "x_1 = 0 "
            ),
            tok(
                bozza.syntax.line_break,
                bozza.syntax_styles.line_break,
                "\\\\"
            ),
        ],
        row![
            text("6 ").size(12).font(Font::MONOSPACE).color(gutter_fg),
            tok(
                bozza.syntax.env_command,
                bozza.syntax_styles.env_command,
                "\\end"
            ),
            tok(bozza.syntax.braces, bozza.syntax_styles.braces, "{"),
            tok(
                bozza.syntax.env_name,
                bozza.syntax_styles.env_name,
                "equation"
            ),
            tok(bozza.syntax.braces, bozza.syntax_styles.braces, "}"),
        ],
    ]
    .spacing(3)
    .width(Fill);

    container(righe)
        .padding(10)
        .width(Fill)
        .style(move |_t| container::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                color: border,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// Costruisce la finestra flottante ridimensionabile per `Opzioni -> Temi -> Personalizza temi...`
/// vincolandola alla dimensione `viewport` corrente.
pub fn view_con_viewport<'a>(
    app: &Telchar,
    state: &'a FinestraTemiState,
    viewport: Size,
) -> Element<'a, Message> {
    let bozza = &state.bozza;
    let tutti_temi = app.impostazioni.available_themes();
    let opzioni_temi: Vec<OpzioneTema> = tutti_temi
        .iter()
        .map(|t| OpzioneTema {
            id: t.id.clone(),
            name: t.name.clone(),
        })
        .collect();
    let selezionato_base = opzioni_temi
        .iter()
        .find(|o| o.id == state.base.id)
        .cloned();

    let e_tema_salvato_personalizzato = !EditorTheme::is_builtin_id(&bozza.id)
        && app
            .impostazioni
            .custom_themes
            .iter()
            .any(|t| t.id == bozza.id);

    // --- Intestazione secondaria ---
    let mut header_row = row![
        text("Anteprima dal vivo attiva sull'editor. I temi personalizzati sono salvati in formato .toml.")
            .size(11)
            .color(stile::TESTO_ATTENUATO)
            .width(Fill),
        button(text("Esporta .toml...").size(12))
            .padding([5, 10])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::ExportThemeDraft)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    if state.modificata {
        header_row = header_row.push(
            text("● Modifiche non salvate")
                .size(11)
                .color(Color::from_rgb8(245, 194, 66)),
        );
    }

    // --- Barra selezione base / nome / duplicazione ---
    let id_elimina = bozza.id.clone();
    let mut barra_identita = row![
        text("Base:").size(12).color(stile::TESTO_CHIARO),
        pick_list(opzioni_temi, selezionato_base, |scelto: OpzioneTema| {
            Message::Command(Command::SelectThemeBase(scelto.id))
        })
        .text_size(12)
        .width(Length::Fixed(155.0)),
        text("Nome:").size(12).color(stile::TESTO_CHIARO),
        text_input("Nome del tema personalizzato", &bozza.name)
            .on_input(|s| Message::Command(Command::UpdateThemeDraftName(s)))
            .size(12)
            .padding([5, 8])
            .width(Fill),
        text(format!("{}.toml", bozza.id))
            .size(11)
            .color(stile::TESTO_ATTENUATO),
        button(text("Duplica").size(12))
            .padding([5, 10])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::DuplicateThemeDraft)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    if e_tema_salvato_personalizzato {
        barra_identita = barra_identita.push(
            button(text("Elimina").size(12))
                .padding([5, 10])
                .style(stile::bottone_barra)
                .on_press(Message::Command(Command::DeleteCustomTheme(id_elimina))),
        );
    }

    // --- Colonna sinistra: tabella stile TeXstudio ---
    let intestazione_colonne = row![
        container(text("Identificatore").size(11).color(stile::TESTO_ATTENUATO))
            .width(Fill),
        container(
            text("B")
                .size(11)
                .font(font_per_stile(true, false))
                .color(stile::TESTO_ATTENUATO)
        )
        .width(Length::Fixed(24.0))
        .center_x(Length::Fixed(24.0)),
        container(
            text("I")
                .size(11)
                .font(font_per_stile(false, true))
                .color(stile::TESTO_ATTENUATO)
        )
        .width(Length::Fixed(24.0))
        .center_x(Length::Fixed(24.0)),
        container(text("Col.").size(11).color(stile::TESTO_ATTENUATO))
            .width(Length::Fixed(24.0)),
        container(text("Hex").size(11).color(stile::TESTO_ATTENUATO))
            .width(Length::Fixed(70.0)),
        container(text("Anteprima").size(11).color(stile::TESTO_ATTENUATO))
            .width(Length::Fixed(118.0)),
    ]
    .spacing(8)
    .padding([2, 8])
    .align_y(Alignment::Center)
    .width(Fill);

    let mut righe_tabella: Column<'static, Message> = Column::new()
        .spacing(3)
        .width(Fill)
        .push(intestazione_gruppo("Superfici Editor"));

    for el in ThemeElement::SUPERFICI {
        righe_tabella =
            righe_tabella.push(riga_tabella_elemento(bozza, el, state.selezionato == el));
    }

    righe_tabella = righe_tabella
        .push(Space::new(Fill, Length::Fixed(6.0)))
        .push(intestazione_gruppo("Evidenziazione della sintassi LaTeX"));

    for el in ThemeElement::SINTASSI {
        righe_tabella =
            righe_tabella.push(riga_tabella_elemento(bozza, el, state.selezionato == el));
    }

    let pannello_tabella = column![
        intestazione_colonne,
        separatore_orizzontale(),
        scrollable(righe_tabella.padding([4, 4]))
            .width(Fill)
            .height(Fill),
    ]
    .spacing(4)
    .width(Fill)
    .height(Fill);

    // --- Colonna destra: ispettore colore + anteprima LaTeX ---
    let sel = state.selezionato;
    let rgba_corrente = colore_rgba_elemento(bozza, sel);
    let rgba_base = colore_rgba_elemento(&state.base, sel);
    let swatch_corrente = if sel.ha_alpha() {
        fonde_su_sfondo(rgba_corrente, bozza.surface.background)
    } else {
        stile::rgb_to_color(colore_rgb_elemento(bozza, sel))
    };
    let swatch_base = if sel.ha_alpha() {
        fonde_su_sfondo(rgba_base, state.base.surface.background)
    } else {
        stile::rgb_to_color(colore_rgb_elemento(&state.base, sel))
    };

    let anteprima_confronto = row![
        column![
            text("Attuale").size(10).color(stile::TESTO_ATTENUATO),
            container(Space::new(Length::Fixed(58.0), Length::Fixed(26.0))).style(move |_t| {
                container::Style {
                    background: Some(Background::Color(swatch_corrente)),
                    border: Border {
                        color: stile::BORDO_SEPARATORE,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..container::Style::default()
                }
            }),
        ]
        .spacing(2),
        column![
            text("Base").size(10).color(stile::TESTO_ATTENUATO),
            container(Space::new(Length::Fixed(58.0), Length::Fixed(26.0))).style(move |_t| {
                container::Style {
                    background: Some(Background::Color(swatch_base)),
                    border: Border {
                        color: stile::BORDO_SEPARATORE,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..container::Style::default()
                }
            }),
        ]
        .spacing(2),
        horizontal_space(),
        button(text("Ripristina voce").size(11))
            .padding([5, 10])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::ResetSelectedThemeElement)),
    ]
    .spacing(8)
    .align_y(Alignment::End)
    .width(Fill);

    let hex_valido = state.hex_valido;
    let riga_hex = row![
        text("Hex:").size(12).color(stile::TESTO_CHIARO),
        text_input(
            if sel.ha_alpha() {
                "#RRGGBBAA"
            } else {
                "#RRGGBB"
            },
            &state.hex_input
        )
        .on_input(|s| Message::Command(Command::UpdateThemeElementHex(s)))
        .size(12)
        .padding([4, 8])
        .width(Length::Fixed(112.0)),
        text(if hex_valido {
            ""
        } else {
            "Formato non valido"
        })
        .size(11)
        .color(Color::from_rgb8(242, 128, 128)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    let mut sliders_col = column![
        riga_slider_canale(
            "R",
            rgba_corrente.r,
            rgba_corrente.r,
            rgba_corrente.g,
            rgba_corrente.b,
            rgba_corrente.a,
            'R',
        ),
        riga_slider_canale(
            "G",
            rgba_corrente.g,
            rgba_corrente.r,
            rgba_corrente.g,
            rgba_corrente.b,
            rgba_corrente.a,
            'G',
        ),
        riga_slider_canale(
            "B",
            rgba_corrente.b,
            rgba_corrente.r,
            rgba_corrente.g,
            rgba_corrente.b,
            rgba_corrente.a,
            'B',
        ),
    ]
    .spacing(4)
    .width(Fill);

    if sel.ha_alpha() {
        sliders_col = sliders_col.push(riga_slider_canale(
            "A",
            rgba_corrente.a,
            rgba_corrente.r,
            rgba_corrente.g,
            rgba_corrente.b,
            rgba_corrente.a,
            'A',
        ));
    }

    // Palette rapida a 2 righe da 8 colori
    let mut righe_palette: Column<'static, Message> = Column::new().spacing(4).width(Fill);
    for chunk in PALETTE_RAPIDA.chunks(8) {
        let mut r_swatches: Row<'static, Message> = Row::new().spacing(4);
        for &hex in chunk {
            let rgb = RgbColor::from_hex_u32(hex);
            let col = stile::rgb_to_color(rgb);
            let a_preservato = rgba_corrente.a;
            let swatch_btn = button(Space::new(Length::Fixed(24.0), Length::Fixed(18.0)))
                .padding(0)
                .style(move |_t, _s| button::Style {
                    background: Some(Background::Color(col)),
                    border: Border {
                        color: stile::BORDO_SEPARATORE,
                        width: 1.0,
                        radius: 2.0.into(),
                    },
                    ..button::Style::default()
                })
                .on_press(Message::Command(Command::UpdateThemeElementChannel {
                    r: rgb.r,
                    g: rgb.g,
                    b: rgb.b,
                    a: a_preservato,
                }));
            r_swatches = r_swatches.push(swatch_btn);
        }
        righe_palette = righe_palette.push(r_swatches);
    }

    let pannello_ispettore = scrollable(
        column![
            container(
                column![
                    text(sel.identificatore())
                        .size(13)
                        .color(stile::TESTO_CHIARO),
                    text(sel.descrizione())
                        .size(11)
                        .color(stile::TESTO_ATTENUATO),
                    anteprima_confronto,
                    riga_hex,
                    sliders_col,
                    text("Tavolozza rapida:")
                        .size(11)
                        .color(stile::TESTO_ATTENUATO),
                    righe_palette,
                ]
                .spacing(8)
                .width(Fill),
            )
            .padding(10)
            .width(Fill)
            .style(|_t| container::Style {
                background: Some(Background::Color(Color::from_rgb8(34, 44, 50))),
                border: Border {
                    color: stile::BORDO_SEPARATORE,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..container::Style::default()
            }),
            text("Anteprima sintassi LaTeX:")
                .size(12)
                .color(stile::TESTO_CHIARO),
            anteprima_latex_dal_vivo(bozza),
        ]
        .spacing(8)
        .padding([0, 4])
        .width(Fill),
    )
    .width(Length::Fixed(315.0))
    .height(Fill);

    let corpo = row![pannello_tabella, pannello_ispettore]
        .spacing(12)
        .width(Fill)
        .height(Fill);

    // --- Barra inferiore pulsanti ---
    let footer = row![
        button(text("Ripristina tutto").size(12))
            .padding([6, 12])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::ResetThemeDraft)),
        horizontal_space(),
        button(text("Annulla").size(12))
            .padding([6, 16])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::CloseThemeEditor)),
        button(text("Applica").size(12))
            .padding([6, 16])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::ApplyThemeEditor)),
        button(text("OK").size(12))
            .padding([6, 20])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::SaveAndCloseThemeEditor)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    let contenuto_finestra = container(
        column![
            header_row,
            barra_identita,
            separatore_orizzontale(),
            corpo,
            separatore_orizzontale(),
            footer,
        ]
        .spacing(10)
        .width(Fill)
        .height(Fill),
    )
    .padding(14)
    .width(Fill)
    .height(Fill);

    let finestra = finestra_flottante(
        FinestraId::Temi,
        "Opzioni — Personalizzazione Temi",
        &state.finestra,
        viewport,
        Message::Command(Command::CloseThemeEditor),
        Message::Finestra,
        contenuto_finestra,
    );

    let sfondo = mouse_area(
        container(Space::new(Fill, Fill))
            .width(Fill)
            .height(Fill)
            .style(|_t| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.62))),
                ..container::Style::default()
            }),
    )
    .on_press(Message::Finestra(
        super::finestra::FinestraMessage::AssorbiClick,
    ));

    Stack::with_children(vec![sfondo.into(), finestra]).into()
}
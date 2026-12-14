//! Schermata delle opzioni "Compilazione" ispirata a TeXstudio:
//! - Meta-comandi (`txs:///compile | txs:///view`, compilatore predefinito, visualizzatore,
//!   bibliografia, indice, glossario, catena PS)
//! - Comandi definiti dall'utente (es. `pdflatex -synctex=1 "&%" %.tex`) con anteprima espansa live
//! - Opzioni di compilazione e percorsi di ricerca aggiuntivi

use super::stile;
use crate::app::{FinestraCompilazioneState, Message, Telchar};
use crate::command::{AdditionalPathField, BuildFlagField, Command, MetaCommandField};
use iced::widget::{
    button, checkbox, column, container, horizontal_space, mouse_area, pick_list, row, scrollable,
    text, text_input, Column, Row, Space,
};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length};
use std::path::PathBuf;
use telchar_core::{risolvi_catena, CommandContext, ResolvedStep, StdoutPolicy};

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

fn intestazione_sezione(titolo: &'static str) -> Element<'static, Message> {
    row![
        separatore_orizzontale(),
        text(titolo).size(13).color(stile::TESTO_CHIARO),
        separatore_orizzontale(),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Fill)
    .into()
}

fn riga_meta_comando(
    etichetta: &'static str,
    campo: MetaCommandField,
    valore: &str,
    eseguibile: bool,
    preset: Vec<String>,
) -> Element<'static, Message> {
    let val_owned = valore.to_string();
    let selected = preset.iter().find(|p| p.as_str() == valore).cloned();

    let mut riga: Row<'static, Message> = Row::new()
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Fill)
        .push(
            container(text(etichetta).size(12).color(stile::TESTO_CHIARO))
                .width(Length::Fixed(310.0)),
        );

    if eseguibile {
        riga = riga.push(
            button(text("▶").size(11))
                .padding([4, 8])
                .style(stile::bottone_barra)
                .on_press(Message::Command(Command::RunMetaCommand(campo))),
        );
    } else {
        riga = riga.push(Space::new(Length::Fixed(28.0), Length::Fixed(1.0)));
    }

    riga = riga.push(
        text_input("txs:///...", &val_owned)
            .on_input(move |s| Message::Command(Command::UpdateMetaCommand(campo, s)))
            .size(12)
            .padding([5, 8])
            .width(Fill),
    );

    if !preset.is_empty() {
        riga = riga.push(
            pick_list(preset, selected, move |scelto| {
                Message::Command(Command::UpdateMetaCommand(campo, scelto))
            })
            .placeholder("Preset...")
            .text_size(11)
            .width(Length::Fixed(215.0)),
        );
    }

    riga.into()
}

fn riga_percorso_aggiuntivo(
    etichetta: &'static str,
    campo: AdditionalPathField,
    valore: &str,
    placeholder: &'static str,
) -> Element<'static, Message> {
    let val_owned = valore.to_string();
    row![
        container(text(etichetta).size(12).color(stile::TESTO_CHIARO))
            .width(Length::Fixed(190.0)),
        text_input(placeholder, &val_owned)
            .on_input(move |s| Message::Command(Command::UpdateAdditionalPath(campo, s)))
            .size(12)
            .padding([5, 8])
            .width(Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Fill)
    .into()
}

/// Costruisce l'overlay modale a schermo intero per `Opzioni -> Compilazione`.
pub fn view(app: &Telchar, state: &FinestraCompilazioneState) -> Element<'static, Message> {
    let bozza = &state.bozza;
    let meta = &bozza.meta;
    let opzioni = &bozza.opzioni;
    let percorsi = &bozza.percorsi_aggiuntivi;

    // --- Intestazione modale ---
    let mut header_row = row![
        column![
            text("Opzioni — Compilazione")
                .size(15)
                .color(stile::TESTO_CHIARO),
            text(
                "Segnaposto: % = nome base senza estensione, %.tex = file sorgente, \"&%\" = formato .fmt precompilato, | = catena comandi",
            )
            .size(11)
            .color(stile::TESTO_ATTENUATO),
        ]
        .spacing(2),
        horizontal_space(),
        button(text("Ripristina predefiniti").size(12))
            .padding([5, 10])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::ResetBuildOptions)),
        button(text("✕").size(12))
            .padding([5, 10])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::CloseBuildOptions)),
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

    // --- Sezione 1: Meta-comandi ---
    let opzioni_compilatore = bozza.opzioni_compilatore_disponibili();
    let sezione_meta = column![
        intestazione_sezione("Meta-comandi"),
        riga_meta_comando(
            "Compila e visualizza",
            MetaCommandField::CompilaEVisualizza,
            &meta.compila_e_visualizza,
            true,
            vec![
                "txs:///compile | txs:///view".to_string(),
                "txs:///compile".to_string(),
            ],
        ),
        riga_meta_comando(
            "Compilatore predefinito",
            MetaCommandField::CompilatorePredefinito,
            &meta.compilatore_predefinito,
            true,
            opzioni_compilatore,
        ),
        riga_meta_comando(
            "Visualizzatore predefinito",
            MetaCommandField::VisualizzatorePredefinito,
            &meta.visualizzatore_predefinito,
            false,
            vec![
                "txs:///view-pdf".to_string(),
                "txs:///view-pdf-internal --embedded".to_string(),
            ],
        ),
        riga_meta_comando(
            "Visualizzatore PDF",
            MetaCommandField::VisualizzatorePdf,
            &meta.visualizzatore_pdf,
            false,
            vec!["txs:///view-pdf-internal --embedded".to_string()],
        ),
        riga_meta_comando(
            "Strumento predefinito di generazione della Bibliografia",
            MetaCommandField::Bibliografia,
            &meta.bibliografia,
            true,
            vec!["txs:///biber".to_string(), "txs:///bibtex".to_string()],
        ),
        riga_meta_comando(
            "Strumento predefinito di generazione dell'indice",
            MetaCommandField::Indice,
            &meta.indice,
            true,
            vec!["txs:///makeindex".to_string()],
        ),
        riga_meta_comando(
            "Strumento predefinito di generazione del Glossario",
            MetaCommandField::Glossario,
            &meta.glossario,
            true,
            vec!["txs:///makeglossaries".to_string()],
        ),
        riga_meta_comando(
            "Catena PS",
            MetaCommandField::CatenaPs,
            &meta.catena_ps,
            false,
            vec!["txs:///latex | txs:///dvips | txs:///view-ps".to_string()],
        ),
    ]
    .spacing(6)
    .width(Fill);

    // --- Sezione 2: Comandi definiti dall'utente ---
    let mut lista_comandi_utente: Column<'static, Message> = Column::new().spacing(6).width(Fill);

    if bozza.comandi_utente.is_empty() {
        lista_comandi_utente = lista_comandi_utente.push(
            text(
                "Nessun comando utente definito. Premi «+ Aggiungi comando» oppure «+ Preset .fmt veloce» per inserire es. pdflatex -synctex=1 \"&%\" %.tex",
            )
            .size(11)
            .color(stile::TESTO_ATTENUATO),
        );
    } else {
        let totale = bozza.comandi_utente.len();
        for (idx, cmd) in bozza.comandi_utente.iter().enumerate() {
            let id_val = cmd.id.clone();
            let cmd_val = cmd.comando.clone();
            let is_default = !id_val.trim().is_empty()
                && meta.compilatore_predefinito.trim() == format!("txs:///{}", id_val.trim());

            let btn_usa = if is_default {
                button(text("✓ Attivo").size(11))
                    .padding([4, 8])
                    .style(stile::bottone_barra)
            } else {
                button(text("Usa").size(11))
                    .padding([4, 8])
                    .style(stile::bottone_barra)
                    .on_press(Message::Command(Command::SetUserCommandAsDefault(idx)))
            };

            let riga_cmd = row![
                text_input("NomeComando", &id_val)
                    .on_input(move |s| Message::Command(Command::UpdateUserCommandId(idx, s)))
                    .size(12)
                    .padding([5, 8])
                    .width(Length::Fixed(180.0)),
                button(text("▶").size(11))
                    .padding([4, 8])
                    .style(stile::bottone_barra)
                    .on_press(Message::Command(Command::RunUserCommand(idx))),
                text_input(r#"pdflatex -synctex=1 "&%" %.tex"#, &cmd_val)
                    .on_input(move |s| Message::Command(Command::UpdateUserCommandLine(idx, s)))
                    .size(12)
                    .padding([5, 8])
                    .width(Fill),
                btn_usa,
                button(text("▲").size(10))
                    .padding([4, 7])
                    .style(stile::bottone_barra)
                    .on_press_maybe((idx > 0).then_some(Message::Command(Command::MoveUserCommandUp(idx)))),
                button(text("▼").size(10))
                    .padding([4, 7])
                    .style(stile::bottone_barra)
                    .on_press_maybe(
                        (idx + 1 < totale)
                            .then_some(Message::Command(Command::MoveUserCommandDown(idx)))
                    ),
                button(text("−").size(12))
                    .padding([4, 8])
                    .style(stile::bottone_barra)
                    .on_press(Message::Command(Command::RemoveUserCommand(idx))),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Fill);

            lista_comandi_utente = lista_comandi_utente.push(riga_cmd);
        }
    }

    // Anteprima live della risoluzione della catena `compila_e_visualizza` sul file attivo
    let root_esempio = app
        .file_corrente
        .clone()
        .unwrap_or_else(|| PathBuf::from("documento.tex"));
    let ctx_preview = CommandContext::new(root_esempio);
    let (testo_preview, colore_preview) =
        match risolvi_catena(&meta.compila_e_visualizza, bozza, &ctx_preview) {
            Ok(passi) => {
                let descr: Vec<String> = passi
                    .into_iter()
                    .map(|p| match p {
                        ResolvedStep::External { raw_expanded, .. } => raw_expanded,
                        ResolvedStep::InternalPdfView { .. } => {
                            "[Visualizzatore PDF interno]".to_string()
                        }
                    })
                    .collect();
                (
                    format!("Anteprima catena attiva: {}", descr.join("  →  ")),
                    Color::from_rgb8(138, 212, 160),
                )
            }
            Err(err) => (
                format!("Attenzione nella risoluzione comandi: {err}"),
                Color::from_rgb8(242, 128, 128),
            ),
        };

    let barra_azioni_utente = row![
        button(text("+ Aggiungi comando").size(12))
            .padding([5, 10])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::AddUserCommand)),
        button(text(r#"+ Preset .fmt veloce (pdflatex -synctex=1 "&%" %.tex)"#).size(12))
            .padding([5, 10])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::AddFmtPresetCommand)),
        horizontal_space(),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    let box_anteprima = container(text(testo_preview).size(11).color(colore_preview))
        .padding([6, 10])
        .width(Fill)
        .style(|_t| container::Style {
            background: Some(Background::Color(Color::from_rgb8(34, 44, 50))),
            border: Border {
                color: stile::BORDO_SEPARATORE,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        });

    let sezione_utente = column![
        intestazione_sezione("Comandi definiti dall'utente"),
        lista_comandi_utente,
        barra_azioni_utente,
        box_anteprima,
    ]
    .spacing(8)
    .width(Fill);

    // --- Sezione 3: Opzioni di compilazione ---
    let colonna_flag_sx = column![
        checkbox(
            "Controlla e aggiorna la bibliografia prima della compilazione",
            opzioni.controlla_bibliografia,
        )
        .on_toggle(|_| Message::Command(Command::ToggleBuildFlag(
            BuildFlagField::ControllaBibliografia
        )))
        .text_size(12),
        checkbox(
            "Visualizza messaggi all'avvio della compilazione",
            opzioni.mostra_messaggi_avvio,
        )
        .on_toggle(|_| Message::Command(Command::ToggleBuildFlag(
            BuildFlagField::MostraMessaggiAvvio
        )))
        .text_size(12),
        checkbox(
            "Non aprire una nuova istanza del visualizzatore se il file DVI/PS/PDF è già aperto",
            opzioni.riusa_istanza_visualizzatore,
        )
        .on_toggle(|_| Message::Command(Command::ToggleBuildFlag(
            BuildFlagField::RiusaIstanzaVisualizzatore
        )))
        .text_size(12),
        checkbox(
            "Modalità interattiva (consente input su stdin durante la compilazione)",
            opzioni.modalita_interattiva_build,
        )
        .on_toggle(|_| Message::Command(Command::ToggleBuildFlag(
            BuildFlagField::ModalitaInterattivaBuild
        )))
        .text_size(12),
    ]
    .spacing(8)
    .width(Fill);

    let colonna_flag_dx = column![
        checkbox(
            "Sostituisci le variabili d'ambiente",
            opzioni.sostituisci_variabili_ambiente,
        )
        .on_toggle(|_| Message::Command(Command::ToggleBuildFlag(
            BuildFlagField::SostituisciVariabiliAmbiente
        )))
        .text_size(12),
        checkbox(
            "Mostra log in caso di errore di compilazione",
            opzioni.mostra_log_su_errore,
        )
        .on_toggle(|_| Message::Command(Command::ToggleBuildFlag(
            BuildFlagField::MostraLogSuErrore
        )))
        .text_size(12),
        checkbox(
            "Interpreta la definizione di comandi nei commenti magici",
            opzioni.interpreta_commenti_magici,
        )
        .on_toggle(|_| Message::Command(Command::ToggleBuildFlag(
            BuildFlagField::InterpretaCommentiMagici
        )))
        .text_size(12),
    ]
    .spacing(8)
    .width(Fill);

    let riga_stdout = row![
        container(
            text("Mostra lo standard output (stdout):")
                .size(12)
                .color(stile::TESTO_CHIARO)
        )
        .width(Length::Fixed(260.0)),
        pick_list(
            &StdoutPolicy::ALL[..],
            Some(opzioni.mostra_stdout),
            |p| Message::Command(Command::SelectStdoutPolicy(p)),
        )
        .text_size(12)
        .width(Length::Fixed(340.0)),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Fill);

    let cicli = opzioni.max_cicli_compilazione.max(1);
    let riga_cicli = row![
        container(
            text("Numero massimo di cicli di compilazione:")
                .size(12)
                .color(stile::TESTO_CHIARO)
        )
        .width(Length::Fixed(260.0)),
        button(text("−").size(12))
            .padding([3, 10])
            .style(stile::bottone_barra)
            .on_press_maybe(
                (cicli > 1).then_some(Message::Command(Command::SetMaxCompilationCycles(cicli - 1)))
            ),
        container(text(format!("{cicli}")).size(12).color(stile::TESTO_CHIARO))
            .padding([4, 14])
            .style(container::bordered_box),
        button(text("+").size(12))
            .padding([3, 10])
            .style(stile::bottone_barra)
            .on_press_maybe(
                (cicli < 20)
                    .then_some(Message::Command(Command::SetMaxCompilationCycles(cicli + 1)))
            ),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    let sezione_opzioni = column![
        intestazione_sezione("Opzioni di compilazione"),
        row![colonna_flag_sx, colonna_flag_dx]
            .spacing(24)
            .width(Fill),
        riga_stdout,
        riga_cicli,
        text("Percorsi di ricerca aggiuntivi:")
            .size(12)
            .color(stile::TESTO_CHIARO),
        riga_percorso_aggiuntivo(
            "File di registro",
            AdditionalPathField::FileRegistro,
            &percorsi.file_registro,
            "Cartelle aggiuntive per file .log (separate da ; o :)",
        ),
        riga_percorso_aggiuntivo(
            "File PDF",
            AdditionalPathField::FilePdf,
            &percorsi.file_pdf,
            "Cartelle aggiuntive per file .pdf (separate da ; o :)",
        ),
        riga_percorso_aggiuntivo(
            "Comandi ($PATH)",
            AdditionalPathField::ComandiPath,
            &percorsi.comandi_path,
            "Cartelle aggiuntive per eseguibili TeX (es. C:\\texlive\\2026\\bin\\windows)",
        ),
    ]
    .spacing(8)
    .width(Fill);

    let corpo_scrollabile = scrollable(
        column![sezione_meta, sezione_utente, sezione_opzioni]
            .spacing(16)
            .padding([4, 10])
            .width(Fill),
    )
    .width(Fill)
    .height(Fill);

    // --- Barra inferiore pulsanti ---
    let footer = row![
        text("Le impostazioni vengono salvate in telchar.toml")
            .size(11)
            .color(stile::TESTO_ATTENUATO),
        horizontal_space(),
        button(text("Annulla").size(12))
            .padding([6, 16])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::CloseBuildOptions)),
        button(text("Applica").size(12))
            .padding([6, 16])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::ApplyBuildOptions)),
        button(text("OK").size(12))
            .padding([6, 20])
            .style(stile::bottone_barra)
            .on_press(Message::Command(Command::SaveAndCloseBuildOptions)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Fill);

    let finestra = container(
        column![
            header_row,
            separatore_orizzontale(),
            corpo_scrollabile,
            separatore_orizzontale(),
            footer,
        ]
        .spacing(10)
        .width(Length::Fixed(940.0))
        .height(Length::Fixed(680.0)),
    )
    .padding(16)
    .style(|_t| container::Style {
        background: Some(Background::Color(Color::from_rgb8(42, 54, 60))),
        border: Border {
            color: stile::BORDO_SEPARATORE,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..container::Style::default()
    });

    // Impedisce che i clic sulle aree non interattive della finestra chiudano la modale.
    let finestra_protetta = mouse_area(finestra);

    let sfondo = container(finestra_protetta)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .style(|_t| container::Style {
            background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.62))),
            ..container::Style::default()
        });

    mouse_area(sfondo)
        .on_press(Message::Command(Command::CloseBuildOptions))
        .into()
}

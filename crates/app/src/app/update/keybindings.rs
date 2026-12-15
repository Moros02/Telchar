//! Gestione e dispatch delle scorciatoie da tastiera, azioni di editing testuale
//! e finestra modale di personalizzazione keybindings.

use crate::app::{KeybindingsMessage, Message, Scheda, Telchar};
use crate::command::{self, da_evento_tastiera, EditorKeyOutcome};
use crate::editor::history::{esegui_azione_classica, EditorKeyAction, UndoHistory};
use iced::keyboard::{Key, Modifiers};
use iced::Task;
use std::collections::BTreeMap;
use std::path::PathBuf;
use telchar_core::{descriptor_by_id, KeyStrokeSpec, KeybindingMap};

impl Telchar {
    /// Restituisce la `KeybindingMap` attiva combinando i keybindings predefiniti
    /// con le eventuali personalizzazioni presenti in `Settings`.
    pub(crate) fn mappa_keybindings(&self) -> KeybindingMap {
        KeybindingMap::from_overrides(&self.impostazioni.keybindings)
    }

    /// Risolve un evento tastiera per il listener globale o per il widget editor attivo.
    #[allow(dead_code)]
    pub(crate) fn risolvi_evento_tastiera(
        &self,
        key: &Key,
        modifiers: Modifiers,
        in_editor: bool,
    ) -> Option<Message> {
        let map = self.mappa_keybindings();
        if !in_editor {
            return command::risolvi_globale(key, modifiers, &map).map(Message::Command);
        }

        let spec = da_evento_tastiera(key, modifiers)?;
        let ctrl_shift_z = KeyStrokeSpec::new(true, true, false, "Z");
        if spec == ctrl_shift_z && map.lookup(&spec).is_none() {
            return Some(Message::Command(command::Command::EditorAction(
                EditorKeyAction::Redo,
            )));
        }

        match command::risolvi_per_editor(key, modifiers, &map) {
            EditorKeyOutcome::ExecuteEditor(act) => {
                Some(Message::Command(command::Command::EditorAction(act)))
            }
            EditorKeyOutcome::ExecuteGlobal(cmd) => Some(Message::Command(cmd)),
            EditorKeyOutcome::Passthrough => None,
        }
    }

    /// Gestisce i messaggi della finestra modale "Opzioni -> Scorciatoie da tastiera...".
    pub(crate) fn update_keybindings(&mut self, messaggio: KeybindingsMessage) -> Task<Message> {
        match messaggio {
            KeybindingsMessage::TastoPremuto(key, modifiers) => {
                let map = self.mappa_keybindings();
                if let Some(cmd) = command::risolvi_globale(&key, modifiers, &map) {
                    return self.update_command(cmd);
                }
                Task::none()
            }
            KeybindingsMessage::Chiudi => {
                self.finestra_keybindings = None;
                self.stato = "Modifiche scorciatoie annullate".into();
                Task::none()
            }
            KeybindingsMessage::RicercaCambiata(query) => {
                if let Some(state) = &mut self.finestra_keybindings {
                    state.query_ricerca = query;
                }
                Task::none()
            }
            KeybindingsMessage::CategoriaSelezionata(categoria) => {
                if let Some(state) = &mut self.finestra_keybindings {
                    state.categoria_filtro = categoria;
                }
                Task::none()
            }
            KeybindingsMessage::IniziaCattura(id) => {
                if let Some(state) = &mut self.finestra_keybindings {
                    state.azione_in_cattura = Some(id);
                    state.conflitto_avviso = None;
                }
                Task::none()
            }
            KeybindingsMessage::AnnullaCattura => {
                if let Some(state) = &mut self.finestra_keybindings {
                    state.azione_in_cattura = None;
                }
                Task::none()
            }
            KeybindingsMessage::TastoCatturato(spec) => {
                if let Some(state) = &mut self.finestra_keybindings {
                    if let Some(id) = state.azione_in_cattura.take() {
                        let norm = spec.normalized();
                        let conflitti = state.mappa_anteprima.find_conflicts(id, &norm);
                        if conflitti.is_empty() {
                            state.conflitto_avviso = None;
                        } else {
                            let nomi: Vec<&str> = conflitti.iter().map(|d| d.label).collect();
                            state.conflitto_avviso = Some(format!(
                                "Attenzione: «{}» è già assegnata a: {}. La combinazione è stata comunque impostata.",
                                norm,
                                nomi.join(", ")
                            ));
                        }

                        let e_predefinita = descriptor_by_id(id)
                            .and_then(|d| d.default_shortcut.as_ref())
                            == Some(&norm);
                        if e_predefinita {
                            state.bozza.remove(id);
                        } else {
                            state.bozza.insert(id.to_string(), Some(norm));
                        }

                        state.mappa_anteprima = KeybindingMap::from_overrides(&state.bozza);
                        state.modificata = true;
                    }
                }
                Task::none()
            }
            KeybindingsMessage::RimuoviBinding(id) => {
                if let Some(state) = &mut self.finestra_keybindings {
                    if state.azione_in_cattura == Some(id) {
                        state.azione_in_cattura = None;
                    }
                    state.conflitto_avviso = None;

                    let default_gia_vuoto = descriptor_by_id(id)
                        .is_some_and(|d| d.default_shortcut.is_none());
                    if default_gia_vuoto {
                        state.bozza.remove(id);
                    } else {
                        state.bozza.insert(id.to_string(), None);
                    }

                    state.mappa_anteprima = KeybindingMap::from_overrides(&state.bozza);
                    state.modificata = true;
                }
                Task::none()
            }
            KeybindingsMessage::RipristinaSingolo(id) => {
                if let Some(state) = &mut self.finestra_keybindings {
                    if state.azione_in_cattura == Some(id) {
                        state.azione_in_cattura = None;
                    }
                    state.conflitto_avviso = None;
                    state.bozza.remove(id);
                    state.mappa_anteprima = KeybindingMap::from_overrides(&state.bozza);
                    state.modificata = true;
                }
                Task::none()
            }
            KeybindingsMessage::RipristinaTutti => {
                if let Some(state) = &mut self.finestra_keybindings {
                    state.azione_in_cattura = None;
                    state.conflitto_avviso = None;
                    state.bozza.clear();
                    state.mappa_anteprima = KeybindingMap::from_overrides(&state.bozza);
                    state.modificata = true;
                }
                Task::none()
            }
            KeybindingsMessage::Applica => {
                self.applica_keybindings_bozza(false);
                Task::none()
            }
            KeybindingsMessage::SalvaEChiudi => {
                self.applica_keybindings_bozza(true);
                Task::none()
            }
        }
    }

    fn applica_keybindings_bozza(&mut self, chiudi: bool) {
        let Some(bozza) = self.finestra_keybindings.as_ref().map(|s| s.bozza.clone()) else {
            return;
        };

        self.impostazioni.keybindings = bozza.clone();
        self.keybinding_map = KeybindingMap::from_overrides(&self.impostazioni.keybindings);

        let percorso_toml = self
            .cwl
            .user_cwl_dir
            .parent()
            .map(|dir| dir.join("telchar.toml"));

        match salva_keybindings_su_disco(
            percorso_toml,
            self.config_globale.as_deref(),
            &self.impostazioni.keybindings,
        ) {
            Ok(nuovo_toml) => {
                self.config_globale = Some(nuovo_toml);
                self.stato = "Scorciatoie da tastiera salvate".into();
            }
            Err(err) => {
                self.stato = format!("Salvataggio scorciatoie fallito: {err}");
            }
        }

        if chiudi {
            self.finestra_keybindings = None;
        } else if let Some(state) = &mut self.finestra_keybindings {
            state.modificata = false;
            state.azione_in_cattura = None;
        }
    }

    /// Esegue un'azione di editing testuale (`UndoHistory` + `SyntaxTree`) sulla scheda attiva
    /// e sincronizza lo stato del buffer, ricerca e LSP.
    pub(crate) fn esegui_azione_editor(
        &mut self,
        azione: EditorKeyAction,
    ) -> Task<Message> {
        let mut history = std::mem::take(&mut self.undo_history);
        let modificato_azione = esegui_azione_classica(
            azione,
            &mut history,
            &mut self.contenuto,
            &mut self.syntax,
        );
        self.undo_history = history;

        let e_modifica = modificato_azione
            || matches!(
                azione,
                EditorKeyAction::DeleteWordBackward
                    | EditorKeyAction::DeleteWordForward
                    | EditorKeyAction::DuplicateLine
                    | EditorKeyAction::ToggleComment
                    | EditorKeyAction::Undo
                    | EditorKeyAction::Redo
            );

        let mut compiti: Vec<Task<Message>> = Vec::new();
        if e_modifica {
            self.modificato = true;
            self.chiusura_pendente = None;
            self.menu_editor = None;
            self.completamento = None;
            self.ricerca_aggiorna();
            compiti.push(self.lsp_programma_debounce());
            compiti.push(self.segui_cursore());
        } else if matches!(azione, EditorKeyAction::SelectAll) {
            self.menu_editor = None;
            self.chiudi_completamento();
        }

        Task::batch(compiti)
    }

    /// Registra uno snapshot prima di applicare un'azione mutante proveniente da `text_editor`.
    pub(crate) fn registra_snapshot_prima_di_azione(
        &mut self,
        action: &iced::widget::text_editor::Action,
    ) {
        if !action.is_edit() {
            return;
        }
        let coalescibile = matches!(
            action,
            iced::widget::text_editor::Action::Edit(
                iced::widget::text_editor::Edit::Insert(_)
                    | iced::widget::text_editor::Edit::Backspace
                    | iced::widget::text_editor::Edit::Delete
            )
        );
        self.undo_history.record_before_edit(&self.contenuto, coalescibile);
    }

    /// Azzera la cronologia Undo/Redo di una scheda.
    #[allow(dead_code)]
    pub(crate) fn resetta_cronologia_scheda(&mut self, scheda: &mut Scheda, nuova_history: UndoHistory) {
        scheda.undo_history = nuova_history;
    }
}

fn salva_keybindings_su_disco(
    percorso_toml: Option<PathBuf>,
    contenuto_esistente: Option<&str>,
    overrides: &BTreeMap<String, Option<KeyStrokeSpec>>,
) -> Result<String, String> {
    let path = percorso_toml
        .ok_or_else(|| "impossibile determinare il percorso di telchar.toml".to_string())?;

    let sorgente = match contenuto_esistente {
        Some(raw) => raw.to_string(),
        None => std::fs::read_to_string(&path).unwrap_or_default(),
    };

    let mut doc: toml::Table = if sorgente.trim().is_empty() {
        toml::Table::new()
    } else {
        sorgente
            .parse::<toml::Table>()
            .map_err(|e| format!("TOML esistente non valido: {e}"))?
    };

    if overrides.is_empty() {
        doc.remove("keybindings");
    } else {
        let mut kb_table = toml::map::Map::new();
        for (id, opt_spec) in overrides {
            let val = match opt_spec {
                Some(spec) => spec.to_string(),
                None => String::new(),
            };
            kb_table.insert(id.clone(), toml::Value::String(val));
        }
        doc.insert("keybindings".to_string(), toml::Value::Table(kb_table));
    }

    let serializzato =
        toml::to_string_pretty(&doc).map_err(|e| format!("serializzazione TOML fallita: {e}"))?;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("impossibile creare la cartella di configurazione: {e}"))?;
    }

    let tmp_path = path.with_extension("toml.tmp");
    std::fs::write(&tmp_path, &serializzato)
        .map_err(|e| format!("scrittura file temporaneo fallita: {e}"))?;

    if let Err(err) = std::fs::rename(&tmp_path, &path) {
        let _ = std::fs::remove_file(&path);
        std::fs::rename(&tmp_path, &path).map_err(|e2| {
            let _ = std::fs::remove_file(&tmp_path);
            format!("sostituzione atomica telchar.toml fallita: {err} / {e2}")
        })?;
    }

    Ok(serializzato)
}

//! Contesto sintattico al cursore: tipi Rust puri, indipendenti da qualsiasi parser.
//!
//! La Fase 2 li popola da `tree-sitter` incapsulando i tipi C/FFI nel modulo sintattico di
//! `telchar-core`; chi li consuma (ranker, app) non vede mai `tree-sitter`.

/// Zona del documento in cui si trova il cursore.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DocumentZone {
    /// Prima di `\begin{document}`.
    Preamble,
    /// Corpo del documento in modalita' testo.
    #[default]
    BodyText,
    /// `$...$`, `$$...$$`, `\(...\)`, `\[...\]`, `equation`, `align`, `gather`, `multline`...
    Math,
    /// Dentro un commento `%...`.
    Comment,
}

/// Argomento di comando in cui si trova il cursore (`\eqref{|}` -> `eqref`, indice 0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandArgContext {
    /// Nome senza backslash: `eqref`, `ref`, `cite`, `input`, `usepackage`, `begin`...
    pub command: String,
    /// 0-based. Conta **solo gli argomenti obbligatori `{...}`**: gli opzionali `[...]` non
    /// contano, cosi' `\cite[p.~3]{|}` e `\begin{tabular}{|}` hanno indici 0 e 1 come ci si aspetta.
    pub arg_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyntaxContext {
    pub zone: DocumentZone,
    /// Ambiente piu' interno (es. `Some("tabular")`), senza asterisco finale tolto: `align*` resta `align*`.
    pub active_env: Option<String>,
    pub inside_arg: Option<CommandArgContext>,
}

impl SyntaxContext {
    pub fn in_zone(zone: DocumentZone) -> Self {
        Self {
            zone,
            active_env: None,
            inside_arg: None,
        }
    }

    pub fn with_env(mut self, env: &str) -> Self {
        self.active_env = Some(env.to_string());
        self
    }

    pub fn with_arg(mut self, command: &str, arg_index: usize) -> Self {
        self.inside_arg = Some(CommandArgContext {
            command: command.to_string(),
            arg_index,
        });
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contesto_predefinito_e_corpo_del_testo() {
        let c = SyntaxContext::default();
        assert_eq!(c.zone, DocumentZone::BodyText);
        assert_eq!(c.active_env, None);
        assert_eq!(c.inside_arg, None);
    }

    #[test]
    fn costruttori_a_catena() {
        let c = SyntaxContext::in_zone(DocumentZone::Math)
            .with_env("align")
            .with_arg("eqref", 0);
        assert_eq!(c.zone, DocumentZone::Math);
        assert_eq!(c.active_env.as_deref(), Some("align"));
        assert_eq!(
            c.inside_arg,
            Some(CommandArgContext {
                command: "eqref".into(),
                arg_index: 0
            })
        );
    }
}

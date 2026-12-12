//! Contesto sintattico al cursore e helper sui nodi del CST di `tree-sitter-latex`.
//!
//! Zona del documento, ambiente attivo e argomento di comando NON si ricavano piu' dal CST:
//! durante la digitazione l'albero degenera in nodi `ERROR` proprio dove serve il completamento
//! (`\begin{ca`, `\beg` dentro `equation`). Se ne occupa `lexical`, che scansiona il testo in
//! modo deterministico. Il CST resta per gli estrattori strutturali (`extractors.rs`).

use tree_sitter::Node;

/// Estrae il nome di un comando LaTeX senza backslash iniziale (es. `"\eqref"` -> `"eqref"`).
pub(crate) fn extract_command_name(node: Node<'_>, source: &str) -> Option<String> {
    if node.kind() == "begin" {
        return Some("begin".to_string());
    }
    if node.kind() == "end" {
        return Some("end".to_string());
    }

    if let Some(cmd_child) = node.child_by_field_name("command") {
        if let Some(name) = parse_command_token(cmd_child, source) {
            return Some(name);
        }
    }

    if let Some(name) = parse_command_token(node, source) {
        return Some(name);
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "command_name" || child.kind().starts_with('\\') {
            if let Some(name) = parse_command_token(child, source) {
                return Some(name);
            }
        }
    }

    None
}

fn parse_command_token(node: Node<'_>, source: &str) -> Option<String> {
    let text = node_text(node, source)?.trim();
    let stripped = text.strip_prefix('\\')?;
    let name = stripped.trim_end_matches('*');
    if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphabetic() || c == '@') {
        Some(name.to_string())
    } else {
        None
    }
}

pub(crate) fn is_curly_group_kind(kind: &str) -> bool {
    kind.starts_with("curly_group")
}

pub(crate) fn node_text<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    source.get(node.start_byte()..node.end_byte())
}
//! Estrattori strutturali dal CST di `tree-sitter-latex` per pacchetti dichiarati
//! (`\usepackage`, `\RequirePackage`) ed etichette (`\label`).

use tree_sitter::{Node, Tree};

use crate::context::{extract_command_name, is_curly_group_kind, node_text};

/// Estrae tutti i pacchetti dichiarati in `\usepackage[...]{pkg1,pkg2}` e
/// `\RequirePackage[...]{pkg1,pkg2}`, trimmando gli spazi ed evitando duplicati
/// mantenendo l'ordine di apparizione.
pub(crate) fn extract_packages_from_tree(tree: &Tree, source: &str) -> Vec<String> {
    let mut packages = Vec::new();
    visit_for_packages(tree.root_node(), source, &mut packages);
    packages
}

fn visit_for_packages(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    let is_pkg_node = match node.kind() {
        "package_include" => true,
        "generic_command" => extract_command_name(node, source)
            .is_some_and(|cmd| cmd == "usepackage" || cmd == "RequirePackage"),
        _ => false,
    };

    if is_pkg_node {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if is_curly_group_kind(child.kind()) {
                collect_comma_separated_items(child, source, out);
            }
        }
        return;
    }

    // Gestione di `\usepackage` / `\RequirePackage` dentro eventuali nodi `ERROR`.
    if node.kind() == "ERROR" {
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.children(&mut cursor).collect();
        let mut expecting_pkg_group = false;

        for child in children {
            if let Some(cmd) = extract_command_name(child, source) {
                expecting_pkg_group = cmd == "usepackage" || cmd == "RequirePackage";
                continue;
            }
            if expecting_pkg_group {
                if child.kind().starts_with("brack_group") {
                    continue;
                }
                if is_curly_group_kind(child.kind()) {
                    collect_comma_separated_items(child, source, out);
                    expecting_pkg_group = false;
                    continue;
                }
                if child.child_count() == 0 {
                    if let Some(txt) = node_text(child, source) {
                        if !txt.trim().is_empty() {
                            expecting_pkg_group = false;
                        }
                    }
                }
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit_for_packages(child, source, out);
    }
}

/// Estrae tutte le chiavi dichiarate in `\label{chiave}` nel CST corrente,
/// evitando duplicati e mantenendo l'ordine di apparizione.
pub(crate) fn extract_labels_from_tree(tree: &Tree, source: &str) -> Vec<String> {
    let mut labels = Vec::new();
    visit_for_labels(tree.root_node(), source, &mut labels);
    labels
}

fn visit_for_labels(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    let is_label_node = match node.kind() {
        "label_definition" => true,
        "generic_command" => extract_command_name(node, source).is_some_and(|cmd| cmd == "label"),
        _ => false,
    };

    if is_label_node {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if is_curly_group_kind(child.kind()) {
                if let Some(key) = extract_single_curly_value(child, source) {
                    push_unique(out, key);
                }
            }
        }
        return;
    }

    // Gestione di `\label{chiave}` anche all'interno di ambienti incompleti (`ERROR`).
    if node.kind() == "ERROR" {
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.children(&mut cursor).collect();
        let mut expecting_label_group = false;

        for child in children {
            if let Some(cmd) = extract_command_name(child, source) {
                expecting_label_group = cmd == "label";
                continue;
            }
            if expecting_label_group {
                if is_curly_group_kind(child.kind()) {
                    if let Some(key) = extract_single_curly_value(child, source) {
                        push_unique(out, key);
                    }
                    expecting_label_group = false;
                    continue;
                }
                if child.child_count() == 0 {
                    if let Some(txt) = node_text(child, source) {
                        if !txt.trim().is_empty() {
                            expecting_label_group = false;
                        }
                    }
                }
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit_for_labels(child, source, out);
    }
}

fn collect_comma_separated_items(group: Node<'_>, source: &str, out: &mut Vec<String>) {
    let Some(raw) = node_text(group, source) else {
        return;
    };
    let inner = strip_braces(raw);
    for part in inner.split(',') {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            push_unique(out, trimmed.to_string());
        }
    }
}

fn extract_single_curly_value(group: Node<'_>, source: &str) -> Option<String> {
    let raw = node_text(group, source)?;
    let trimmed = strip_braces(raw).trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn strip_braces(s: &str) -> &str {
    let without_open = s.strip_prefix('{').unwrap_or(s);
    without_open.strip_suffix('}').unwrap_or(without_open)
}

fn push_unique(out: &mut Vec<String>, value: String) {
    if !out.iter().any(|existing| existing == &value) {
        out.push(value);
    }
}

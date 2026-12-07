//! Estrattori strutturali dal CST di `tree-sitter-latex` per pacchetti dichiarati
//! (`\usepackage`, `\RequirePackage`), classi (`\documentclass`, `\LoadClass`),
//! etichette (`\label`) e file inclusi (`\input`, `\include`, `\subfile`, `\import`).

use tree_sitter::{Node, Tree};

use crate::context::{extract_command_name, is_curly_group_kind, node_text};

fn is_package_command(cmd: &str) -> bool {
    matches!(
        cmd,
        "usepackage" | "RequirePackage" | "RequirePackageWithOptions"
    )
}

fn is_class_command(cmd: &str) -> bool {
    matches!(
        cmd,
        "documentclass" | "LoadClass" | "LoadClassWithOptions"
    )
}

/// Estrae tutti i pacchetti dichiarati in `\usepackage[...]{pkg1,pkg2}`,
/// `\RequirePackage[...]{pkg1,pkg2}` e `\RequirePackageWithOptions{pkg}[...]`,
/// trimmando gli spazi ed evitando duplicati mantenendo l'ordine di apparizione.
pub(crate) fn extract_packages_from_tree(tree: &Tree, source: &str) -> Vec<String> {
    let mut packages = Vec::new();
    visit_for_packages(tree.root_node(), source, &mut packages);
    packages
}

fn visit_for_packages(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    let is_pkg_node = node.kind() == "package_include"
        || (!matches!(node.kind(), "ERROR" | "command_name")
            && extract_command_name(node, source).is_some_and(|cmd| is_package_command(&cmd)));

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
                expecting_pkg_group = is_package_command(&cmd);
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

/// Estrae le classi dichiarate in `\documentclass[...]{cls}`, `\LoadClass[...]{cls}`
/// e `\LoadClassWithOptions{cls}[...]`.
pub(crate) fn extract_classes_from_tree(tree: &Tree, source: &str) -> Vec<String> {
    let mut classes = Vec::new();
    visit_for_classes(tree.root_node(), source, &mut classes);
    classes
}

fn visit_for_classes(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    let is_cls_node = node.kind() == "class_include"
        || (!matches!(node.kind(), "ERROR" | "command_name")
            && extract_command_name(node, source).is_some_and(|cmd| is_class_command(&cmd)));

    if is_cls_node {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if is_curly_group_kind(child.kind()) {
                collect_comma_separated_items(child, source, out);
            }
        }
        return;
    }

    if node.kind() == "ERROR" {
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.children(&mut cursor).collect();
        let mut expecting_cls_group = false;

        for child in children {
            if let Some(cmd) = extract_command_name(child, source) {
                expecting_cls_group = is_class_command(&cmd);
                continue;
            }
            if expecting_cls_group {
                if child.kind().starts_with("brack_group") {
                    continue;
                }
                if is_curly_group_kind(child.kind()) {
                    collect_comma_separated_items(child, source, out);
                    expecting_cls_group = false;
                    continue;
                }
                if child.child_count() == 0 {
                    if let Some(txt) = node_text(child, source) {
                        if !txt.trim().is_empty() {
                            expecting_cls_group = false;
                        }
                    }
                }
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit_for_classes(child, source, out);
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

/// Estrae i percorsi dichiarati in `\input{...}`, `\include{...}`, `\subfile{...}` e
/// `\import{dir}{file}` nel CST corrente, mantenendo l'ordine di apparizione.
pub(crate) fn extract_inputs_from_tree(tree: &Tree, source: &str) -> Vec<String> {
    let mut inputs = Vec::new();
    visit_for_inputs(tree.root_node(), source, &mut inputs);
    inputs
}

fn visit_for_inputs(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    let cmd_name = match node.kind() {
        "latex_include" => Some("input".to_string()),
        "generic_command" => extract_command_name(node, source),
        _ => None,
    };

    if let Some(cmd) = cmd_name {
        if matches!(
            cmd.as_str(),
            "input" | "include" | "subfile" | "InputIfFileExists"
        ) {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if is_curly_group_kind(child.kind()) {
                    if let Some(val) = extract_single_curly_value(child, source) {
                        push_unique(out, val);
                    }
                    break;
                }
            }
            return;
        }

        if matches!(
            cmd.as_str(),
            "import" | "subimport" | "includefrom" | "subincludefrom"
        ) {
            let mut args = Vec::new();
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if is_curly_group_kind(child.kind()) {
                    if let Some(val) = extract_single_curly_value(child, source) {
                        args.push(val);
                    }
                }
            }
            if args.len() >= 2 {
                let dir = args[0].trim_end_matches(['/', '\\']);
                let file = args[1].trim_start_matches(['/', '\\']);
                push_unique(out, format!("{dir}/{file}"));
            }
            return;
        }
    }

    if node.kind() == "ERROR" {
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.children(&mut cursor).collect();
        let mut expecting_input_group = false;

        for child in children {
            if let Some(cmd) = extract_command_name(child, source) {
                expecting_input_group =
                    matches!(cmd.as_str(), "input" | "include" | "subfile");
                continue;
            }
            if expecting_input_group {
                if is_curly_group_kind(child.kind()) {
                    if let Some(val) = extract_single_curly_value(child, source) {
                        push_unique(out, val);
                    }
                    expecting_input_group = false;
                    continue;
                }
                if child.child_count() == 0 {
                    if let Some(txt) = node_text(child, source) {
                        if !txt.trim().is_empty() {
                            expecting_input_group = false;
                        }
                    }
                }
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit_for_inputs(child, source, out);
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
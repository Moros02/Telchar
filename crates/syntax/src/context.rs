//! Analisi del Concrete Syntax Tree (CST) di `tree-sitter-latex` per ricavare il
//! [`SyntaxContext`] al cursore (zona del documento, ambiente attivo e argomento di comando).

use telchar_core::{CommandArgContext, DocumentZone, SyntaxContext};
use tree_sitter::{Node, Tree};

/// Calcola il [`SyntaxContext`] al `byte_offset` (0-based in byte) ispezionando il CST.
pub(crate) fn compute_context_at(tree: &Tree, source: &str, byte_offset: usize) -> SyntaxContext {
    let offset = byte_offset.min(source.len());
    let root = tree.root_node();

    let inside_arg = find_inside_arg(root, source, offset);
    let exclude_begin_until = inside_arg
        .as_ref()
        .filter(|arg| arg.command == "begin")
        .map(|_| offset);

    let active_env = find_active_env(root, source, offset, exclude_begin_until);
    let zone = determine_zone(root, source, offset, active_env.as_deref());

    SyntaxContext {
        zone,
        active_env,
        inside_arg,
    }
}

/// Determina la [`DocumentZone`] prioritizzando:
/// 1. `Comment`
/// 2. `Math`
/// 3. `Preamble`
/// 4. `BodyText`
fn determine_zone(
    root: Node<'_>,
    source: &str,
    offset: usize,
    active_env: Option<&str>,
) -> DocumentZone {
    if is_in_comment(root, offset) {
        return DocumentZone::Comment;
    }

    if is_in_math(root, source, offset, active_env) {
        return DocumentZone::Math;
    }

    if is_in_preamble(root, source, offset) {
        return DocumentZone::Preamble;
    }

    DocumentZone::BodyText
}

/// Verifica se `offset` cade all'interno di un nodo commento (`line_comment`).
fn is_in_comment(root: Node<'_>, offset: usize) -> bool {
    let probes = [offset.saturating_sub(1), offset];
    for probe in probes {
        if let Some(mut node) = root.descendant_for_byte_range(probe, probe) {
            loop {
                if node.kind() == "line_comment" {
                    // Il cursore e' dentro il commento solo dopo il carattere '%' iniziale.
                    if node.start_byte() < offset && offset <= node.end_byte() {
                        return true;
                    }
                }
                match node.parent() {
                    Some(parent) => node = parent,
                    None => break,
                }
            }
        }
    }
    false
}

/// Verifica se `offset` cade dentro matematica inline, display o ambienti matematici.
fn is_in_math(
    root: Node<'_>,
    source: &str,
    offset: usize,
    active_env: Option<&str>,
) -> bool {
    if let Some(env) = active_env {
        if is_math_environment(env) {
            return true;
        }
    }

    let bytes = source.as_bytes();
    let probes = [offset.saturating_sub(1), offset];
    for probe in probes {
        if let Some(mut node) = root.descendant_for_byte_range(probe, probe) {
            loop {
                match node.kind() {
                    "inline_formula" => {
                        if is_inside_delimited_math(node, bytes, offset, &["\\(", "$"], &["\\)", "$"])
                        {
                            return true;
                        }
                    }
                    "displayed_equation" => {
                        if is_inside_delimited_math(
                            node,
                            bytes,
                            offset,
                            &["\\[", "$$"],
                            &["\\]", "$$"],
                        ) {
                            return true;
                        }
                    }
                    "math_environment" => {
                        if node.start_byte() < offset && offset < node.end_byte() {
                            return true;
                        }
                    }
                    _ => {}
                }
                match node.parent() {
                    Some(parent) => node = parent,
                    None => break,
                }
            }
        }
    }

    // Gestione di formule inline/display ancora aperte durante la digitazione (nodi ERROR).
    has_unclosed_math_delimiter(source, offset)
}

/// Controlla se `offset` si trova strettamente tra i delimitatori di apertura e chiusura
/// (oppure prima della fine se il delimitatore di chiusura non e' ancora stato scritto).
fn is_inside_delimited_math(
    node: Node<'_>,
    bytes: &[u8],
    offset: usize,
    openers: &[&str],
    closers: &[&str],
) -> bool {
    let start = node.start_byte();
    let end = node.end_byte();
    if end <= start || end > bytes.len() {
        return false;
    }
    let slice = &bytes[start..end];

    let open_len = openers
        .iter()
        .find(|op| slice.starts_with(op.as_bytes()))
        .map(|op| op.len())
        .unwrap_or(0);
    if open_len == 0 {
        return false;
    }

    let content_start = start + open_len;
    let close_len = closers
        .iter()
        .find(|cl| slice.len() >= open_len + cl.len() && slice.ends_with(cl.as_bytes()))
        .map(|cl| cl.len())
        .unwrap_or(0);

    let content_end = if close_len > 0 {
        end - close_len
    } else {
        end
    };

    content_start <= offset && offset <= content_end
}

/// Rileva delimitatori matematici (`$`, `$$`, `\(`, `\[`) aperti e non ancora chiusi
/// sulla riga/paragrafo corrente prima di `offset` (utile durante la digitazione incompleta).
fn has_unclosed_math_delimiter(source: &str, offset: usize) -> bool {
    let prefix = &source[..offset.min(source.len())];
    // Limita la scansione al paragrafo corrente (doppio newline interrompe la matematica).
    let paragraph = match prefix.rfind("\n\n") {
        Some(idx) => &prefix[idx + 2..],
        None => prefix,
    };

    let bytes = paragraph.as_bytes();
    let mut i = 0;
    let mut in_single_dollar = false;
    let mut in_double_dollar = false;
    let mut in_paren_math = false;
    let mut in_bracket_math = false;
    let mut in_line_comment = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
            continue;
        }

        if b == b'%' {
            in_line_comment = true;
            i += 1;
            continue;
        }

        if b == b'\\' {
            if i + 1 < bytes.len() {
                match bytes[i + 1] {
                    b'(' if !in_single_dollar && !in_double_dollar && !in_bracket_math => {
                        in_paren_math = true;
                        i += 2;
                        continue;
                    }
                    b')' if in_paren_math => {
                        in_paren_math = false;
                        i += 2;
                        continue;
                    }
                    b'[' if !in_single_dollar && !in_double_dollar && !in_paren_math => {
                        in_bracket_math = true;
                        i += 2;
                        continue;
                    }
                    b']' if in_bracket_math => {
                        in_bracket_math = false;
                        i += 2;
                        continue;
                    }
                    // Escape come \$ o \\: salta il carattere successivo.
                    _ => {
                        i += 2;
                        continue;
                    }
                }
            }
            i += 1;
            continue;
        }

        if b == b'$' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'$' {
                if !in_single_dollar && !in_paren_math && !in_bracket_math {
                    in_double_dollar = !in_double_dollar;
                }
                i += 2;
                continue;
            } else if !in_double_dollar && !in_paren_math && !in_bracket_math {
                in_single_dollar = !in_single_dollar;
                i += 1;
                continue;
            }
        }

        i += 1;
    }

    in_single_dollar || in_double_dollar || in_paren_math || in_bracket_math
}

/// Restituisce `true` se il nome dell'ambiente corrisponde a un ambiente matematico LaTeX.
fn is_math_environment(name: &str) -> bool {
    matches!(
        name,
        "equation"
            | "equation*"
            | "align"
            | "align*"
            | "gather"
            | "gather*"
            | "multline"
            | "multline*"
            | "flalign"
            | "flalign*"
            | "alignat"
            | "alignat*"
            | "math"
            | "displaymath"
            | "cases"
            | "dcases"
            | "rcases"
            | "split"
            | "pmatrix"
            | "bmatrix"
            | "Bmatrix"
            | "vmatrix"
            | "Vmatrix"
            | "matrix"
            | "smallmatrix"
            | "eqnarray"
            | "eqnarray*"
    )
}

/// Determina se `offset` si trova nel preambolo del documento.
fn is_in_preamble(root: Node<'_>, source: &str, offset: usize) -> bool {
    let mut begin_document_start: Option<usize> = None;
    let mut has_documentclass = false;

    scan_preamble_markers(root, source, &mut begin_document_start, &mut has_documentclass);

    if let Some(doc_start) = begin_document_start {
        offset < doc_start
    } else {
        has_documentclass
    }
}

/// Cerca `\begin{document}` e `\documentclass` nell'albero sintattico (inclusi nodi `ERROR`).
fn scan_preamble_markers(
    node: Node<'_>,
    source: &str,
    begin_document_start: &mut Option<usize>,
    has_documentclass: &mut bool,
) {
    match node.kind() {
        "generic_environment" | "math_environment" => {
            if let Some(env_name) = extract_env_name_from_environment(node, source) {
                if env_name == "document" {
                    let start = node.start_byte();
                    *begin_document_start = Some(match *begin_document_start {
                        Some(prev) => prev.min(start),
                        None => start,
                    });
                }
            }
        }
        "begin" => {
            if let Some(env_name) = extract_env_name_from_begin_or_end(node, source) {
                if env_name == "document" {
                    let start = node.start_byte();
                    *begin_document_start = Some(match *begin_document_start {
                        Some(prev) => prev.min(start),
                        None => start,
                    });
                }
            }
        }
        "class_include" => {
            *has_documentclass = true;
        }
        "generic_command" | "command_name" => {
            if let Some(cmd) = extract_command_name(node, source) {
                if cmd == "documentclass" {
                    *has_documentclass = true;
                }
            }
        }
        _ => {
            if node.kind() == "\\documentclass" {
                *has_documentclass = true;
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        scan_preamble_markers(child, source, begin_document_start, has_documentclass);
    }
}

/// Ricava l'ambiente `\begin{<nome>}` piu' interno attivo a `offset`,
/// gestendo anche ambienti aperti e incompleti privi di `\end{<nome>}`.
fn find_active_env(
    root: Node<'_>,
    source: &str,
    offset: usize,
    exclude_begin_until: Option<usize>,
) -> Option<String> {
    let mut env_stack: Vec<String> = Vec::new();
    collect_env_stack(root, source, offset, exclude_begin_until, &mut env_stack);
    env_stack.pop()
}

/// Attraversa il CST in ordine di apparizione mantenendo uno stack degli ambienti
/// aperti fino a `offset`.
fn collect_env_stack(
    node: Node<'_>,
    source: &str,
    offset: usize,
    exclude_begin_until: Option<usize>,
    stack: &mut Vec<String>,
) {
    if node.start_byte() > offset {
        return;
    }

    match node.kind() {
        "generic_environment"
        | "math_environment"
        | "comment_environment"
        | "verbatim_environment"
        | "listing_environment" => {
            let begin_node = node
                .child_by_field_name("begin")
                .or_else(|| find_child_by_kind(node, "begin"));
            let end_node = node
                .child_by_field_name("end")
                .or_else(|| find_child_by_kind(node, "end"));

            if let Some(begin) = begin_node {
                let is_currently_being_typed =
                    exclude_begin_until.is_some_and(|limit| begin.end_byte() >= limit);

                if begin.end_byte() <= offset && !is_currently_being_typed {
                    let is_closed_before_offset = end_node
                        .filter(|e| !e.is_missing() && e.end_byte() > e.start_byte())
                        .is_some_and(|e| e.start_byte() < offset);

                    if !is_closed_before_offset {
                        if let Some(name) = extract_env_name_from_begin_or_end(begin, source) {
                            stack.push(name);
                        }
                        // Esplora i figli interni dell'ambiente per eventuali ambienti annidati o ERROR.
                        let mut cursor = node.walk();
                        for child in node.children(&mut cursor) {
                            if child.id() != begin.id()
                                && end_node.is_none_or(|e| child.id() != e.id())
                            {
                                collect_env_stack(
                                    child,
                                    source,
                                    offset,
                                    exclude_begin_until,
                                    stack,
                                );
                            }
                        }
                        return;
                    }
                }
            }
        }
        "begin" => {
            let is_currently_being_typed =
                exclude_begin_until.is_some_and(|limit| node.end_byte() >= limit);
            if node.end_byte() <= offset && !is_currently_being_typed {
                if let Some(name) = extract_env_name_from_begin_or_end(node, source) {
                    stack.push(name);
                }
            }
            return;
        }
        "end" => {
            if node.end_byte() <= offset {
                if let Some(name) = extract_env_name_from_begin_or_end(node, source) {
                    if let Some(pos) = stack.iter().rposition(|open| open == &name) {
                        stack.truncate(pos);
                    }
                }
            }
            return;
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_env_stack(child, source, offset, exclude_begin_until, stack);
    }
}

/// Estrae il contesto di argomento obbligatorio `{...}` di un comando se `offset`
/// si trova all'interno di un gruppo graffo (completo o ancora aperto durante la digitazione).
fn find_inside_arg(root: Node<'_>, source: &str, offset: usize) -> Option<CommandArgContext> {
    // 1. Ricerca tramite nodo `curly_group*` chiuso/riconosciuto dal CST.
    if let Some(ctx) = find_inside_parsed_curly_group(root, source, offset) {
        return Some(ctx);
    }

    // 2. Ricerca tramite analisi di graffe `{` aperte e non ancora chiuse in nodi `ERROR`.
    find_inside_unclosed_brace(root, source, offset)
}

/// Risale dal nodo piu' interno a `offset` cercando un gruppo `curly_group*` che racchiuda `offset`
/// e associandolo al comando genitore (contando solo gli argomenti obbligatori `{...}`).
fn find_inside_parsed_curly_group(
    root: Node<'_>,
    source: &str,
    offset: usize,
) -> Option<CommandArgContext> {
    let bytes = source.as_bytes();
    let probes = [offset.saturating_sub(1), offset];

    for probe in probes {
        let mut current = root.descendant_for_byte_range(probe, probe);
        while let Some(node) = current {
            if is_curly_group_kind(node.kind()) && is_offset_inside_curly(node, bytes, offset) {
                if let Some(parent) = node.parent() {
                    if let Some(ctx) = resolve_command_for_curly_child(parent, node, source) {
                        return Some(ctx);
                    }
                }
            }
            current = node.parent();
        }
    }

    None
}

/// Verifica se `offset` e' strettamente dentro le graffe di un nodo `curly_group*`.
fn is_offset_inside_curly(group: Node<'_>, bytes: &[u8], offset: usize) -> bool {
    let start = group.start_byte();
    let end = group.end_byte();
    if end <= start || end > bytes.len() {
        return false;
    }

    let has_closing_brace = bytes[end - 1] == b'}';
    if has_closing_brace {
        start < offset && offset < end
    } else {
        start < offset && offset <= end
    }
}

/// Dato un nodo genitore e un suo figlio `curly_group*`, determina il comando proprietario
/// e l'indice 0-based dell'argomento obbligatorio `{...}` (ignorando `[...]`).
fn resolve_command_for_curly_child(
    parent: Node<'_>,
    target_group: Node<'_>,
    source: &str,
) -> Option<CommandArgContext> {
    // Caso A: il genitore stesso e' un nodo comando LaTeX (es. `generic_command`, `label_reference`,
    // `graphics_include`, `frac`, `begin`, `section`, ecc.).
    if let Some(cmd_name) = extract_command_name(parent, source) {
        let mut mandatory_index = 0usize;
        let mut cursor = parent.walk();
        for child in parent.children(&mut cursor) {
            if child.id() == target_group.id() {
                return Some(CommandArgContext {
                    command: cmd_name,
                    arg_index: mandatory_index,
                });
            }
            if is_curly_group_kind(child.kind()) {
                mandatory_index += 1;
            }
        }
    }

    // Caso B: `target_group` e' un argomento successivo a `\begin{env}` dentro `generic_environment`
    // o `ERROR` (es. `\begin{tabular}{|}`).
    let mut cursor = parent.walk();
    let siblings: Vec<Node<'_>> = parent.children(&mut cursor).collect();
    if let Some(target_pos) = siblings.iter().position(|n| n.id() == target_group.id()) {
        let mut curly_after_cmd = 0usize;
        for sib in siblings[..target_pos].iter().rev() {
            if is_curly_group_kind(sib.kind()) {
                curly_after_cmd += 1;
            } else if sib.kind() == "begin" {
                let begin_curly_count = count_curly_children(*sib);
                return Some(CommandArgContext {
                    command: "begin".to_string(),
                    arg_index: begin_curly_count + curly_after_cmd,
                });
            } else if let Some(cmd_name) = extract_command_name(*sib, source) {
                let cmd_curly_count = count_curly_children(*sib);
                return Some(CommandArgContext {
                    command: cmd_name,
                    arg_index: cmd_curly_count + curly_after_cmd,
                });
            }
        }
    }

    None
}

/// Analizza i nodi `ERROR` (o contenitori incompleti) che coprono `offset` per individuare
/// argomenti `{...}` la cui graffa chiusa `}` non e' ancora stata digitata
/// (es. `\eqref{eq:`, `\includegraphics[scale=0.5]{`, `\begin{tabular}{`).
/// Analizza i nodi `ERROR` (o contenitori incompleti) che coprono `offset` per individuare
/// argomenti `{...}` la cui graffa chiusa `}` non e' ancora stata digitata
/// (es. `\eqref{eq:`, `\includegraphics[scale=0.5]{`, `\begin{tabular}{`).
fn find_inside_unclosed_brace(
    root: Node<'_>,
    source: &str,
    offset: usize,
) -> Option<CommandArgContext> {
    let probe = offset.saturating_sub(1);
    let mut current = root.descendant_for_byte_range(probe, probe);
    let mut target_scope: Option<Node<'_>> = None;

    while let Some(node) = current {
        if node.kind() == "ERROR" || node.has_error() {
            target_scope = Some(node);
            if node.kind() == "ERROR" {
                break;
            }
        }
        current = node.parent();
    }

    let scope = target_scope?;
    let mut pending_cmd: Option<(String, usize)> = None;
    let mut open_braces: Vec<Option<(String, usize)>> = Vec::new();
    let mut bracket_depth: usize = 0;

    scan_unclosed_braces_in_scope(
        scope,
        source,
        offset,
        &mut pending_cmd,
        &mut open_braces,
        &mut bracket_depth,
    );

    open_braces
        .into_iter()
        .rev()
        .find_map(|entry| entry.map(|(command, arg_index)| CommandArgContext { command, arg_index }))
}

/// Scansione ricorsiva dei token e sotto-nodi fino a `offset` per tracciare le graffe `{` aperte
/// e associarle al comando immediatamente precedente, ignorando eventuali argomenti opzionali `[...]`.
fn scan_unclosed_braces_in_scope(
    node: Node<'_>,
    source: &str,
    offset: usize,
    pending_cmd: &mut Option<(String, usize)>,
    open_braces: &mut Vec<Option<(String, usize)>>,
    bracket_depth: &mut usize,
) {
    if node.start_byte() >= offset {
        return;
    }

    match node.kind() {
        "begin" => {
            if node.end_byte() <= offset {
                let consumed = count_curly_children(node);
                *pending_cmd = Some(("begin".to_string(), consumed));
                *bracket_depth = 0;
                return;
            }
        }
        "brack_group" | "brack_group_text" => {
            if node.end_byte() <= offset {
                // Gli argomenti opzionali `[...]` non incrementano `arg_index`.
                return;
            }
        }
        "[" => {
            if node.end_byte() <= offset {
                *bracket_depth += 1;
            }
            return;
        }
        "]" => {
            if node.end_byte() <= offset {
                *bracket_depth = bracket_depth.saturating_sub(1);
            }
            return;
        }
        kind if is_curly_group_kind(kind) => {
            if node.end_byte() <= offset {
                if *bracket_depth == 0 {
                    if let Some((_, ref mut idx)) = pending_cmd {
                        *idx += 1;
                    }
                }
                return;
            }
        }
        "{" => {
            if node.start_byte() < offset {
                let bound = if *bracket_depth == 0 {
                    if let Some(cmd_info) = pending_cmd.take() {
                        Some(cmd_info)
                    } else {
                        open_braces.last().cloned().flatten()
                    }
                } else {
                    None
                };
                open_braces.push(bound);
            }
            return;
        }
        "}" => {
            if node.end_byte() <= offset {
                open_braces.pop();
                if *bracket_depth == 0 {
                    *pending_cmd = None;
                }
            }
            return;
        }
        _ => {
            // Se e' un comando completo chiuso prima di `offset` (es. `\textbf{ok}`),
            // resetta eventuale `pending_cmd` precedente.
            if *bracket_depth == 0 && node.end_byte() <= offset && !node.has_error() {
                if let Some(cmd_name) = extract_command_name(node, source) {
                    if count_curly_children(node) > 0 {
                        *pending_cmd = None;
                        return;
                    }
                    *pending_cmd = Some((cmd_name, 0));
                    return;
                }
            }

            if node.child_count() == 0 {
                if *bracket_depth == 0 {
                    if let Some(text) = node_text(node, source) {
                        let trimmed = text.trim();
                        if let Some(stripped) = trimmed.strip_prefix('\\') {
                            let cmd = stripped.trim_end_matches('*');
                            if !cmd.is_empty() && cmd.chars().all(|c| c.is_ascii_alphabetic()) {
                                *pending_cmd = Some((cmd.to_string(), 0));
                                return;
                            }
                        } else if !trimmed.is_empty()
                            && trimmed != "*"
                            && node.kind() != "line_comment"
                        {
                            // Testo ordinario tra un comando e una `{` scollegata: invalida `pending_cmd`.
                            *pending_cmd = None;
                        }
                    }
                }
                return;
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        scan_unclosed_braces_in_scope(
            child,
            source,
            offset,
            pending_cmd,
            open_braces,
            bracket_depth,
        );
    }
}

/// Cerca il primo nodo figlio diretto con `kind` specificato evitando conflitti di lifetime
/// sul cursore `TreeCursor`.
fn find_child_by_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).find(|ch| ch.kind() == kind);
    found
}

/// Estrae il nome dell'ambiente da un nodo `generic_environment` / `math_environment`.
fn extract_env_name_from_environment(env_node: Node<'_>, source: &str) -> Option<String> {
    let begin = env_node
        .child_by_field_name("begin")
        .or_else(|| find_child_by_kind(env_node, "begin"))?;
    extract_env_name_from_begin_or_end(begin, source)
}

/// Estrae il nome dell'ambiente da un nodo `begin` o `end` (es. `\begin{tabular}` -> `"tabular"`).
pub(crate) fn extract_env_name_from_begin_or_end(node: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if is_curly_group_kind(child.kind()) {
            let raw = node_text(child, source)?;
            let inner = raw
                .strip_prefix('{')
                .unwrap_or(raw)
                .strip_suffix('}')
                .unwrap_or(raw)
                .trim();
            if !inner.is_empty() {
                return Some(inner.to_string());
            }
        }
    }
    None
}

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

fn count_curly_children(node: Node<'_>) -> usize {
    let mut count = 0;
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if is_curly_group_kind(child.kind()) {
            count += 1;
        }
    }
    count
}

pub(crate) fn node_text<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    source.get(node.start_byte()..node.end_byte())
}
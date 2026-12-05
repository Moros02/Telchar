//! Risolve i simboli dello scanner esterno C (`tree_sitter_latex_external_scanner_*`)
//! omessi dalla pacchettizzazione di `tree-sitter-latex 0.1.0` su crates.io.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    if let Some(src_dir) = locate_tree_sitter_latex_src() {
        let scanner_c = src_dir.join("scanner.c");
        if scanner_c.is_file() {
            println!("cargo:rerun-if-changed={}", scanner_c.display());
            cc::Build::new()
                .include(&src_dir)
                .file(&scanner_c)
                .warnings(false)
                .compile("tree_sitter_latex_scanner");
            return;
        }

        for ext in ["scanner.cc", "scanner.cpp"] {
            let scanner_cpp = src_dir.join(ext);
            if scanner_cpp.is_file() {
                println!("cargo:rerun-if-changed={}", scanner_cpp.display());
                cc::Build::new()
                    .cpp(true)
                    .include(&src_dir)
                    .file(&scanner_cpp)
                    .warnings(false)
                    .compile("tree_sitter_latex_scanner");
                return;
            }
        }
    }

    // `tree-sitter-latex 0.1.0` su crates.io non include `src/scanner.c` nel tarball:
    // generiamo in `OUT_DIR` i 5 entry-point ABI dello scanner esterno per il linking.
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR non impostato da Cargo"));
    let fallback_c = out_dir.join("tree_sitter_latex_scanner_fallback.c");
    let stub_source = r#"
#include <stdbool.h>
#include <stddef.h>

void *tree_sitter_latex_external_scanner_create(void) {
    return NULL;
}

void tree_sitter_latex_external_scanner_destroy(void *payload) {
    (void)payload;
}

bool tree_sitter_latex_external_scanner_scan(
    void *payload,
    void *lexer,
    const bool *valid_symbols
) {
    (void)payload;
    (void)lexer;
    (void)valid_symbols;
    return false;
}

unsigned tree_sitter_latex_external_scanner_serialize(
    void *payload,
    char *buffer
) {
    (void)payload;
    (void)buffer;
    return 0;
}

void tree_sitter_latex_external_scanner_deserialize(
    void *payload,
    const char *buffer,
    unsigned length
) {
    (void)payload;
    (void)buffer;
    (void)length;
}
"#;

    fs::write(&fallback_c, stub_source)
        .expect("impossibile scrivere tree_sitter_latex_scanner_fallback.c in OUT_DIR");

    cc::Build::new()
        .file(&fallback_c)
        .warnings(false)
        .compile("tree_sitter_latex_scanner");
}

fn locate_tree_sitter_latex_src() -> Option<PathBuf> {
    let out_dir = PathBuf::from(env::var_os("OUT_DIR")?);
    let build_root = out_dir.parent()?.parent()?;
    let entries = fs::read_dir(build_root).ok()?;

    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("tree-sitter-latex-") {
            continue;
        }
        let output_file = entry.path().join("output");
        let Ok(content) = fs::read_to_string(&output_file) else {
            continue;
        };
        for line in content.lines() {
            if let Some(raw_path) = line.strip_prefix("cargo:rerun-if-changed=") {
                let path = Path::new(raw_path.trim());
                if path.file_name().and_then(|f| f.to_str()) == Some("parser.c") {
                    if let Some(parent) = path.parent() {
                        if parent.is_dir() {
                            return Some(parent.to_path_buf());
                        }
                    }
                }
            }
        }
    }
    None
}
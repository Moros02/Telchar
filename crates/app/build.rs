//! Copia `pdfium.dll` (root del workspace o del crate) accanto all'eseguibile generato
//! (target/debug o target/release), cosi' funziona anche con il doppio clic
//! sull'.exe e non solo con `cargo run` (invariante I10).

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let candidati = [
        manifest.join("..").join("..").join("pdfium.dll"),
        manifest.join("pdfium.dll"),
    ];
    for c in &candidati {
        println!("cargo:rerun-if-changed={}", c.display());
    }

    let Some(dll) = candidati.iter().find(|p| p.exists()) else {
        println!("cargo:warning=pdfium.dll non trovato nella root del workspace: il visualizzatore PDF non funzionera'.");
        return;
    };

    // OUT_DIR = target/<profilo>/build/<crate>-<hash>/out  ->  risaliamo a target/<profilo>
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    if let Some(profilo) = out.ancestors().nth(3) {
        if let Err(e) = fs::copy(dll, profilo.join("pdfium.dll")) {
            println!("cargo:warning=Copia di pdfium.dll fallita: {e}");
        }
    }
}

//! Metriche dell'editor condivise tra la UI (numeri di riga) e `app.rs`
//! (scorrimento automatico verso il cursore).
//!
//! iced non espone quante righe *visuali* occupa una riga che va a capo, quindi
//! le stimiamo. La stima e' affidabile solo con un font a larghezza fissa e
//! dimensioni note: per questo l'editor usa `Font::MONOSPACE` con i valori
//! predefiniti di iced (16 px, interlinea 1.3). Se cambi font o dimensione
//! dell'editor, aggiorna queste costanti.

/// Dimensione predefinita del testo in iced.
pub const DIMENSIONE_TESTO: f32 = 16.0;
/// `LineHeight::Relative(1.3)` e' il valore predefinito di iced.
pub const ALTEZZA_RIGA: f32 = DIMENSIONE_TESTO * 1.3;
/// I font monospace di sistema (Courier New, DejaVu Sans Mono, Menlo...) hanno
/// un avanzamento di ~0.6 em.
pub const LARGHEZZA_CARATTERE: f32 = DIMENSIONE_TESTO * 0.6;

pub const PADDING_EDITOR: f32 = 5.0;
pub const SPAZIO_GUTTER: f32 = 6.0;
const PADDING_ORIZZONTALE_GUTTER: f32 = 8.0;

fn cifre(n_righe: usize) -> usize {
    n_righe.to_string().len().max(2)
}

pub fn larghezza_gutter(n_righe: usize) -> f32 {
    cifre(n_righe) as f32 * LARGHEZZA_CARATTERE + 2.0 * PADDING_ORIZZONTALE_GUTTER
}

/// Quanti caratteri entrano in una riga dell'editor, data la larghezza
/// complessiva del pannello (gutter incluso).
pub fn colonne(larghezza_pannello: f32, n_righe: usize) -> usize {
    let util = larghezza_pannello
        - larghezza_gutter(n_righe)
        - SPAZIO_GUTTER
        - 2.0 * PADDING_EDITOR;
    ((util / LARGHEZZA_CARATTERE).floor() as usize).max(1)
}

/// Spezza la riga in "parole" `(larghezza_parola, larghezza_spazi_finali)`.
/// Le occasioni di a-capo sono dopo gli spazi e dopo `-` e `/`.
fn segmenti(riga: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut parola = 0;
    let mut spazi = 0;

    for c in riga.chars() {
        let larghezza = if c == '\t' { 4 } else { 1 };
        if c.is_whitespace() {
            spazi += larghezza;
        } else {
            if spazi > 0 {
                out.push((parola, spazi));
                parola = 0;
                spazi = 0;
            }
            parola += larghezza;
            if c == '-' || c == '/' {
                out.push((parola, 0));
                parola = 0;
            }
        }
    }
    if parola > 0 || spazi > 0 {
        out.push((parola, spazi));
    }
    out
}

/// Stima di quante righe visuali occupa una riga logica con `colonne` caratteri
/// per riga (a-capo a parole; parole troppo lunghe spezzate a caratteri).
pub fn righe_visuali(riga: &str, colonne: usize) -> usize {
    let colonne = colonne.max(1);
    let mut righe = 1;
    let mut usato = 0;

    for (parola, spazi) in segmenti(riga) {
        if usato > 0 && usato + parola > colonne {
            righe += 1;
            usato = 0;
        }
        if usato + parola > colonne {
            // parola piu' lunga di una riga: spezzata a livello di carattere
            let extra = (parola - 1) / colonne;
            righe += extra;
            usato = parola - extra * colonne;
        } else {
            usato += parola;
        }
        // gli spazi finali possono "sforare" il margine senza andare a capo
        usato += spazi;
    }
    righe
}

/// Righe visuali di ogni riga logica (esattamente `n_righe` elementi).
pub fn righe_per_linea(testo: &str, n_righe: usize, colonne: usize) -> Vec<usize> {
    let mut v: Vec<usize> = testo
        .lines()
        .take(n_righe)
        .map(|l| righe_visuali(l, colonne))
        .collect();
    v.resize(n_righe, 1);
    v
}

/// Testo del gutter: il numero sulla prima riga visuale, righe vuote per le
/// continuazioni. Numeri allineati a destra con spazi (font monospace).
pub fn testo_gutter(righe: &[usize]) -> String {
    let larghezza = cifre(righe.len());
    let mut s = String::new();
    for (i, &r) in righe.iter().enumerate() {
        if i > 0 {
            s.push('\n');
        }
        s.push_str(&format!("{:>larghezza$}", i + 1));
        for _ in 1..r {
            s.push('\n');
        }
    }
    s
}

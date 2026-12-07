//! Ricerca e sostituzione **case-sensitive** sul buffer attivo.
//! Funzioni pure sul testo (righe 0-based, colonne in byte, come `Content::cursor_position()`);
//! lo stato della barra e' `RicercaState`. Le query su piu' righe non sono supportate.

#[derive(Debug, Clone, Default)]
pub struct RicercaState {
    pub visibile: bool,
    /// Mostra anche la riga "Sostituisci con".
    pub sostituisci: bool,
    pub query: String,
    pub rimpiazzo: String,
    /// Numero di corrispondenze nel buffer attivo.
    pub totale: usize,
    pub messaggio: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Corrispondenza {
    /// 0-based.
    pub riga: usize,
    /// Byte dall'inizio della riga.
    pub colonna: usize,
    /// Lunghezza in byte.
    pub lunghezza: usize,
}

fn query_valida(q: &str) -> bool {
    !q.is_empty() && !q.contains('\n') && !q.contains('\r')
}

/// Tutte le corrispondenze (non sovrapposte, per riga), in ordine di documento.
pub fn trova_tutte(testo: &str, q: &str) -> Vec<Corrispondenza> {
    if !query_valida(q) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (riga, linea) in testo.split('\n').enumerate() {
        let mut da = 0;
        while let Some(i) = linea[da..].find(q) {
            let colonna = da + i;
            out.push(Corrispondenza {
                riga,
                colonna,
                lunghezza: q.len(),
            });
            da = colonna + q.len();
        }
    }
    out
}

pub fn conta(testo: &str, q: &str) -> usize {
    trova_tutte(testo, q).len()
}

/// Prima corrispondenza che inizia a `da` o dopo; se non ce ne sono, riparte dall'inizio.
pub fn prossima(testo: &str, q: &str, da: (usize, usize)) -> Option<Corrispondenza> {
    let tutte = trova_tutte(testo, q);
    tutte
        .iter()
        .find(|m| (m.riga, m.colonna) >= da)
        .or_else(|| tutte.first())
        .copied()
}

/// Ultima corrispondenza che inizia prima di `prima_di`; se non ce ne sono, riparte dalla fine.
pub fn precedente(testo: &str, q: &str, prima_di: (usize, usize)) -> Option<Corrispondenza> {
    let tutte = trova_tutte(testo, q);
    tutte
        .iter()
        .rev()
        .find(|m| (m.riga, m.colonna) < prima_di)
        .or_else(|| tutte.last())
        .copied()
}

/// Da dove cercare, dato il cursore. Se la selezione corrente e' esattamente la query (cioe' la
/// corrispondenza gia' trovata), si salta oltre/prima di essa invece di ritrovarla.
/// `linea_cursore` e' il testo della riga del cursore.
pub fn punto_partenza(
    linea_cursore: &str,
    selezione: Option<&str>,
    cursore: (usize, usize),
    q: &str,
    avanti: bool,
) -> (usize, usize) {
    let (riga, col) = cursore;
    if selezione != Some(q) || q.is_empty() {
        return cursore;
    }
    let l = q.len();
    if avanti {
        // selezione dritta: cursore alla fine -> si parte da li'; selezione inversa: cursore
        // all'inizio -> si salta la corrispondenza.
        if linea_cursore.get(col..col + l) == Some(q) {
            (riga, col + l)
        } else {
            cursore
        }
    } else if col >= l && linea_cursore.get(col - l..col) == Some(q) {
        (riga, col - l)
    } else {
        cursore
    }
}

/// Sostituisce tutte le occorrenze (case-sensitive). Restituisce il nuovo testo e il numero
/// di sostituzioni.
pub fn sostituisci_tutto(testo: &str, q: &str, r: &str) -> (String, usize) {
    if !query_valida(q) {
        return (testo.to_string(), 0);
    }
    let n = testo.matches(q).count();
    if n == 0 {
        (testo.to_string(), 0)
    } else {
        (testo.replace(q, r), n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(riga: usize, colonna: usize, lunghezza: usize) -> Corrispondenza {
        Corrispondenza { riga, colonna, lunghezza }
    }

    #[test]
    fn la_ricerca_distingue_maiuscole_e_minuscole() {
        let t = "Foo foo FOO\nfoo";
        assert_eq!(trova_tutte(t, "foo"), vec![c(0, 4, 3), c(1, 0, 3)]);
        assert_eq!(trova_tutte(t, "Foo"), vec![c(0, 0, 3)]);
        assert_eq!(trova_tutte(t, "FOO"), vec![c(0, 8, 3)]);
        assert_eq!(conta(t, "fOo"), 0);
    }

    #[test]
    fn corrispondenze_non_sovrapposte() {
        assert_eq!(trova_tutte("aaaa", "aa"), vec![c(0, 0, 2), c(0, 2, 2)]);
    }

    #[test]
    fn colonne_in_byte_con_unicode() {
        // `è` = 2 byte
        assert_eq!(trova_tutte("è ab", "ab"), vec![c(0, 3, 2)]);
    }

    #[test]
    fn query_vuota_o_su_piu_righe_non_trova_nulla() {
        assert!(trova_tutte("abc", "").is_empty());
        assert!(trova_tutte("a\nb", "a\nb").is_empty());
    }

    #[test]
    fn prossima_con_giro() {
        let t = "x ab\nab y\nab";
        assert_eq!(prossima(t, "ab", (0, 0)), Some(c(0, 2, 2)));
        assert_eq!(prossima(t, "ab", (0, 2)), Some(c(0, 2, 2)));
        assert_eq!(prossima(t, "ab", (0, 3)), Some(c(1, 0, 2)));
        assert_eq!(prossima(t, "ab", (2, 1)), Some(c(0, 2, 2))); // giro
        assert_eq!(prossima(t, "zz", (0, 0)), None);
    }

    #[test]
    fn precedente_con_giro() {
        let t = "x ab\nab y\nab";
        assert_eq!(precedente(t, "ab", (2, 0)), Some(c(1, 0, 2)));
        assert_eq!(precedente(t, "ab", (1, 0)), Some(c(0, 2, 2)));
        assert_eq!(precedente(t, "ab", (0, 2)), Some(c(2, 0, 2))); // giro
        assert_eq!(precedente(t, "zz", (0, 0)), None);
    }

    #[test]
    fn punto_di_partenza_salta_la_selezione_corrente() {
        let linea = "x ab y";
        // selezione dritta "ab" (cursore alla fine, col 4)
        assert_eq!(punto_partenza(linea, Some("ab"), (0, 4), "ab", true), (0, 4));
        assert_eq!(punto_partenza(linea, Some("ab"), (0, 4), "ab", false), (0, 2));
        // selezione inversa (cursore all'inizio, col 2)
        assert_eq!(punto_partenza(linea, Some("ab"), (0, 2), "ab", true), (0, 4));
        assert_eq!(punto_partenza(linea, Some("ab"), (0, 2), "ab", false), (0, 2));
        // nessuna selezione o selezione diversa: cursore
        assert_eq!(punto_partenza(linea, None, (0, 3), "ab", true), (0, 3));
        assert_eq!(punto_partenza(linea, Some("x"), (0, 1), "ab", false), (0, 1));
    }

    #[test]
    fn avanti_dopo_una_corrispondenza_trova_la_successiva() {
        let t = "ab ab";
        let da = punto_partenza(t, Some("ab"), (0, 2), "ab", true);
        assert_eq!(prossima(t, "ab", da), Some(c(0, 3, 2)));
        let da = punto_partenza(t, Some("ab"), (0, 5), "ab", false);
        assert_eq!(precedente(t, "ab", da), Some(c(0, 0, 2)));
    }

    #[test]
    fn sostituzione_totale_case_sensitive() {
        assert_eq!(sostituisci_tutto("Foo foo\nfoo", "foo", "bar"), ("Foo bar\nbar".to_string(), 2));
        assert_eq!(sostituisci_tutto("abc", "x", "y"), ("abc".to_string(), 0));
        assert_eq!(sostituisci_tutto("abc", "", "y"), ("abc".to_string(), 0));
        assert_eq!(sostituisci_tutto("a b", "a b", ""), (String::new(), 1));
        // il rimpiazzo contiene la query: nessun ciclo
        assert_eq!(sostituisci_tutto("a a", "a", "aa"), ("aa aa".to_string(), 2));
    }
}

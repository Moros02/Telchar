//! Parsing dell'output del CLI `synctex` (funzioni pure, testabili con fixture).

use crate::SyncTexError;
use telchar_core::PdfLocation;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SorgenteGrezza {
    pub input: String,
    pub line: usize,
    pub column: Option<usize>,
}

/// Coppie chiave/valore tra `SyncTeX result begin` e `SyncTeX result end`.
fn campi(uscita: &str) -> Result<Vec<(&str, &str)>, SyncTexError> {
    let mut dentro = false;
    let mut visto = false;
    let mut campi = Vec::new();
    for riga in uscita.lines() {
        let t = riga.trim();
        if t == "SyncTeX result begin" {
            dentro = true;
            visto = true;
            continue;
        }
        if t == "SyncTeX result end" {
            break;
        }
        if dentro {
            if let Some((k, v)) = riga.split_once(':') {
                campi.push((k.trim(), v.trim()));
            }
        }
    }
    if visto {
        Ok(campi)
    } else {
        let anteprima: String = uscita.trim().chars().take(80).collect();
        Err(SyncTexError::Parse(format!(
            "manca 'SyncTeX result begin': {anteprima}"
        )))
    }
}

#[derive(Default)]
struct Parziale {
    page: Option<usize>,
    h: Option<f32>,
    v: Option<f32>,
    w: Option<f32>,
    altezza: Option<f32>,
}

impl Parziale {
    fn chiudi(&self) -> Option<PdfLocation> {
        let page = self.page?;
        let h = self.h?;
        let v = self.v?;
        let w = self.w.unwrap_or(0.0);
        let altezza = self.altezza.unwrap_or(0.0);
        if page == 0 {
            return None;
        }
        Some(PdfLocation {
            page: page - 1,
            x_pt: h,
            y_pt: (v - altezza).max(0.0),
            width_pt: w,
            height_pt: altezza,
        })
    }
}

/// `synctex view`: un record per ogni corrispondenza. `h`,`v` = origine del box (v = linea di
/// base), `W`,`H` = larghezza e altezza: il rettangolo e' (h, v - H, W, H).
pub(crate) fn parse_view(uscita: &str) -> Result<Vec<PdfLocation>, SyncTexError> {
    let mut risultati = Vec::new();
    let mut corrente = Parziale::default();
    for (chiave, valore) in campi(uscita)? {
        match chiave {
            "Output" => {
                risultati.extend(corrente.chiudi());
                corrente = Parziale::default();
            }
            "Page" => {
                if corrente.page.is_some() {
                    risultati.extend(corrente.chiudi());
                    corrente = Parziale::default();
                }
                corrente.page = valore.parse().ok();
            }
            "h" => corrente.h = valore.parse().ok(),
            "v" => corrente.v = valore.parse().ok(),
            "W" => corrente.w = valore.parse().ok(),
            "H" => corrente.altezza = valore.parse().ok(),
            _ => {}
        }
    }
    risultati.extend(corrente.chiudi());
    if risultati.is_empty() {
        Err(SyncTexError::NoMatch)
    } else {
        Ok(risultati)
    }
}

/// `synctex edit`: `Input`, `Line`, `Column` (-1 = sconosciuta).
pub(crate) fn parse_edit(uscita: &str) -> Result<SorgenteGrezza, SyncTexError> {
    let mut input: Option<&str> = None;
    let mut line: Option<i64> = None;
    let mut column: Option<i64> = None;
    for (chiave, valore) in campi(uscita)? {
        match chiave {
            "Input" if input.is_none() => input = Some(valore),
            "Line" if line.is_none() => line = valore.parse().ok(),
            "Column" if column.is_none() => column = valore.parse().ok(),
            _ => {}
        }
    }
    let Some(input) = input.filter(|i| !i.is_empty()) else {
        return Err(SyncTexError::NoMatch);
    };
    let Some(line) = line else {
        return Err(SyncTexError::Parse("manca 'Line'".into()));
    };
    if line < 1 {
        return Err(SyncTexError::NoMatch);
    }
    Ok(SorgenteGrezza {
        input: input.to_string(),
        line: line as usize,
        column: column.filter(|c| *c >= 0).map(|c| c as usize),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: &str = "This is SyncTeX command line utility, version 1.5
SyncTeX result begin
Output:/tmp/doc/main.pdf
Page:2
x:133.768356
y:134.764618
h:133.768356
v:141.123456
W:343.711060
H:9.962640
before:
offset:-1
middle:
after:
Output:/tmp/doc/main.pdf
Page:3
x:72.0
y:100.0
h:72.0
v:110.0
W:300.0
H:10.0
before:
offset:-1
middle:
after:
SyncTeX result end
";

    const EDIT: &str = "This is SyncTeX command line utility, version 1.5
SyncTeX result begin
Output:/tmp/doc/main.pdf
Input:./sez/intro.tex
Line:12
Column:-1
Offset:0
Context:
SyncTeX result end
";

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} != {b}");
    }

    #[test]
    fn view_due_record() {
        let r = parse_view(VIEW).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].page, 1);
        close(r[0].x_pt, 133.768356);
        close(r[0].y_pt, 141.123456 - 9.962640);
        close(r[0].width_pt, 343.711060);
        close(r[0].height_pt, 9.962640);
        assert_eq!(r[1].page, 2);
        close(r[1].y_pt, 100.0);
    }

    #[test]
    fn view_percorso_windows() {
        let uscita = "SyncTeX result begin
Output:C:\\build\\main.pdf
Page:1
h:10
v:20
W:5
H:4
SyncTeX result end";
        let r = parse_view(uscita).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].page, 0);
        close(r[0].y_pt, 16.0);
    }

    #[test]
    fn view_senza_record_e_nessuna_corrispondenza() {
        let uscita = "SyncTeX result begin\nSyncTeX result end\n";
        assert_eq!(parse_view(uscita), Err(SyncTexError::NoMatch));
    }

    #[test]
    fn view_senza_marcatori_e_errore_di_parsing() {
        assert!(matches!(
            parse_view("SyncTeX ERROR: boh"),
            Err(SyncTexError::Parse(_))
        ));
        assert!(matches!(parse_view(""), Err(SyncTexError::Parse(_))));
    }

    #[test]
    fn view_scarta_pagina_zero() {
        let uscita = "SyncTeX result begin\nOutput:x.pdf\nPage:0\nh:1\nv:1\nSyncTeX result end";
        assert_eq!(parse_view(uscita), Err(SyncTexError::NoMatch));
    }

    #[test]
    fn edit_con_colonna_sconosciuta() {
        let r = parse_edit(EDIT).unwrap();
        assert_eq!(
            r,
            SorgenteGrezza {
                input: "./sez/intro.tex".into(),
                line: 12,
                column: None
            }
        );
    }

    #[test]
    fn edit_con_colonna() {
        let uscita = "SyncTeX result begin\nInput:/a/b.tex\nLine:3\nColumn:7\nSyncTeX result end";
        let r = parse_edit(uscita).unwrap();
        assert_eq!(r.column, Some(7));
        assert_eq!(r.line, 3);
    }

    #[test]
    fn edit_senza_input_o_con_riga_zero() {
        let vuoto = "SyncTeX result begin\nSyncTeX result end";
        assert_eq!(parse_edit(vuoto), Err(SyncTexError::NoMatch));
        let zero = "SyncTeX result begin\nInput:a.tex\nLine:0\nSyncTeX result end";
        assert_eq!(parse_edit(zero), Err(SyncTexError::NoMatch));
    }

    #[test]
    fn edit_senza_riga_e_errore_di_parsing() {
        let uscita = "SyncTeX result begin\nInput:a.tex\nSyncTeX result end";
        assert!(matches!(parse_edit(uscita), Err(SyncTexError::Parse(_))));
    }

    #[test]
    fn fine_di_riga_windows() {
        let uscita = EDIT.replace('\n', "\r\n");
        assert_eq!(parse_edit(&uscita).unwrap().line, 12);
    }
}

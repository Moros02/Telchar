//! Simboli del documento (Outline), indipendenti dal protocollo LSP.
//! Righe 1-based, come nel resto dei tipi pubblici (CONTRACTS.md §1).

/// Tipo di simbolo. Per le sezioni vale `level()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Part,
    Chapter,
    Section,
    SubSection,
    SubSubSection,
    Paragraph,
    Label,
    Environment,
    Other,
}

impl SymbolKind {
    /// Livello gerarchico delle sezioni (0 = `\part`); `None` per label, ambienti e altro.
    pub fn level(self) -> Option<u8> {
        match self {
            SymbolKind::Part => Some(0),
            SymbolKind::Chapter => Some(1),
            SymbolKind::Section => Some(2),
            SymbolKind::SubSection => Some(3),
            SymbolKind::SubSubSection => Some(4),
            SymbolKind::Paragraph => Some(5),
            SymbolKind::Label | SymbolKind::Environment | SymbolKind::Other => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutlineSymbol {
    pub name: String,
    pub kind: SymbolKind,
    /// 1-based.
    pub line: usize,
    pub children: Vec<OutlineSymbol>,
}

/// Appiattisce l'albero in ordine di documento, con la profondita' di ogni voce.
pub fn flatten_outline(symbols: &[OutlineSymbol]) -> Vec<(usize, &OutlineSymbol)> {
    fn visita<'a>(
        simboli: &'a [OutlineSymbol],
        profondita: usize,
        out: &mut Vec<(usize, &'a OutlineSymbol)>,
    ) {
        for s in simboli {
            out.push((profondita, s));
            visita(&s.children, profondita + 1, out);
        }
    }
    let mut out = Vec::new();
    visita(symbols, 0, &mut out);
    out
}

fn chiudi_in_cima(pila: &mut Vec<OutlineSymbol>, radice: &mut Vec<OutlineSymbol>) {
    if let Some(finito) = pila.pop() {
        match pila.last_mut() {
            Some(padre) => padre.children.push(finito),
            None => radice.push(finito),
        }
    }
}

/// Costruisce l'albero da una lista piatta (ordine di documento): le sezioni si annidano per
/// livello; label, ambienti e altro diventano figli della sezione aperta piu' profonda.
pub fn nest_by_level(flat: Vec<OutlineSymbol>) -> Vec<OutlineSymbol> {
    let mut radice: Vec<OutlineSymbol> = Vec::new();
    let mut pila: Vec<OutlineSymbol> = Vec::new();

    for simbolo in flat {
        match simbolo.kind.level() {
            Some(livello) => {
                while pila
                    .last()
                    .and_then(|t| t.kind.level())
                    .is_some_and(|l| l >= livello)
                {
                    chiudi_in_cima(&mut pila, &mut radice);
                }
                pila.push(simbolo);
            }
            None => match pila.last_mut() {
                Some(sezione) => sezione.children.push(simbolo),
                None => radice.push(simbolo),
            },
        }
    }
    while !pila.is_empty() {
        chiudi_in_cima(&mut pila, &mut radice);
    }
    radice
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(nome: &str, kind: SymbolKind, line: usize) -> OutlineSymbol {
        OutlineSymbol {
            name: nome.to_string(),
            kind,
            line,
            children: Vec::new(),
        }
    }

    #[test]
    fn livelli_delle_sezioni() {
        assert_eq!(SymbolKind::Part.level(), Some(0));
        assert_eq!(SymbolKind::Section.level(), Some(2));
        assert_eq!(SymbolKind::Paragraph.level(), Some(5));
        assert_eq!(SymbolKind::Label.level(), None);
        assert_eq!(SymbolKind::Environment.level(), None);
        assert_eq!(SymbolKind::Other.level(), None);
    }

    #[test]
    fn nesting_per_livello() {
        let piatta = vec![
            s("A", SymbolKind::Section, 1),
            s("x", SymbolKind::Label, 2),
            s("B", SymbolKind::SubSection, 5),
            s("y", SymbolKind::Label, 6),
            s("C", SymbolKind::Section, 10),
        ];
        let albero = nest_by_level(piatta);
        assert_eq!(albero.len(), 2);
        assert_eq!(albero[0].name, "A");
        assert_eq!(albero[0].children.len(), 2);
        assert_eq!(albero[0].children[0].name, "x");
        assert_eq!(albero[0].children[1].name, "B");
        assert_eq!(albero[0].children[1].children[0].name, "y");
        assert_eq!(albero[1].name, "C");
        assert!(albero[1].children.is_empty());
    }

    #[test]
    fn nesting_con_simboli_prima_di_ogni_sezione() {
        let albero = nest_by_level(vec![
            s("pre", SymbolKind::Label, 1),
            s("Cap", SymbolKind::Chapter, 3),
            s("Sez", SymbolKind::Section, 4),
            s("Cap2", SymbolKind::Chapter, 9),
        ]);
        assert_eq!(albero.len(), 3);
        assert_eq!(albero[0].name, "pre");
        assert_eq!(albero[1].children[0].name, "Sez");
        assert_eq!(albero[2].name, "Cap2");
    }

    #[test]
    fn nesting_vuoto() {
        assert!(nest_by_level(Vec::new()).is_empty());
    }

    #[test]
    fn appiattimento_con_profondita() {
        let albero = nest_by_level(vec![
            s("A", SymbolKind::Section, 1),
            s("B", SymbolKind::SubSection, 2),
            s("C", SymbolKind::Section, 3),
        ]);
        let piatta = flatten_outline(&albero);
        let voci: Vec<(usize, &str)> = piatta.iter().map(|(p, s)| (*p, s.name.as_str())).collect();
        assert_eq!(voci, vec![(0, "A"), (1, "B"), (0, "C")]);
    }
}

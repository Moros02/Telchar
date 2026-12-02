use telchar_build::BuildId;

/// Stato dello scheduler di build: una sola build alla volta, con coalescenza delle richieste.
#[derive(Debug, Default)]
pub struct BuildScheduler {
    running: Option<BuildId>,
    pending: bool,
    next_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Richiesta {
    /// Nessuna build in corso: si parte con questo id.
    Avvia(BuildId),
    /// Build in corso: la richiesta e' stata accodata (una sola, coalescente).
    InCoda,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Termine {
    /// Id superato o gia' terminato: l'evento va ignorato.
    Scartato,
    Libero,
    /// Era stata accodata una richiesta: va avviata una sola nuova build.
    Riparti,
}

impl BuildScheduler {
    pub fn richiedi(&mut self) -> Richiesta {
        if self.running.is_some() {
            self.pending = true;
            return Richiesta::InCoda;
        }
        self.next_id += 1;
        let id = BuildId(self.next_id);
        self.running = Some(id);
        Richiesta::Avvia(id)
    }

    pub fn in_corso(&self) -> Option<BuildId> {
        self.running
    }

    pub fn e_corrente(&self, id: BuildId) -> bool {
        self.running == Some(id)
    }

    /// Azzera la coda e restituisce la build da cancellare. `running` resta valorizzato
    /// finche' non arriva `Cancelled` (o `termina` per la fase di salvataggio).
    pub fn annulla(&mut self) -> Option<BuildId> {
        self.pending = false;
        self.running
    }

    pub fn termina(&mut self, id: BuildId) -> Termine {
        if self.running != Some(id) {
            return Termine::Scartato;
        }
        self.running = None;
        if self.pending {
            self.pending = false;
            Termine::Riparti
        } else {
            Termine::Libero
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_prima_richiesta_avvia() {
        let mut s = BuildScheduler::default();
        assert_eq!(s.richiedi(), Richiesta::Avvia(BuildId(1)));
        assert_eq!(s.in_corso(), Some(BuildId(1)));
        assert!(s.e_corrente(BuildId(1)));
    }

    #[test]
    fn le_richieste_durante_la_build_si_coalescono() {
        let mut s = BuildScheduler::default();
        assert_eq!(s.richiedi(), Richiesta::Avvia(BuildId(1)));
        assert_eq!(s.richiedi(), Richiesta::InCoda);
        assert_eq!(s.richiedi(), Richiesta::InCoda);
        assert_eq!(s.termina(BuildId(1)), Termine::Riparti);
        assert_eq!(s.richiedi(), Richiesta::Avvia(BuildId(2)));
        assert_eq!(s.termina(BuildId(2)), Termine::Libero);
        assert_eq!(s.in_corso(), None);
    }

    #[test]
    fn un_id_superato_viene_scartato() {
        let mut s = BuildScheduler::default();
        s.richiedi();
        assert_eq!(s.termina(BuildId(99)), Termine::Scartato);
        assert_eq!(s.in_corso(), Some(BuildId(1)));
        assert!(!s.e_corrente(BuildId(99)));
    }

    #[test]
    fn un_evento_ripetuto_viene_scartato() {
        let mut s = BuildScheduler::default();
        s.richiedi();
        assert_eq!(s.termina(BuildId(1)), Termine::Libero);
        assert_eq!(s.termina(BuildId(1)), Termine::Scartato);
    }

    #[test]
    fn annulla_azzera_la_coda_e_attende_l_evento() {
        let mut s = BuildScheduler::default();
        s.richiedi();
        s.richiedi();
        assert_eq!(s.annulla(), Some(BuildId(1)));
        assert_eq!(s.in_corso(), Some(BuildId(1)));
        assert_eq!(s.termina(BuildId(1)), Termine::Libero);
    }

    #[test]
    fn annulla_senza_build() {
        let mut s = BuildScheduler::default();
        assert_eq!(s.annulla(), None);
    }

    #[test]
    fn gli_id_crescono() {
        let mut s = BuildScheduler::default();
        s.richiedi();
        s.termina(BuildId(1));
        assert_eq!(s.richiedi(), Richiesta::Avvia(BuildId(2)));
    }
}

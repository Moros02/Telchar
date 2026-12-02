//! Cache LRU delle pagine rasterizzate, con chiave intera (nessun confronto su `f32`).

use std::collections::{HashMap, VecDeque};

pub const CAPACITA_PREDEFINITA: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PageKey {
    pub generation: u64,
    pub page: usize,
    pub zoom_milli: u32,
}

#[derive(Debug)]
pub struct PageCache<V> {
    capacity: usize,
    map: HashMap<PageKey, V>,
    /// Fronte = meno recente, retro = piu' recente.
    order: VecDeque<PageKey>,
}

impl<V: Clone> PageCache<V> {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn contains(&self, key: &PageKey) -> bool {
        self.map.contains_key(key)
    }

    /// Restituisce una copia del valore e lo marca come usato di recente.
    pub fn get(&mut self, key: &PageKey) -> Option<V> {
        if !self.map.contains_key(key) {
            return None;
        }
        self.tocca(*key);
        self.map.get(key).cloned()
    }

    pub fn insert(&mut self, key: PageKey, value: V) {
        if self.map.insert(key, value).is_some() {
            self.tocca(key);
            return;
        }
        self.order.push_back(key);
        if self.map.len() > self.capacity {
            if let Some(vecchia) = self.order.pop_front() {
                self.map.remove(&vecchia);
            }
        }
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }

    fn tocca(&mut self, key: PageKey) {
        if let Some(pos) = self.order.iter().position(|k| *k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(page: usize) -> PageKey {
        PageKey {
            generation: 1,
            page,
            zoom_milli: 1000,
        }
    }

    #[test]
    fn inserisce_e_recupera() {
        let mut c = PageCache::new(2);
        assert!(c.is_empty());
        c.insert(k(0), 10);
        assert_eq!(c.get(&k(0)), Some(10));
        assert_eq!(c.get(&k(1)), None);
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn elimina_il_meno_recente() {
        let mut c = PageCache::new(2);
        c.insert(k(0), 0);
        c.insert(k(1), 1);
        c.insert(k(2), 2);
        assert!(!c.contains(&k(0)));
        assert!(c.contains(&k(1)));
        assert!(c.contains(&k(2)));
    }

    #[test]
    fn get_rinnova_la_recenza() {
        let mut c = PageCache::new(2);
        c.insert(k(0), 0);
        c.insert(k(1), 1);
        assert_eq!(c.get(&k(0)), Some(0));
        c.insert(k(2), 2);
        assert!(c.contains(&k(0)));
        assert!(!c.contains(&k(1)));
    }

    #[test]
    fn reinserire_sostituisce_senza_crescere() {
        let mut c = PageCache::new(2);
        c.insert(k(0), 0);
        c.insert(k(0), 5);
        assert_eq!(c.len(), 1);
        assert_eq!(c.get(&k(0)), Some(5));
    }

    #[test]
    fn chiavi_con_generazione_o_zoom_diversi_sono_distinte() {
        let mut c = PageCache::new(4);
        c.insert(k(0), 1);
        let altra_gen = PageKey { generation: 2, ..k(0) };
        let altro_zoom = PageKey { zoom_milli: 1250, ..k(0) };
        assert_eq!(c.get(&altra_gen), None);
        assert_eq!(c.get(&altro_zoom), None);
    }

    #[test]
    fn clear_svuota_tutto() {
        let mut c = PageCache::new(2);
        c.insert(k(0), 0);
        c.insert(k(1), 1);
        c.clear();
        assert!(c.is_empty());
        assert_eq!(c.get(&k(0)), None);
    }

    #[test]
    fn capacita_zero_diventa_uno() {
        let mut c = PageCache::new(0);
        c.insert(k(0), 0);
        c.insert(k(1), 1);
        assert_eq!(c.len(), 1);
        assert!(c.contains(&k(1)));
    }
}

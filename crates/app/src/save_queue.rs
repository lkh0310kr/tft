//! Per-document save generations, in-flight writes and the one write that
//! waits behind them. Hosts own the actual write; this is the queue policy.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

#[derive(Debug)]
pub struct SaveQueue<K> {
    generations: HashMap<K, u64>,
    saving: HashSet<K>,
    pending: HashMap<K, (u64, String)>,
}

impl<K> Default for SaveQueue<K> {
    fn default() -> Self {
        Self {
            generations: HashMap::new(),
            saving: HashSet::new(),
            pending: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Clone> SaveQueue<K> {
    pub fn next_generation(&mut self, key: &K) -> u64 {
        let generation = self.generations.entry(key.clone()).or_default();
        *generation = generation.wrapping_add(1);
        *generation
    }

    pub fn generation(&self, key: &K) -> Option<u64> {
        self.generations.get(key).copied()
    }

    pub fn is_saving(&self, key: &K) -> bool {
        self.saving.contains(key)
    }

    /// A write is in flight or waiting behind one.
    pub fn is_busy(&self, key: &K) -> bool {
        self.saving.contains(key) || self.pending.contains_key(key)
    }

    /// Any document has a write in flight or waiting.
    pub fn has_work(&self) -> bool {
        !self.saving.is_empty() || !self.pending.is_empty()
    }

    /// Drops a queued write without touching one already in flight.
    pub fn cancel_pending(&mut self, key: &K) {
        self.pending.remove(key);
    }

    pub fn begin(&mut self, key: &K) {
        self.saving.insert(key.clone());
    }

    pub fn queue(&mut self, key: &K, generation: u64, contents: String) {
        self.pending.insert(key.clone(), (generation, contents));
    }

    /// Ends the in-flight write and returns the one queued behind it.
    pub fn finish(&mut self, key: &K) -> Option<(u64, String)> {
        self.saving.remove(key);
        self.pending.remove(key)
    }

    pub fn forget(&mut self, key: &K) {
        self.generations.remove(key);
        self.saving.remove(key);
        self.pending.remove(key);
    }

    pub fn clear(&mut self) {
        self.generations.clear();
        self.saving.clear();
        self.pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_queues_behind_the_one_in_flight() {
        let mut queue = SaveQueue::default();
        let key = 1;
        let first = queue.next_generation(&key);
        queue.begin(&key);
        assert!(queue.is_saving(&key));
        let second = queue.next_generation(&key);
        queue.queue(&key, second, "next".into());
        assert!(queue.is_busy(&key));
        assert_eq!(queue.finish(&key), Some((second, "next".into())));
        assert!(!queue.is_busy(&key));
        assert_eq!(queue.generation(&key), Some(second));
        assert_ne!(first, second);
    }

    #[test]
    fn cancel_pending_leaves_the_in_flight_write_alone() {
        let mut queue = SaveQueue::default();
        let key = 1;
        queue.next_generation(&key);
        queue.begin(&key);
        queue.queue(&key, 1, "queued".into());
        queue.cancel_pending(&key);
        assert!(queue.is_saving(&key));
        assert_eq!(queue.finish(&key), None);
        queue.forget(&key);
        assert_eq!(queue.generation(&key), None);
    }
}

use std::collections::HashMap;
use std::time::Instant;

struct CacheEntry<T> {
    line: T,
    last_used: Instant,
}

/// Bounded LRU cache mapping line-crop content hashes to previous readings
/// for sub-millisecond incremental notetaking canvas updates.
pub struct LineCache<T> {
    capacity: usize,
    entries: HashMap<u64, CacheEntry<T>>,
}

impl<T: Clone> LineCache<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
        }
    }

    pub fn get(&mut self, key: u64) -> Option<T> {
        let entry = self.entries.get_mut(&key)?;
        entry.last_used = Instant::now();
        Some(entry.line.clone())
    }

    pub fn insert(&mut self, key: u64, line: T) {
        if self.entries.len() >= self.capacity && !self.entries.contains_key(&key) {
            if let Some(evict_key) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| *k)
            {
                self.entries.remove(&evict_key);
            }
        }
        self.entries.insert(
            key,
            CacheEntry {
                line,
                last_used: Instant::now(),
            },
        );
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

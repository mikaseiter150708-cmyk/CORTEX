//! Caches of the service with a fixed upper limit in bytes (20 §3.2): the least recently used
//! entries leave when the limit is reached, and everything leaves on the memory-pressure signal
//! (20 §3.6). A cache never decides what is true: what it holds can always be read again from the
//! record.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};

/// Bytes counted for the bookkeeping of one entry, on top of its key and its value.
const ENTRY_OVERHEAD: usize = 96;

/// Limit of the cache for lessons, preferences, decisions and dead ends as recall reads them.
pub const MEMORY_LIMIT: usize = 20 * 1024 * 1024;
/// Limit of the cache for query embeddings.
pub const QUERY_EMBEDDINGS_LIMIT: usize = 1024 * 1024;
/// Limit of the cache for project recognition.
pub const PROJECTS_LIMIT: usize = 1024 * 1024;
/// Limit of the cache of recent recall answers (05 §18.11: a repeated query within 10 minutes).
pub const RESULTS_LIMIT: usize = 2 * 1024 * 1024;

struct Entry<V> {
    value: V,
    bytes: usize,
    used: u64,
}

struct Inner<V> {
    map: HashMap<String, Entry<V>>,
    /// Last use → key, oldest first.
    order: BTreeMap<u64, String>,
    bytes: usize,
    clock: u64,
}

/// What a cache holds right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct CacheStats {
    /// Name of the cache.
    pub name: &'static str,
    /// Upper limit in bytes.
    pub limit_bytes: usize,
    /// Bytes held.
    pub used_bytes: usize,
    /// Entries held.
    pub entries: usize,
}

/// A cache that never holds more than `limit` bytes. Values are cheap to clone (`Arc`).
pub struct ByteCache<V> {
    name: &'static str,
    limit: usize,
    inner: Mutex<Inner<V>>,
}

impl<V> std::fmt::Debug for ByteCache<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ByteCache")
            .field("name", &self.name)
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

impl<V: Clone> ByteCache<V> {
    /// An empty cache that holds at most `limit` bytes.
    #[must_use]
    pub fn new(name: &'static str, limit: usize) -> Self {
        Self {
            name,
            limit,
            inner: Mutex::new(Inner {
                map: HashMap::new(),
                order: BTreeMap::new(),
                bytes: 0,
                clock: 0,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner<V>> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The value of a key; reading it makes it the most recently used.
    pub fn get(&self, key: &str) -> Option<V> {
        let mut c = self.lock();
        c.clock += 1;
        let now = c.clock;
        let e = c.map.get_mut(key)?;
        let before = std::mem::replace(&mut e.used, now);
        let value = e.value.clone();
        c.order.remove(&before);
        c.order.insert(now, key.to_string());
        Some(value)
    }

    /// Keep a value that takes `bytes` bytes. The least recently used entries leave until the
    /// limit holds again; a value larger than the whole limit is not kept at all.
    pub fn insert(&self, key: &str, value: V, bytes: usize) {
        let cost = bytes + key.len() + ENTRY_OVERHEAD;
        let mut c = self.lock();
        if let Some(old) = c.map.remove(key) {
            c.order.remove(&old.used);
            c.bytes -= old.bytes;
        }
        if cost > self.limit {
            return;
        }
        while c.bytes + cost > self.limit {
            let Some((_, oldest)) = c.order.pop_first() else {
                break;
            };
            if let Some(gone) = c.map.remove(&oldest) {
                c.bytes -= gone.bytes;
            }
        }
        c.clock += 1;
        let now = c.clock;
        c.order.insert(now, key.to_string());
        c.bytes += cost;
        c.map.insert(
            key.to_string(),
            Entry {
                value,
                bytes: cost,
                used: now,
            },
        );
    }

    /// Forget one key (its source changed).
    pub fn remove(&self, key: &str) {
        let mut c = self.lock();
        if let Some(old) = c.map.remove(key) {
            c.order.remove(&old.used);
            c.bytes -= old.bytes;
        }
    }

    /// Empty the cache and give its memory back. Returns the bytes it held.
    pub fn clear(&self) -> usize {
        let mut c = self.lock();
        let held = c.bytes;
        // new, empty tables: `clear()` would keep their allocations
        c.map = HashMap::new();
        c.order = BTreeMap::new();
        c.bytes = 0;
        held
    }

    /// What it holds right now.
    pub fn stats(&self) -> CacheStats {
        let c = self.lock();
        CacheStats {
            name: self.name,
            limit_bytes: self.limit,
            used_bytes: c.bytes,
            entries: c.map.len(),
        }
    }
}

/// The caches of the service, each with its limit of 20 §3.2.
#[derive(Debug)]
pub struct Caches {
    /// Lessons, preferences, decisions and dead ends as recall reads them (05), at most 20 MB. The
    /// recall engine keeps its in-memory index, the entity table and recent results here (each a
    /// typed value behind `Any`, see `recall::index`).
    pub memory: ByteCache<Arc<dyn std::any::Any + Send + Sync>>,
    /// Embeddings of recent queries (05), at most 1 MB.
    pub query_embeddings: ByteCache<Arc<[f32]>>,
    /// Folder → project of the recognition (05), at most 1 MB.
    pub projects: ByteCache<Arc<str>>,
    /// Recent recall answers (05 §18.11), at most 2 MB.
    pub results: ByteCache<Arc<dyn std::any::Any + Send + Sync>>,
}

impl Default for Caches {
    fn default() -> Self {
        Self {
            memory: ByteCache::new("memory", MEMORY_LIMIT),
            query_embeddings: ByteCache::new("query_embeddings", QUERY_EMBEDDINGS_LIMIT),
            projects: ByteCache::new("projects", PROJECTS_LIMIT),
            results: ByteCache::new("results", RESULTS_LIMIT),
        }
    }
}

impl Caches {
    /// Empty every cache (memory pressure, 20 §3.6). Returns the bytes they held.
    pub fn clear(&self) -> usize {
        self.memory.clear()
            + self.query_embeddings.clear()
            + self.projects.clear()
            + self.results.clear()
    }

    /// What each cache holds right now.
    #[must_use]
    pub fn stats(&self) -> Vec<CacheStats> {
        vec![
            self.memory.stats(),
            self.query_embeddings.stats(),
            self.projects.stats(),
            self.results.stats(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_holds_more_than_its_limit() {
        let c: ByteCache<Arc<str>> = ByteCache::new("t", 10_000);
        for i in 0..200 {
            c.insert(&format!("key-{i}"), Arc::from("x".repeat(500)), 500);
            assert!(c.stats().used_bytes <= 10_000, "over the limit at {i}");
        }
        let s = c.stats();
        assert!(s.entries > 0 && s.entries < 200);
        // the newest are kept, the oldest left
        assert!(c.get("key-199").is_some());
        assert!(c.get("key-0").is_none());
    }

    #[test]
    fn a_read_keeps_an_entry_from_leaving() {
        let cost = 100 + 1 + ENTRY_OVERHEAD;
        let c: ByteCache<u32> = ByteCache::new("t", 3 * cost);
        c.insert("a", 1, 100);
        c.insert("b", 2, 100);
        c.insert("c", 3, 100);
        assert_eq!(c.get("a"), Some(1)); // now the most recently used
        c.insert("d", 4, 100); // "b" is the oldest and leaves
        assert_eq!(c.get("b"), None);
        assert_eq!(c.get("a"), Some(1));
        assert_eq!(c.get("c"), Some(3));
        assert_eq!(c.get("d"), Some(4));
    }

    #[test]
    fn a_value_larger_than_the_limit_is_not_kept() {
        let c: ByteCache<u32> = ByteCache::new("t", 1_000);
        c.insert("small", 1, 10);
        c.insert("huge", 2, 5_000);
        assert_eq!(c.get("huge"), None);
        assert_eq!(c.get("small"), Some(1));
        // replacing a key with something too large removes the old value too
        c.insert("small", 3, 5_000);
        assert_eq!(c.get("small"), None);
        assert_eq!(c.stats().used_bytes, 0);
    }

    #[test]
    fn replacing_and_removing_keep_the_count_of_bytes_right() {
        let c: ByteCache<u32> = ByteCache::new("t", 100_000);
        c.insert("k", 1, 1_000);
        c.insert("k", 2, 10);
        assert_eq!(c.stats().entries, 1);
        assert_eq!(c.stats().used_bytes, 10 + 1 + ENTRY_OVERHEAD);
        assert_eq!(c.get("k"), Some(2));
        c.remove("k");
        assert_eq!(c.stats().used_bytes, 0);
        assert_eq!(c.stats().entries, 0);
    }

    #[test]
    fn the_registry_has_the_limits_of_the_spec_and_empties_everything() {
        let c = Caches::default();
        let limits: Vec<(&str, usize)> =
            c.stats().iter().map(|s| (s.name, s.limit_bytes)).collect();
        assert_eq!(
            limits,
            vec![
                ("memory", 20 * 1024 * 1024),
                ("query_embeddings", 1024 * 1024),
                ("projects", 1024 * 1024),
                ("results", 2 * 1024 * 1024)
            ]
        );
        c.memory.insert(
            "les_1",
            Arc::new(serde_json::json!({"rule": "ask first"})),
            64,
        );
        c.query_embeddings
            .insert("q", Arc::from(vec![0.5f32; 384]), 384 * 4);
        c.projects.insert("/work/app", Arc::from("prj_1"), 5);
        let held: usize = c.stats().iter().map(|s| s.used_bytes).sum();
        assert!(held > 0);
        assert_eq!(c.clear(), held);
        assert!(c
            .stats()
            .iter()
            .all(|s| s.used_bytes == 0 && s.entries == 0));
        assert!(c.memory.get("les_1").is_none());
    }
}

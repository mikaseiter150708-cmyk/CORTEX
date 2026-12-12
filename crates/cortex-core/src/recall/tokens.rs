//! The packer's token counter (05 §18.8: `cl100k` through `tiktoken-rs`). The encoder takes some
//! megabytes and a fraction of a second to load, so the service keeps one, loaded on the first
//! recall and given back after a minute without one (the "load on demand, release when idle" rule of
//! 20 §3.2) or at once on memory pressure.

use crate::error::Result;
use crate::ingest::chunk::{Cl100k, Tokens};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// After this long without a recall the encoder is given back.
pub const IDLE: Duration = Duration::from_secs(60);

/// A lazily loaded encoder.
#[derive(Default)]
pub struct Slot {
    inner: Mutex<Option<(Arc<Cl100k>, Instant)>>,
}

impl std::fmt::Debug for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slot")
            .field("loaded", &self.loaded())
            .finish()
    }
}

impl Slot {
    /// The encoder, loaded if needed.
    pub fn get(&self) -> Result<Arc<Cl100k>> {
        let mut g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((enc, used)) = g.as_mut() {
            *used = Instant::now();
            return Ok(enc.clone());
        }
        let enc = Arc::new(Cl100k::new()?);
        *g = Some((enc.clone(), Instant::now()));
        Ok(enc)
    }

    /// Is it loaded?
    #[must_use]
    pub fn loaded(&self) -> bool {
        self.inner.lock().is_ok_and(|g| g.is_some())
    }

    /// Give it back when it was not used for `idle`. Returns whether it was released.
    pub fn release_idle(&self, idle: Duration) -> bool {
        let mut g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if g.as_ref().is_some_and(|(_, used)| used.elapsed() >= idle) {
            *g = None;
            return true;
        }
        false
    }

    /// Give it back now (memory pressure).
    pub fn release(&self) -> bool {
        let mut g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.take().is_some()
    }
}

/// The encoder of this process.
pub fn shared() -> &'static Slot {
    static SLOT: OnceLock<Slot> = OnceLock::new();
    SLOT.get_or_init(Slot::default)
}

/// A counter that holds the encoder for the time of one recall.
pub struct Counter(pub Arc<Cl100k>);

impl Tokens for Counter {
    fn count(&self, text: &str) -> usize {
        self.0.count(text)
    }
}

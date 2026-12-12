//! Time source. Everything that stores a time takes it from a [`Clock`], so tests can step
//! through days, DST nights and clock jumps (03 §1.2, D-013).

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

/// A source of the current time in UTC milliseconds.
pub trait Clock: Send + Sync {
    /// Milliseconds since the epoch.
    fn now_ms(&self) -> i64;
}

/// The system clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        jiff::Timestamp::now().as_millisecond()
    }
}

/// A clock for tests: returns a set value, optionally advancing on every read.
#[derive(Debug, Clone)]
pub struct TestClock {
    now: Arc<AtomicI64>,
    step: i64,
}

impl TestClock {
    /// Start at `ms`, advancing by `step` ms after each read.
    #[must_use]
    pub fn new(ms: i64, step: i64) -> Self {
        Self {
            now: Arc::new(AtomicI64::new(ms)),
            step,
        }
    }
    /// Jump to `ms` (may go backwards, to test clock skew).
    pub fn set(&self, ms: i64) {
        self.now.store(ms, Ordering::SeqCst);
    }
    /// Move by `ms`.
    pub fn advance(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now_ms(&self) -> i64 {
        self.now.fetch_add(self.step, Ordering::SeqCst)
    }
}

/// Shared clock handle.
pub type ClockRef = Arc<dyn Clock>;

/// RFC 3339 UTC with milliseconds for display and logs.
#[must_use]
pub fn rfc3339_ms(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(|_| ms.to_string(), |t| format!("{t:.3}"))
}

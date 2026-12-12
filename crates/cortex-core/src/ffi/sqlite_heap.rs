//! The heap counters of `SQLite` for [`super`] (`db.rs`).

/// Heap of `SQLite` in this process: bytes in use and the highest value since the start.
#[allow(
    unsafe_code,
    reason = "two C calls of SQLite without arguments that only read its counters"
)]
pub fn sqlite_heap() -> (u64, u64) {
    // SAFETY: both functions take no pointers and are safe to call from any thread at any time.
    let (used, peak) = unsafe {
        (
            rusqlite::ffi::sqlite3_memory_used(),
            rusqlite::ffi::sqlite3_memory_highwater(0),
        )
    };
    (
        u64::try_from(used).unwrap_or(0),
        u64::try_from(peak).unwrap_or(0),
    )
}

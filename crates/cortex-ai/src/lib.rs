//! Provider abstraction for API, local and no-AI modes, with the budget guard.
//!
//! Phase 0 scaffold; the contents follow `spec/10_phasen.md`.

/// Crate version, as built.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert_ne!(super::VERSION, "");
    }
}

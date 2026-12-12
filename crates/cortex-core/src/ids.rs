//! Public ids `<prefix>_<ULID>` (03 §2.1): uppercase Crockford base32, monotonic within a
//! millisecond. The time part is the moment of creation in CORTEX, never the content date.

use std::sync::Mutex;
use ulid::Generator;

static GEN: Mutex<Option<Generator>> = Mutex::new(None);

/// A new id with the given prefix (`rec`, `led`, `conv`, …).
#[must_use]
pub fn new_id(prefix: &str) -> String {
    let mut g = GEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let gen = g.get_or_insert_with(Generator::new);
    // Overflow within one millisecond (2^80 ids) cannot happen in practice; fall back to a fresh ULID.
    let u = gen.generate().unwrap_or_else(|_| ulid::Ulid::generate());
    format!("{prefix}_{u}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_and_order() {
        let a = new_id("rec");
        let b = new_id("rec");
        assert_eq!(a.len(), 30);
        assert!(a < b, "monotonic");
        assert_eq!(new_id("conv").len(), 31);
        assert!(a[4..]
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
    }
}

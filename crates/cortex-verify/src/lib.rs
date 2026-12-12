//! Standalone checker for CORTEX proof packages. Needs nothing from CORTEX: no database, no
//! network unless asked (`--online`). Implements ledger v2 hashing (spec/06 §1), the RFC 9162
//! Merkle tree (§2.4), RFC 3161 and `OpenTimestamps` checks (§4) and the proof package (§5).
//! `cortex-core` uses the same functions for sealing, so writer and checker cannot drift apart.

pub mod envelope;
pub mod hash;
pub mod merkle;
pub mod ots;
pub mod proof;
pub mod tsa;
pub mod v1;
pub mod witness;

/// Crate version, as built.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `verify.py` placed into every proof package (06 §5.4).
pub const VERIFY_PY: &str = include_str!("../assets/verify.py");
/// `README.txt` placed into every proof package (06 §5.4).
pub const README_TXT: &str = include_str!("../assets/README.txt");

//! Errors of the core. Codes follow 03 §1.3 (trigger prefixes) and 07 §0.2 (door codes).

use thiserror::Error;

/// Core error.
#[derive(Debug, Error)]
pub enum Error {
    /// SQLite / `SQLCipher` error.
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    /// The key does not open the database (`E_DB_KEY`).
    #[error("E_DB_KEY: the key does not open this record")]
    DbKey,
    /// A migration that was already applied has changed (`E_MIGRATION_TAMPERED`).
    #[error("E_MIGRATION_TAMPERED: migration {0} changed after it was applied")]
    MigrationTampered(u32),
    /// The database is newer than this program.
    #[error("E_SCHEMA_NEWER: the record was written by a newer CORTEX (schema {0})")]
    SchemaNewer(u32),
    /// `quick_check` failed.
    #[error("E_DB_DAMAGED: the database needs repair ({0})")]
    Damaged(String),
    /// File system problem.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// The home folder is unsafe or belongs to the v1 prototype.
    #[error("{0}")]
    Home(String),
    /// The record is locked in strict mode: only an unlock gives the master key back (06 §6).
    #[error("CORTEX_LOCKED: the record is locked")]
    Locked,
    /// Keychain problem.
    #[error("keychain: {0}")]
    Keychain(String),
    /// Ledger rule violated.
    #[error("ledger: {0}")]
    Ledger(#[from] crate::ledger::LedgerError),
    /// Invalid input.
    #[error("invalid: {0}")]
    Invalid(String),
    /// Not found.
    #[error("not found: {0}")]
    NotFound(String),
    /// The change lets more AI agents read entries: only the person, with Touch ID in the app
    /// (spec 23, D-072), may make it.
    #[error("needs confirmation: {0}")]
    NeedsConfirmation(String),
    /// JSON.
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

/// Result alias.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// The trigger code at the start of a SQLite constraint message, if any.
    #[must_use]
    pub fn trigger_code(&self) -> Option<String> {
        let Self::Db(rusqlite::Error::SqliteFailure(_, Some(msg))) = self else {
            return None;
        };
        msg.split(':')
            .next()
            .filter(|c| c.starts_with("CORTEX_"))
            .map(str::to_string)
    }
}

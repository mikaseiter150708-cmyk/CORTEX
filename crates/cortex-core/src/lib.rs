//! The record: database, ledger, import, search, memory and recall (spec 03–06).
//!
//! Phase 1 contents: the record folder and keys, the `SQLCipher` database with migrations, the
//! ledger with daily blocks, verification, public time stamps and proof export, the job queue,
//! redaction, the Claude Code importer and full-text search.

pub mod activity;
pub mod alive;
pub mod alive_demo;
pub mod anatomy;
pub mod answers;
pub mod backup;
pub mod cache;
pub mod camera;
pub mod canvas;
pub mod certificate;
pub mod chunks;
pub mod classify;
pub mod clock;
pub mod codeswarm;
pub mod collections;
pub mod council;
pub mod db;
pub mod derive;
pub mod directions;
pub mod directions_view;
pub mod discover;
pub mod downloads;
pub mod echo;
pub mod embed;
pub mod error;
pub mod eval_builtin;
pub mod exclude;
pub mod facts;
pub mod folders;
pub mod forget;
pub mod hub;
pub mod ids;
pub mod inbox;
pub mod ingest;
pub mod jobs;
pub mod keys;
pub mod labviews;
pub mod launcher;
pub mod learn;
pub mod ledger;
pub mod ledger_view;
pub mod lessons;
pub mod live;
pub mod llm;
pub mod lock;
pub mod memory_view;
pub mod models;
pub mod not_mine;
pub mod notebooks;
pub mod notes;
pub mod outline;
#[cfg(debug_assertions)]
pub mod p6b_demo;
pub mod paths;
pub mod plugins;
pub mod prefs;
pub mod preserve;
pub mod proof_export;
pub mod pulse;
pub mod pulse_hero;
pub mod range;
pub mod range_detect;
pub mod reader;
pub mod recall;
pub mod record;
pub mod redact;
pub mod research;
pub mod schemas;
pub mod search;
pub mod selection;
pub mod spaces_view;
pub mod stamp;
pub mod studio;
pub mod superset;
pub mod tables;
pub mod v1_bridge;
pub mod verify;
pub mod viz;
pub mod witness;

pub use error::{Error, Result};

/// Crate version, as built.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

use clock::Clock;
use std::path::Path;

/// An opened record.
pub struct Record {
    /// The folder.
    pub home: paths::Home,
    /// Start-up checks.
    pub report: paths::HomeReport,
    /// The database.
    pub db: db::Db,
    /// Where the plain master key lives (the lock needs it to wrap the key, 06 §6).
    pub keys: keys::KeySource,
}

impl std::fmt::Debug for Record {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Record")
            .field("home", &self.home.root())
            .finish_non_exhaustive()
    }
}

impl Record {
    /// Prepare the folder, load the key, open and migrate the database, write the genesis entry
    /// on first start and seal days left open.
    pub fn open(home: Option<&Path>, source: &keys::KeySource, clock: &dyn Clock) -> Result<Self> {
        Self::open_bridged(home, source, clock, None)
    }

    /// Like [`Record::open`]; on first start the genesis carries the v1 head lines (06 §3.5).
    pub fn open_bridged(
        home: Option<&Path>,
        source: &keys::KeySource,
        clock: &dyn Clock,
        bridge: Option<&[(&str, String)]>,
    ) -> Result<Self> {
        let home = paths::Home::resolve(home)?;
        let report = home.prepare()?;
        let mk = zeroize::Zeroizing::new(keys::master_key(&home, source)?);
        Self::open_prepared(home, report, &mk, source, clock, bridge)
    }

    /// Opens a record with a master key given back by the lock (strict mode, 06 §6: the plain key
    /// is not stored, the unlock hands it over).
    pub fn open_with_key(
        home: &Path,
        mk: &[u8; 32],
        source: &keys::KeySource,
        clock: &dyn Clock,
    ) -> Result<Self> {
        let home = paths::Home::resolve(Some(home))?;
        let report = home.prepare()?;
        Self::open_prepared(home, report, mk, source, clock, None)
    }

    fn open_prepared(
        home: paths::Home,
        report: paths::HomeReport,
        mk: &[u8; 32],
        source: &keys::KeySource,
        clock: &dyn Clock,
        bridge: Option<&[(&str, String)]>,
    ) -> Result<Self> {
        let db = db::Db::open(&home.db(), &keys::db_key(mk, keys::DB_EPOCH))?;
        {
            let mut w = db.writer();
            let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let device =
                if let Some(serde_json::Value::String(s)) = db::get_setting(&tx, "device.id")? {
                    s
                } else {
                    {
                        let d = ids::new_id("dev");
                        db::set_setting(
                            &tx,
                            "device.id",
                            &serde_json::Value::String(d.clone()),
                            clock.now_ms(),
                        )?;
                        d
                    }
                };
            let ledger = ledger::Ledger::load(&tx, clock)?;
            ledger.ensure_genesis(&tx, &device, bridge)?;
            ledger.seal_due(&tx)?;
            tx.commit()?;
        }
        Ok(Self {
            home,
            report,
            db,
            keys: source.clone(),
        })
    }
}

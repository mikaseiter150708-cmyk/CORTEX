//! A small invented record for the tests of the Spaces and Directions views: a temporary database,
//! a fixed clock, and conversations stored the way an importer stores them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    dead_code,
    reason = "test helpers, not every test file uses each of them"
)]

use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::Db;
use cortex_core::ids::new_id;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::ledger::Ledger;
use cortex_core::record;
use rusqlite::{params, Connection};
use std::cell::Cell;

/// Thursday 3 December 2026, 09:00 UTC.
pub const T0: i64 = 1_796_288_400_000;

pub struct World {
    _dir: tempfile::TempDir,
    pub db: Db,
    pub clock: TestClock,
    n: Cell<u32>,
}

pub fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
    }
    World {
        _dir: dir,
        db,
        clock,
        n: Cell::new(0),
    }
}

impl World {
    /// Store messages of an invented conversation; returns the conversation and its record ids.
    pub fn add(
        &self,
        ext: &str,
        path: Option<&str>,
        msgs: &[(&str, &str)],
    ) -> (String, Vec<String>) {
        let messages: Vec<NormMessage> = msgs
            .iter()
            .map(|(speaker, text)| {
                let n = self.n.get() + 1;
                self.n.set(n);
                NormMessage {
                    external_id: format!("{ext}-m{n}"),
                    speaker: (*speaker).to_string(),
                    author: if *speaker == "user" {
                        "human"
                    } else {
                        "machine"
                    }
                    .to_string(),
                    claimed_at_ms: Some(T0 - 3_600_000 + i64::from(n) * 1_000),
                    text: (*text).to_string(),
                    ..NormMessage::default()
                }
            })
            .collect();
        let conv = NormConversation {
            external_id: ext.to_string(),
            title: Some(format!("Conversation {ext}")),
            project_path: path.map(str::to_string),
            ..NormConversation::default()
        };
        let mut w = self.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &self.clock).unwrap();
        let src = record::ensure_source(
            &tx,
            "claude_code",
            "claude_code",
            Some("claude_code"),
            self.clock.now_ms(),
        )
        .unwrap();
        let st = ingest::store_batch(
            &tx,
            &ledger,
            &src,
            "claude_code",
            "claude_code",
            &conv,
            &messages,
            Capture::Import,
        )
        .unwrap();
        assert_eq!(st.ids.len(), msgs.len(), "every message is a new record");
        let id: String = tx
            .query_row(
                "SELECT id FROM conversations WHERE external_id = ?1",
                [ext],
                |r| r.get(0),
            )
            .unwrap();
        tx.commit().unwrap();
        (id, st.ids)
    }

    /// Run `f` in one write transaction with the ledger, as the service does.
    pub fn write<T>(&self, f: impl FnOnce(&Connection, &Ledger<'_>) -> T) -> T {
        let mut w = self.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &self.clock).unwrap();
        let out = f(&tx, &ledger);
        tx.commit().unwrap();
        out
    }

    pub fn one<T: rusqlite::types::FromSql>(&self, sql: &str) -> T {
        self.db
            .reader()
            .unwrap()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }

    pub fn seq_of(&self, record: &str) -> i64 {
        self.db
            .reader()
            .unwrap()
            .query_row(
                "SELECT ledger_seq FROM records WHERE id = ?1",
                [record],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// A direction as the detection step would store it, with one provenance row.
    pub fn direction(
        &self,
        statement: &str,
        kind: &str,
        record: &str,
        quote: Option<(i64, i64)>,
        space: Option<&str>,
        project: Option<&str>,
    ) -> String {
        let id = new_id("dir");
        let seq = self.seq_of(record);
        let w = self.db.writer();
        w.execute(
            "INSERT INTO directions(id, statement, kind, space_id, project_id, first_seq, first_record_id, status, \
                                    created_at, updated_at, created_by, author, confidence) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'open', ?8, ?8, 'ai', 'human', 0.9)",
            params![id, statement, kind, space, project, seq, record, T0],
        )
        .unwrap();
        w.execute(
            "INSERT INTO provenance(object_type, object_id, record_id, quote_start, quote_end, created_at) \
             VALUES ('direction', ?1, ?2, ?3, ?4, ?5)",
            params![id, record, quote.map(|q| q.0), quote.map(|q| q.1), T0],
        )
        .unwrap();
        id
    }

    /// A dead end as the detection step would store it.
    pub fn dead_end(
        &self,
        statement: &str,
        reason: &str,
        record: &str,
        direction: Option<&str>,
        project: Option<&str>,
    ) -> String {
        let id = new_id("dead");
        let seq = self.seq_of(record);
        let w = self.db.writer();
        w.execute(
            "INSERT INTO dead_ends(id, statement, reason, direction_id, project_id, first_seq, created_at, updated_at, \
                                   created_by, kind, confidence) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, 'ai', 'failed_attempt', 0.9)",
            params![id, statement, reason, direction, project, seq, T0],
        )
        .unwrap();
        w.execute(
            "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('dead_end', ?1, ?2, ?3)",
            params![id, record, T0],
        )
        .unwrap();
        id
    }

    pub fn project(&self, name: &str) -> String {
        let id = new_id("prj");
        self.db
            .writer()
            .execute(
                "INSERT INTO projects(id, name, slug, created_by, created_at) VALUES (?1, ?2, lower(?2), 'ai', ?3)",
                params![id, name, T0],
            )
            .unwrap();
        id
    }
}

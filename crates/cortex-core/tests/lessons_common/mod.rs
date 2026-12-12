//! Shared by the lessons tests: a temporary record, invented conversations written through the
//! import pipeline, the two jobs, and readers for what they left behind.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::missing_panics_doc,
    reason = "test helpers, not every test file uses every one"
)]

use cortex_core::clock::{Clock as _, TestClock};
use cortex_core::db::{set_setting, Db};
use cortex_core::embed::FakeEmbedder;
use cortex_core::ids::new_id;
use cortex_core::ingest::chunk::Tokens;
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::jobs;
use cortex_core::ledger::Ledger;
use cortex_core::lessons::{self, Ai, Deps};
use cortex_core::llm::budget::{Account, Billing};
use cortex_core::llm::call::{Jitter, Sleeper};
use cortex_core::llm::pricing::Price;
use cortex_core::llm::{FakeProvider, Route};
use cortex_core::record::ensure_source;
use cortex_core::verify;
use rusqlite::types::ValueRef;
use rusqlite::{params, Connection, ToSql};
use serde_json::{json, Map, Value};
use std::sync::Mutex;

/// 2026-12-01 10:00 Zurich.
pub const T0: i64 = 1_796_115_600_000;
pub const HOUR: i64 = 3_600_000;
pub const DAY: i64 = 86_400_000;

/// One record of an invented conversation: who (`user`, `assistant`, `out`, `err`, `tool:<Name>`)
/// and what.
pub type Row = (&'static str, &'static str);

/// One token per word.
pub struct Words;
impl Tokens for Words {
    fn count(&self, text: &str) -> usize {
        text.split_whitespace().count()
    }
}

#[derive(Default)]
pub struct Naps(Mutex<Vec<u64>>);
impl Sleeper for Naps {
    fn sleep_ms(&self, ms: u64) {
        self.0.lock().unwrap().push(ms);
    }
}

pub struct Half;
impl Jitter for Half {
    fn unit(&self) -> f64 {
        0.5
    }
}

pub struct Env {
    _dir: tempfile::TempDir,
    pub db: Db,
    pub clock: TestClock,
    pub naps: Naps,
}

/// An empty record with a genesis entry.
pub fn bare() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    // the record begins forty days before T0; conversations move the clock forward
    let clock = TestClock::new(T0 - 40 * DAY, 10);
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
    }
    Env {
        _dir: dir,
        db,
        clock,
        naps: Naps::default(),
    }
}

/// $10 per million in, $50 per million out.
pub fn remote() -> FakeProvider {
    FakeProvider::remote("anthropic", "test-model")
        .with_price(Price::per_million(10.0, 50.0, None, None))
}

fn cell(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => json!(hex(b)),
    }
}

fn hex(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

/// A recall that handed these lessons to the AI of a conversation.
pub fn recall_in(conn: &Connection, conv_key: &str, at: i64, lessons: &[&str]) -> String {
    let id = new_id("rcl");
    conn.execute(
        "INSERT INTO recall_log(id, client, channel, tool, latency_ms, created_at, conv_key) \
         VALUES (?1, 'claude-code', 'hook', 'hook:UserPromptSubmit', 12, ?2, ?3)",
        params![id, at, conv_key],
    )
    .unwrap();
    for (rank, lesson) in lessons.iter().enumerate() {
        conn.execute(
            "INSERT INTO recall_items(recall_id, rank, object_type, object_id, section, score, tokens) \
             VALUES (?1, ?2, 'lesson', ?3, 'LESSONS', 0.9, 30)",
            params![id, i64::try_from(rank).unwrap(), lesson],
        )
        .unwrap();
    }
    id
}

impl Env {
    pub fn now(&self) -> i64 {
        self.clock.now_ms()
    }

    /// Store an invented conversation through the import pipeline. The clock only moves forward: a
    /// conversation starts at `start`, or now if that is already past. `live`: captured while it
    /// happened (one message per second, sealed at once, `verified`); else an import (one message
    /// per minute, sealed afterwards). Either way the clock ends 15 minutes after the last message,
    /// so the conversation is at rest.
    pub fn talk(
        &self,
        name: &str,
        cwd: Option<&str>,
        start: i64,
        rows: &[Row],
        live: bool,
    ) -> String {
        let owned: Vec<(String, String)> = rows
            .iter()
            .map(|(a, b)| ((*a).into(), (*b).into()))
            .collect();
        let start = start.max(self.now());
        let step = if live { 1_000 } else { 60_000 };
        let end = start + i64::try_from(rows.len()).unwrap() * step;
        self.clock.set(if live { start } else { end + 15 * 60_000 });
        let id = self.talk_at(
            name,
            cwd,
            &owned,
            &|i| start + i64::try_from(i).unwrap() * step,
            live,
        );
        self.clock.set(self.now().max(end + 15 * 60_000));
        id
    }

    /// More messages of a conversation that exists (an import; `from` = how many it already has).
    pub fn more(&self, name: &str, cwd: Option<&str>, from: usize, rows: &[Row]) -> String {
        let owned: Vec<(String, String)> = rows
            .iter()
            .map(|(a, b)| ((*a).into(), (*b).into()))
            .collect();
        let start = self.now();
        let end = start + i64::try_from(rows.len()).unwrap() * 60_000;
        self.clock.set(end + 15 * 60_000);
        self.store(
            name,
            cwd,
            from,
            &owned,
            &|i| start + i64::try_from(i).unwrap() * 60_000,
            false,
        )
    }

    /// The same with owned rows and a time per row.
    pub fn talk_at(
        &self,
        name: &str,
        cwd: Option<&str>,
        rows: &[(String, String)],
        at: &dyn Fn(usize) -> i64,
        live: bool,
    ) -> String {
        self.store(name, cwd, 0, rows, at, live)
    }

    fn store(
        &self,
        name: &str,
        cwd: Option<&str>,
        from: usize,
        rows: &[(String, String)],
        at: &dyn Fn(usize) -> i64,
        live: bool,
    ) -> String {
        let messages: Vec<NormMessage> = rows
            .iter()
            .enumerate()
            .map(|(i, (who, text))| {
                let (speaker, author, tool, kind, text) = match who.as_str() {
                    "user" => ("user", "human", None, None, text.clone()),
                    "assistant" => (
                        "assistant",
                        "machine",
                        Some("claude-test-1".to_string()),
                        None,
                        text.clone(),
                    ),
                    "out" => (
                        "machine",
                        "machine",
                        Some("tool_result".to_string()),
                        Some("log"),
                        text.clone(),
                    ),
                    "err" => (
                        "machine",
                        "machine",
                        Some("tool_result".to_string()),
                        Some("error"),
                        text.clone(),
                    ),
                    "other" => ("other", "quoted", None, None, text.clone()),
                    call => {
                        let tool = call.strip_prefix("tool:").expect("a known speaker");
                        (
                            "machine",
                            "machine",
                            Some(tool.to_string()),
                            Some("log"),
                            format!("{tool}: {text}"),
                        )
                    }
                };
                NormMessage {
                    external_id: format!("{name}-{:03}", from + i),
                    speaker: speaker.into(),
                    author: author.into(),
                    display_name: tool.clone(),
                    claimed_at_ms: Some(at(i)),
                    text,
                    kind_hint: kind.map(str::to_string),
                    meta: if who.starts_with("tool:") {
                        json!({"tool": tool})
                    } else {
                        json!({})
                    },
                    ..NormMessage::default()
                }
            })
            .collect();
        let conv = NormConversation {
            external_id: name.to_string(),
            title: Some(name.to_string()),
            project_path: cwd.map(str::to_string),
            meta: json!({}),
            ..NormConversation::default()
        };
        let mut w = self.db.writer();
        let source = ensure_source(
            &w,
            "claude_code",
            "Claude Code",
            Some("/Users/lena/.claude/projects"),
            T0,
        )
        .unwrap();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &self.clock).unwrap();
        let capture = if live { Capture::Live } else { Capture::Import };
        let stats = store_batch(
            &tx,
            &ledger,
            &source,
            "claude_code",
            "claude_code",
            &conv,
            &messages,
            capture,
        )
        .unwrap();
        assert_eq!(
            usize::try_from(stats.new).unwrap(),
            rows.len(),
            "every row is stored"
        );
        let id: String = tx
            .query_row(
                "SELECT conversation_id FROM records WHERE id = ?1",
                [&stats.ids[0]],
                |r| r.get(0),
            )
            .unwrap();
        tx.commit().unwrap();
        id
    }

    /// Put a conversation and its records into a space with this `ai_access` (made if missing).
    pub fn open_space(&self, conv: &str, name: &str, access: &str) -> String {
        let w = self.db.writer();
        let found: Option<String> = w
            .query_row("SELECT id FROM spaces WHERE name = ?1", [name], |r| {
                r.get(0)
            })
            .ok();
        let id = found.unwrap_or_else(|| {
            let id = new_id("spc");
            w.execute(
                "INSERT INTO spaces(id, name, slug, color, ai_access, sealed, created_by, created_at) \
                 VALUES (?1, ?2, lower(?2), '#AABBCC', ?3, 0, 'test', ?4)",
                params![id, name, access, T0],
            )
            .unwrap();
            id
        });
        w.execute(
            "UPDATE conversations SET space_id = ?2 WHERE id = ?1",
            params![conv, id],
        )
        .unwrap();
        w.execute(
            "UPDATE records SET space_id = ?2 WHERE conversation_id = ?1",
            params![conv, id],
        )
        .unwrap();
        id
    }

    /// Every record as it is sealed: id, text, hash, seal, flags — and the number of ledger entries.
    pub fn originals(&self) -> Vec<Value> {
        let mut rows = self.rows(
            "SELECT id, text, hex(hash), ledger_seq, is_current, hidden, speaker, created_at FROM records ORDER BY num",
        );
        rows.push(json!(self.num("SELECT count(*) FROM ledger_entries", &[])));
        rows
    }

    pub fn verify_ok(&self) {
        let w = self.db.writer();
        let l = Ledger::load(&w, &self.clock).unwrap();
        assert_eq!(verify::verify(&w, &l, true).unwrap().result(), "ok");
    }

    pub fn set(&self, key: &str, value: &Value) {
        set_setting(&self.db.writer(), key, value, T0).unwrap();
    }

    /// API mode with an account for the scripted remote provider ($100 a month).
    pub fn api(&self) -> (FakeProvider, Account) {
        self.set("memory.mode", &json!("api"));
        let w = self.db.writer();
        let account = match Account::for_provider(&w, "anthropic").unwrap() {
            Some(a) => a,
            None => Account::create(&w, "anthropic", Billing::Metered, Some(100.0), T0).unwrap(),
        };
        (remote(), account)
    }

    pub fn ai<'a>(&'a self, provider: &'a FakeProvider) -> Ai<'a> {
        Ai {
            route: Route {
                provider,
                escalate: None,
                local_available: false,
            },
            sleeper: &self.naps,
            jitter: &Half,
            tz: jiff::tz::TimeZone::get("Europe/Zurich").unwrap(),
        }
    }

    #[allow(
        clippy::unused_self,
        reason = "reads like the other helpers of a test record"
    )]
    pub fn deps<'a>(&self, ai: Option<&'a Ai<'a>>, embedder: Option<&'a FakeEmbedder>) -> Deps<'a> {
        Deps {
            tokens: &Words,
            ai,
            embedder: embedder.map(|e| e as &dyn cortex_core::embed::Embedder),
        }
    }

    /// Queue and claim a job.
    pub fn queue(&self, kind: &str, payload: &Value) -> String {
        let w = self.db.writer();
        let now = self.now();
        // nothing else waits in these tests: the claimed job is the one just queued
        let id = jobs::enqueue(&w, kind, payload, lessons::PRIORITY, None, now).unwrap();
        let claimed = jobs::claim(&w, "test", now).unwrap().unwrap();
        assert_eq!(claimed.id, id);
        id
    }

    pub fn detect(&self, deps: &Deps<'_>, payload: &Value) -> Value {
        let job = self.queue("detect_lessons", payload);
        lessons::run_detect_job(&self.db, &self.clock, &job, deps).unwrap()
    }

    pub fn merge(&self, deps: &Deps<'_>) -> Value {
        let job = self.queue("merge_lessons", &json!({}));
        lessons::run_merge_job(&self.db, &self.clock, &job, deps).unwrap()
    }

    /// Detect over everything that is due, then merge.
    pub fn both(&self, deps: &Deps<'_>) -> (Value, Value) {
        let d = self.detect(deps, &json!({}));
        (d, self.merge(deps))
    }

    /// Rows of a query, each as a JSON array.
    pub fn rows(&self, sql: &str) -> Vec<Value> {
        let w = self.db.writer();
        let mut st = w.prepare(sql).unwrap();
        let n = st.column_count();
        let rows = st
            .query_map([], |r| {
                Ok(Value::Array(
                    (0..n).map(|i| cell(r.get_ref(i).unwrap())).collect(),
                ))
            })
            .unwrap();
        rows.map(Result::unwrap).collect()
    }

    /// Rows of a table query, each as a JSON object by column name.
    pub fn objects(&self, sql: &str, args: &[&dyn ToSql]) -> Vec<Value> {
        let w = self.db.writer();
        let mut st = w.prepare(sql).unwrap();
        let names: Vec<String> = st.column_names().map(str::to_string).collect();
        let rows = st
            .query_map(args, |r| {
                let mut m = Map::new();
                for (i, name) in names.iter().enumerate() {
                    m.insert(name.clone(), cell(r.get_ref(i).unwrap()));
                }
                Ok(Value::Object(m))
            })
            .unwrap();
        rows.map(Result::unwrap).collect()
    }

    pub fn num(&self, sql: &str, args: &[&dyn ToSql]) -> i64 {
        self.db.writer().query_row(sql, args, |r| r.get(0)).unwrap()
    }

    pub fn text(&self, sql: &str, args: &[&dyn ToSql]) -> String {
        self.db.writer().query_row(sql, args, |r| r.get(0)).unwrap()
    }

    pub fn exec(&self, sql: &str, args: impl rusqlite::Params) {
        self.db.writer().execute(sql, args).unwrap();
    }

    /// All lessons, oldest first.
    pub fn lesson_rows(&self) -> Vec<Value> {
        self.objects("SELECT * FROM lessons ORDER BY created_at, id", &[])
    }

    /// One run row.
    pub fn run(&self, id: &str) -> Value {
        self.objects("SELECT * FROM derivation_runs WHERE id = ?1", &[&id])
            .pop()
            .expect("the run exists")
    }

    /// The evidence of a lesson, read back from the records: (speaker, the quoted words), in the
    /// order of the conversation.
    pub fn evidence(&self, lesson_id: &str) -> Vec<(String, String)> {
        let w = self.db.writer();
        let mut st = w
            .prepare(
                "SELECT r.speaker, substr(r.text, p.quote_start + 1, p.quote_end - p.quote_start) \
                   FROM provenance p JOIN records r ON r.id = p.record_id \
                  WHERE p.object_type = 'lesson' AND p.object_id = ?1 \
                  ORDER BY r.created_at, r.num, p.quote_start",
            )
            .unwrap();
        let rows = st
            .query_map([lesson_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        rows.map(Result::unwrap).collect()
    }
}

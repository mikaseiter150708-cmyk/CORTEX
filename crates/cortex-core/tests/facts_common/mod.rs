//! Shared by the facts tests: a temporary record that starts at a chosen day, invented conversations
//! written through the import pipeline, the three jobs, and readers for what they left behind.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    reason = "test helpers, not every test file uses every one"
)]

use cortex_core::clock::{Clock as _, TestClock};
use cortex_core::db::{set_setting, Db};
use cortex_core::facts::{self, Deps};
use cortex_core::ids::new_id;
use cortex_core::ingest::chunk::Tokens;
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::jobs;
use cortex_core::ledger::Ledger;
use cortex_core::lessons::Ai;
use cortex_core::llm::budget::{Account, Billing};
use cortex_core::llm::call::{Jitter, Sleeper};
use cortex_core::llm::pricing::Price;
use cortex_core::llm::{FakeProvider, Route};
use cortex_core::record::ensure_source;
use cortex_core::verify;
use rusqlite::types::ValueRef;
use rusqlite::{params, ToSql};
use serde_json::{json, Map, Value};
use std::sync::Mutex;

pub const HOUR: i64 = 3_600_000;
pub const DAY: i64 = 86_400_000;

/// Milliseconds of an RFC 3339 instant or of a day (`2026-11-28`, UTC midnight).
pub fn ms(t: &str) -> i64 {
    facts::parse_date(t).unwrap()
}

/// One record of an invented conversation: who (`user`, `assistant`, `out`, `other`) and what.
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

/// An empty record whose first entry is sealed on `start` (a day or an instant).
pub fn bare_at(start: &str) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(ms(start), 10);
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

/// An empty record that begins on 2026-11-01.
pub fn bare() -> Env {
    bare_at("2026-11-01")
}

fn cell(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => json!(hex::encode(b)),
    }
}

impl Env {
    pub fn now(&self) -> i64 {
        self.clock.now_ms()
    }

    /// Store an invented conversation through the import pipeline. It starts at `start` (a day or an
    /// instant; the clock only moves forward). `live`: captured while it happened (one message per
    /// second, sealed at once); else an import (one message per minute, sealed afterwards). The clock
    /// ends 15 minutes after the last message, so the conversation is at rest.
    pub fn talk(
        &self,
        name: &str,
        cwd: Option<&str>,
        start: &str,
        rows: &[Row],
        live: bool,
    ) -> String {
        let owned: Vec<(String, String)> = rows
            .iter()
            .map(|(a, b)| ((*a).into(), (*b).into()))
            .collect();
        let start = ms(start).max(self.now());
        let step = if live { 1_000 } else { 60_000 };
        let times: Vec<i64> = (0..rows.len())
            .map(|i| start + i64::try_from(i).unwrap() * step)
            .collect();
        self.talk_at(name, cwd, 0, &owned, &times, live)
    }

    /// More messages of a conversation that exists (`from` = how many it already has).
    pub fn more(&self, name: &str, cwd: Option<&str>, from: usize, rows: &[Row]) -> String {
        let owned: Vec<(String, String)> = rows
            .iter()
            .map(|(a, b)| ((*a).into(), (*b).into()))
            .collect();
        let start = self.now();
        let times: Vec<i64> = (0..rows.len())
            .map(|i| start + i64::try_from(i).unwrap() * 60_000)
            .collect();
        self.talk_at(name, cwd, from, &owned, &times, false)
    }

    /// The same with owned rows and a time per row.
    pub fn talk_at(
        &self,
        name: &str,
        cwd: Option<&str>,
        from: usize,
        rows: &[(String, String)],
        times: &[i64],
        live: bool,
    ) -> String {
        let end = times.iter().copied().max().unwrap_or_else(|| self.now());
        if live {
            self.clock
                .set(self.now().max(times.first().copied().unwrap_or(end)));
        } else {
            self.clock.set(self.now().max(end + 15 * 60_000));
        }
        let messages: Vec<NormMessage> = rows
            .iter()
            .enumerate()
            .map(|(i, (who, text))| {
                let (speaker, author, tool, kind) = match who.as_str() {
                    "user" => ("user", "human", None, None),
                    "assistant" => (
                        "assistant",
                        "machine",
                        Some("claude-test-1".to_string()),
                        None,
                    ),
                    "out" => (
                        "machine",
                        "machine",
                        Some("tool_result".to_string()),
                        Some("log"),
                    ),
                    "other" => ("other", "quoted", None, None),
                    unknown => panic!("unknown speaker {unknown}"),
                };
                NormMessage {
                    external_id: format!("{name}-{:03}", from + i),
                    speaker: speaker.into(),
                    author: author.into(),
                    display_name: tool,
                    claimed_at_ms: Some(times[i]),
                    text: text.clone(),
                    kind_hint: kind.map(str::to_string),
                    meta: json!({}),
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
        let id = {
            let mut w = self.db.writer();
            let source = ensure_source(
                &w,
                "claude_code",
                "Claude Code",
                Some("/Users/lena/.claude/projects"),
                self.now(),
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
        };
        self.clock.set(self.now().max(end + 15 * 60_000));
        id
    }

    /// The record ids of a conversation, in order.
    pub fn records(&self, conv: &str) -> Vec<String> {
        self.rows(&format!(
            "SELECT id FROM records WHERE conversation_id = '{conv}' ORDER BY created_at, num"
        ))
        .into_iter()
        .map(|r| r[0].as_str().unwrap().to_string())
        .collect()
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
                 VALUES (?1, ?2, lower(?2), '#AABBCC', ?3, 0, 'test', 0)",
                params![id, name, access],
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

    /// Every record as it is sealed — and the number of ledger entries.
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

    /// API mode with an account for the scripted remote provider ($100 a month; $10 per million in,
    /// $50 per million out).
    pub fn api(&self) -> (FakeProvider, Account) {
        let w = self.db.writer();
        set_setting(&w, "memory.mode", &json!("api"), 0).unwrap();
        let account = match Account::for_provider(&w, "anthropic").unwrap() {
            Some(a) => a,
            None => {
                Account::create(&w, "anthropic", Billing::Metered, Some(100.0), self.now()).unwrap()
            }
        };
        let provider = FakeProvider::remote("anthropic", "test-model")
            .with_price(Price::per_million(10.0, 50.0, None, None));
        (provider, account)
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

    /// Queue and claim a job.
    pub fn queue(&self, kind: &str, payload: &Value) -> String {
        let w = self.db.writer();
        let now = self.now();
        let id = jobs::enqueue(&w, kind, payload, facts::PRIORITY, None, now).unwrap();
        let claimed = jobs::claim(&w, "test", now).unwrap().unwrap();
        assert_eq!(claimed.id, id);
        id
    }

    pub fn extract(&self, deps: &Deps<'_>, payload: &Value) -> Value {
        let job = self.queue("extract_conv", payload);
        facts::run_extract_job(&self.db, &self.clock, &job, deps).unwrap()
    }

    pub fn resolve(&self, deps: &Deps<'_>) -> Value {
        let job = self.queue("resolve_entities", &json!({}));
        facts::run_resolve_job(&self.db, &self.clock, &job, deps).unwrap()
    }

    pub fn reconcile(&self, deps: &Deps<'_>) -> Value {
        let job = self.queue("reconcile_facts", &json!({}));
        facts::run_reconcile_job(&self.db, &self.clock, &job, deps).unwrap()
    }

    /// J2 over everything that is due, then J3, then J4.
    pub fn all(&self, deps: &Deps<'_>) -> (Value, Value, Value) {
        let a = self.extract(deps, &json!({}));
        let b = self.resolve(deps);
        (a, b, self.reconcile(deps))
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

    /// Rows of a query, each as a JSON object by column name.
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

    /// One run row.
    pub fn run(&self, id: &str) -> Value {
        self.objects("SELECT * FROM derivation_runs WHERE id = ?1", &[&id])
            .pop()
            .expect("the run exists")
    }

    /// Facts as `subject predicate [NOT ]object [status]`, in the order they were learned.
    pub fn facts(&self) -> Vec<String> {
        self.rows(
            "SELECT CASE WHEN e.is_self = 1 THEN 'user' ELSE e.name END, f.predicate, f.negated, f.object_text, f.status \
               FROM facts f JOIN entities e ON e.id = f.subject_entity_id ORDER BY f.recorded_at, f.created_at, f.id",
        )
        .into_iter()
        .map(|r| {
            format!(
                "{} {} {}{} [{}]",
                r[0].as_str().unwrap(),
                r[1].as_str().unwrap(),
                if r[2] == 1 { "NOT " } else { "" },
                r[3].as_str().unwrap(),
                r[4].as_str().unwrap()
            )
        })
        .collect()
    }

    /// The quoted words of an object's evidence, read back from the records: (speaker, words).
    pub fn evidence(&self, object_type: &str, object_id: &str) -> Vec<(String, String)> {
        let w = self.db.writer();
        let mut st = w
            .prepare(
                "SELECT r.speaker, coalesce(substr(r.text, p.quote_start + 1, p.quote_end - p.quote_start), '') \
                   FROM provenance p JOIN records r ON r.id = p.record_id \
                  WHERE p.object_type = ?1 AND p.object_id = ?2 ORDER BY r.created_at, r.num, p.quote_start",
            )
            .unwrap();
        let rows = st
            .query_map([object_type, object_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        rows.map(Result::unwrap).collect()
    }
}

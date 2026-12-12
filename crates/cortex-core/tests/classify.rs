//! 05 §4, step 5.1 "Classify": the job over stored records — the rules pass without any provider, space
//! by rule and by the centroid kNN over stored vectors, the keyword prior, thresholds and the one Inbox
//! card per conversation, the model pass through the call wrapper with a scripted provider, the example
//! of §4.7, what a person set, and the job states. (Rules, scores, softmax, prompt text and schema are
//! unit-tested in `classify::*`.)
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::many_single_char_names,
    clippy::type_complexity,
    reason = "tests"
)]

use cortex_core::chunks::chunk_pending;
use cortex_core::classify::space::{self, Centroids};
use cortex_core::classify::{
    self, classify_pending, prompt, ClassifyRun, ClassifyStats, ModelPass, Scope,
};
use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::{set_setting, Db};
use cortex_core::embed::{active_set, cosine, embed_pending, EmbedRun, FakeEmbedder};
use cortex_core::ids::new_id;
use cortex_core::ingest::chunk::Cl100k;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::jobs;
use cortex_core::ledger::Ledger;
use cortex_core::llm::budget::{Account, Billing};
use cortex_core::llm::call::{Jitter, Sleeper};
use cortex_core::llm::pricing::Price;
use cortex_core::llm::{self, FakeProvider, Route};
use cortex_core::record;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::cell::Cell;

/// Thursday 3 December 2026, 09:00 UTC.
const T0: i64 = 1_796_288_400_000;

struct NoSleep;
impl Sleeper for NoSleep {
    fn sleep_ms(&self, _ms: u64) {}
}

struct Half;
impl Jitter for Half {
    fn unit(&self) -> f64 {
        0.5
    }
}

struct World {
    _dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
    tok: Cl100k,
    n: Cell<u32>,
}

fn world() -> World {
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
        tok: Cl100k::new().unwrap(),
        n: Cell::new(0),
    }
}

impl World {
    /// Store messages of an invented conversation the way an importer does; returns the conversation.
    fn add(&self, kind: &str, ext: &str, path: Option<&str>, msgs: &[(&str, &str)]) -> String {
        let family = if kind == "pdf" { "files" } else { kind };
        let messages: Vec<NormMessage> = msgs
            .iter()
            .map(|(speaker, text)| {
                let n = self.n.get() + 1;
                self.n.set(n);
                NormMessage {
                    external_id: format!("{ext}-m{n}"),
                    speaker: (*speaker).to_string(),
                    author: if matches!(*speaker, "user" | "other") {
                        "human"
                    } else {
                        "machine"
                    }
                    .to_string(),
                    claimed_at_ms: Some(T0 - 3_600_000 + i64::from(n) * 1_000),
                    text: (*text).to_string(),
                    is_file: kind == "pdf",
                    ..NormMessage::default()
                }
            })
            .collect();
        let conv = NormConversation {
            external_id: ext.to_string(),
            project_path: path.map(str::to_string),
            ..NormConversation::default()
        };
        let mut w = self.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &self.clock).unwrap();
        let src = record::ensure_source(&tx, kind, kind, Some(kind), self.clock.now_ms()).unwrap();
        let st = ingest::store_batch(
            &tx,
            &ledger,
            &src,
            kind,
            family,
            &conv,
            &messages,
            Capture::Import,
        )
        .unwrap();
        assert_eq!(st.new, msgs.len() as u64, "every message is a new record");
        let id: String = tx
            .query_row(
                "SELECT id FROM conversations WHERE external_id = ?1",
                [ext],
                |r| r.get(0),
            )
            .unwrap();
        tx.commit().unwrap();
        id
    }

    fn space(&self, name: &str, description: Option<&str>, access: &str, sort: i64) -> String {
        let id = new_id("spc");
        self.db
            .writer()
            .execute(
                "INSERT INTO spaces(id, name, slug, color, ai_access, description, sort, created_by, created_at) \
                 VALUES (?1, ?2, lower(?2), '#3366AA', ?3, ?4, ?5, 'user', ?6)",
                params![id, name, access, description, sort, T0],
            )
            .unwrap();
        id
    }

    fn project(&self, name: &str, space: &str) -> String {
        let id = new_id("prj");
        self.db
            .writer()
            .execute(
                "INSERT INTO projects(id, name, slug, space_id, created_by, created_at) \
                 VALUES (?1, ?2, ?2, ?3, 'user', ?4)",
                params![id, name, space, T0],
            )
            .unwrap();
        id
    }

    /// The person puts a conversation into a space.
    fn person_sets_space(&self, conv: &str, space: &str) {
        let w = self.db.writer();
        w.execute(
            "UPDATE conversations SET space_id = ?2 WHERE id = ?1",
            [conv, space],
        )
        .unwrap();
        w.execute(
            "INSERT INTO human_overrides(object_type, object_id, field, value, created_at) \
             VALUES ('conversation', ?1, 'space', ?2, ?3)",
            params![conv, space, T0],
        )
        .unwrap();
    }

    fn mode(&self, mode: &str) {
        set_setting(&self.db.writer(), "memory.mode", &json!(mode), T0).unwrap();
    }

    fn embed(&self, fake: &FakeEmbedder) {
        {
            let w = self.db.writer();
            chunk_pending(&w, &self.tok, 10_000).unwrap();
        }
        let st =
            embed_pending(&self.db, &self.clock, &EmbedRun::new(Some(fake), &self.tok)).unwrap();
        assert!(st.provider_error.is_none() && st.blocked.is_none());
    }

    fn classify(&self, model: Option<&ModelPass<'_>>) -> ClassifyStats {
        classify_pending(&self.db, &self.clock, &ClassifyRun::new(&self.tok, model)).unwrap()
    }

    fn one<T: rusqlite::types::FromSql>(&self, sql: &str) -> T {
        self.db.writer().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn row(&self, text_start: &str) -> Row {
        row(&self.db.writer(), text_start)
    }
}

#[derive(Debug, Clone)]
struct Row {
    id: String,
    kind: Option<String>,
    kind_conf: Option<f64>,
    space: Option<String>,
    space_conf: Option<f64>,
    project: Option<String>,
    lang: Option<String>,
    importance: Option<f64>,
    kind_by: Option<String>,
    tokens: i64,
}

fn row(conn: &Connection, text_start: &str) -> Row {
    let found = conn.query_row(
        "SELECT id, kind, kind_conf, space_id, space_conf, project_id, lang, importance, \
                json_extract(meta, '$.kind_by'), token_count \
           FROM records WHERE substr(text, 1, length(?1)) = ?1 AND is_current = 1",
        [text_start],
        |r| {
            Ok(Row {
                id: r.get(0)?,
                kind: r.get(1)?,
                kind_conf: r.get(2)?,
                space: r.get(3)?,
                space_conf: r.get(4)?,
                project: r.get(5)?,
                lang: r.get(6)?,
                importance: r.get(7)?,
                kind_by: r.get(8)?,
                tokens: r.get(9)?,
            })
        },
    );
    assert!(
        found.is_ok(),
        "no single record starts with {text_start:?}: {:?}",
        found.as_ref().err()
    );
    found.unwrap()
}

/// `(value, confidence, created_by, is_current)` of a record's annotations for one field, oldest first.
fn annotations(
    conn: &Connection,
    record: &str,
    field: &str,
) -> Vec<(String, Option<f64>, String, bool)> {
    let mut st = conn
        .prepare(
            "SELECT value, confidence, created_by, is_current FROM record_annotations \
              WHERE record_id = ?1 AND field = ?2 ORDER BY created_at",
        )
        .unwrap();
    let rows = st
        .query_map([record, field], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn queue(conn: &Connection, record: &str) -> Option<(String, Option<String>)> {
    use rusqlite::OptionalExtension as _;
    conn.query_row(
        "SELECT state, reason FROM classify_queue WHERE record_id = ?1",
        [record],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .unwrap()
}

fn pass(provider: &FakeProvider) -> ModelPass<'_> {
    ModelPass {
        route: Route {
            provider,
            escalate: None,
            local_available: true,
        },
        sleeper: &NoSleep,
        jitter: &Half,
        tz: jiff::tz::TimeZone::get("Europe/Zurich").unwrap(),
    }
}

fn local() -> FakeProvider {
    FakeProvider::local("ollama", "llama-test")
}

fn remote() -> FakeProvider {
    FakeProvider::remote("anthropic", "light-test")
        .with_price(Price::per_million(1.0, 5.0, None, None))
}

#[allow(
    clippy::too_many_arguments,
    reason = "one argument per field of the schema"
)]
fn item(
    r: &str,
    kind: &str,
    kind_conf: f64,
    space: Option<&str>,
    space_conf: f64,
    project: Option<&str>,
    project_conf: f64,
    lang: &str,
    importance: f64,
) -> Value {
    json!({"r": r, "kind": kind, "kind_conf": kind_conf, "space": space, "space_conf": space_conf,
           "project": project, "project_conf": project_conf, "lang": lang, "importance": importance})
}

fn answer(items: &[Value]) -> String {
    json!({ "items": items }).to_string()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

// ------------------------------------------------------------------------------- the rules pass

const TRACEBACK: &str =
    "Traceback (most recent call last):\n  File \"sync.py\", line 3, in <module>\nValueError: bad clock";

#[test]
fn no_ai_classifies_by_rules_alone_without_any_provider() {
    let w = world();
    w.add(
        "claude_code",
        "s1",
        None,
        &[
            ("machine", TRACEBACK),
            ("machine", "added 812 packages in 4s"),
            (
                "assistant",
                "```rust\nfn merge() {\n    queue.sort();\n}\n```",
            ),
            ("user", "Wie geht das mit der Merge-Queue?"),
            ("user", "nein, nicht so"),
            ("user", "perfekt"),
            (
                "assistant",
                "The merge queue orders changes by their vector clocks.",
            ),
            ("user", "Order the queue by vector clocks."),
        ],
    );
    // mode never chosen = no_ai; no embedding provider, no language model
    let st = w.classify(None);
    assert_eq!((st.todo, st.classified, st.mode.as_str()), (8, 8, "no_ai"));
    assert_eq!(st.model_pass, "mode_no_ai");
    assert_eq!((st.model_calls, st.answered), (0, 0));
    let by_rule: Vec<(&str, u64)> = st.by_rule.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(
        by_rule,
        [
            ("R1", 1),
            ("R2", 1),
            ("R4", 1),
            ("R5", 1),
            ("R6", 1),
            ("R7", 1),
            ("R8", 1),
            ("none", 1)
        ]
    );

    // spec test 16: the traceback is an error by R1, without a model
    let r = w.row("Traceback");
    assert_eq!(
        (r.kind.as_deref(), r.kind_conf),
        (Some("error"), Some(0.95))
    );
    assert_eq!(r.kind_by.as_deref(), Some("rules"));
    let r = w.row("added 812");
    assert_eq!((r.kind.as_deref(), r.kind_conf), (Some("log"), Some(0.9)));
    let r = w.row("```rust");
    assert_eq!((r.kind.as_deref(), r.kind_conf), (Some("code"), Some(0.9)));
    let q = w.row("Wie geht das");
    assert_eq!(
        (q.kind.as_deref(), q.kind_conf),
        (Some("question"), Some(0.8))
    );
    assert_eq!(q.lang.as_deref(), Some("de"));
    // importance of §4.3 in No AI: 0.35·0.5 + user 0.15 + tokens/300·0.1
    #[allow(clippy::cast_precision_loss, reason = "a token count")]
    let want = 0.175 + 0.15 + 0.1 * (q.tokens as f64 / 300.0);
    assert!(
        close(q.importance.unwrap(), want),
        "{:?} {want}",
        q.importance
    );
    let c = w.row("nein, nicht so");
    assert_eq!(c.kind.as_deref(), Some("correction"));
    assert!(close(c.kind_conf.unwrap(), 0.7525));
    // a correction adds 0.20
    #[allow(clippy::cast_precision_loss, reason = "a token count")]
    let want = 0.175 + 0.20 + 0.15 + 0.1 * (c.tokens as f64 / 300.0);
    assert!(close(c.importance.unwrap(), want));
    let p = w.row("perfekt");
    assert_eq!(
        (p.kind.as_deref(), p.kind_conf),
        (Some("praise"), Some(0.6))
    );
    // a one-word record takes the language of the record before it
    assert_eq!(p.lang.as_deref(), Some("de"));
    let a = w.row("The merge queue orders");
    assert_eq!(
        (a.kind.as_deref(), a.kind_conf),
        (Some("answer"), Some(0.6))
    );
    assert_eq!(a.lang.as_deref(), Some("en"));
    // no rule: the kind of the import stays, without a confidence
    let n = w.row("Order the queue");
    assert_eq!((n.kind.as_deref(), n.kind_conf), (Some("idea"), None));
    assert!(n.importance.is_some());

    // nothing has a space: no spaces exist
    assert_eq!(st.unsorted, 8);
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM records WHERE space_id IS NOT NULL"),
        0
    );
    // one derivation run, closed, and every annotation points to it
    let run = st.run_id.clone().unwrap();
    let (step, agent, mode, prompt_v, schema_v, status, input, output, provider): (
        String, String, String, String, Option<String>, String, i64, i64, Option<String>,
    ) = w
        .db
        .writer()
        .query_row(
            "SELECT step, agent, mode, prompt_version, schema_version, status, input_count, output_count, provider \
               FROM derivation_runs WHERE id = ?1",
            [&run],
            |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?,
                    r.get(7)?, r.get(8)?))
            },
        )
        .unwrap();
    assert_eq!(
        (step.as_str(), mode.as_str(), status.as_str()),
        ("classify", "no_ai", "ok")
    );
    assert!(agent.starts_with("cortex.classify@"));
    assert_eq!(
        (prompt_v.as_str(), schema_v, provider),
        ("classify.rules.v1", None, None)
    );
    assert_eq!(input, 8);
    let rows: i64 = w.one("SELECT count(*) FROM record_annotations");
    assert_eq!(output, rows);
    assert_eq!(
        w.one::<i64>(&format!(
            "SELECT count(*) FROM record_annotations WHERE run_id IS NOT '{run}'"
        )),
        0
    );
    // kind (7 records by rule), lang (8), importance (8); no space, no project
    let per_field = |f: &str| -> i64 {
        w.one(&format!(
            "SELECT count(*) FROM record_annotations WHERE field = '{f}' AND is_current = 1"
        ))
    };
    assert_eq!(
        (
            per_field("kind"),
            per_field("lang"),
            per_field("importance"),
            per_field("space")
        ),
        (7, 8, 8, 0)
    );
    // every record is noted for a model: none has a space
    assert_eq!(st.queued, 8);
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM classify_queue WHERE state = 'pending'"),
        8
    );
    assert_eq!(st.cards, 0);

    // a second run finds nothing and opens no run
    let again = w.classify(None);
    assert_eq!((again.todo, again.classified, again.run_id), (0, 0, None));
    assert_eq!(w.one::<i64>("SELECT count(*) FROM derivation_runs"), 1);
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM record_annotations"),
        rows
    );
}

#[test]
fn file_imports_are_files_and_hidden_or_excluded_records_are_left_alone() {
    let w = world();
    w.add(
        "pdf",
        "invoice.pdf",
        None,
        &[(
            "other",
            "Invoice 2026-114\nRoute planner licence\nTotal 400.00 CHF",
        )],
    );
    w.add(
        "claude_code",
        "s2",
        None,
        &[
            ("user", "Warum ist die Fähre zu spät?"),
            ("user", "Was kostet die Lizenz?"),
            ("user", "Wann kommt die Rechnung?"),
        ],
    );
    {
        let c = w.db.writer();
        c.execute(
            "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE text LIKE 'Was kostet%'",
            [],
        )
        .unwrap();
        c.execute(
            "UPDATE records SET ai_excluded = 1 WHERE text LIKE 'Wann kommt%'",
            [],
        )
        .unwrap();
    }
    let st = w.classify(None);
    assert_eq!(st.classified, 2);
    let f = w.row("Invoice 2026-114");
    assert_eq!((f.kind.as_deref(), f.kind_conf), (Some("file"), Some(0.95)));
    assert_eq!(w.row("Warum ist").kind_conf, Some(0.8));
    // hidden and seal-only records get no annotation and keep what the import gave them
    assert_eq!(w.row("Was kostet").kind_conf, None);
    assert_eq!(w.row("Wann kommt").kind_conf, None);
    assert_eq!(
        w.one::<i64>("SELECT count(DISTINCT record_id) FROM record_annotations"),
        2
    );
}

// ------------------------------------------------------------------------------- space by rule

#[test]
fn a_space_a_person_set_for_the_conversation_or_project_is_taken_over() {
    let w = world();
    let building = w.space("Building", None, "all", 0);
    let home = w.space("Home", None, "all", 1);
    // 1. the person put the conversation into a space
    let c1 = w.add(
        "claude_code",
        "c1",
        None,
        &[
            ("machine", "added 812 packages in 4s"),
            ("user", "Was macht die Merge-Queue?"),
            ("assistant", "She orders changes by their vector clocks."),
        ],
    );
    w.person_sets_space(&c1, &building);
    // 2. the conversation's project (from its path) is in a space the person chose
    w.add(
        "claude_code",
        "c2",
        Some("/Users/lena/code/atlas"),
        &[("user", "Wo liegt das Schema?"), ("user", "ok")],
    );
    {
        let c = w.db.writer();
        let n = c
            .execute(
                "UPDATE projects SET space_id = ?1 WHERE path = '/Users/lena/code/atlas'",
                [&building],
            )
            .unwrap();
        assert_eq!(n, 1, "the import made the project from the path");
        c.execute(
            "INSERT INTO human_overrides(object_type, object_id, field, value, created_at) \
             SELECT 'project', id, 'space', ?1, ?2 FROM projects WHERE path = '/Users/lena/code/atlas'",
            params![building, T0],
        )
        .unwrap();
    }
    // 3. a conversation with a space nobody confirmed: only a hint
    let c3 = w.add("claude_code", "c3", None, &[("user", "danke")]);
    w.db.writer()
        .execute(
            "UPDATE conversations SET space_id = ?2 WHERE id = ?1",
            [&c3, &home],
        )
        .unwrap();

    let st = w.classify(None);
    assert_eq!(st.classified, 6);
    for text in ["added 812", "Was macht", "She orders", "Wo liegt", "ok"] {
        let r = w.row(text);
        assert_eq!(
            (r.space.as_deref(), r.space_conf),
            (Some(building.as_str()), Some(1.0)),
            "{text}"
        );
        let c = w.db.writer();
        let a = annotations(&c, &r.id, "space");
        assert_eq!(
            a,
            [(building.clone(), Some(1.0), "rules".to_string(), true)]
        );
    }
    // the project of the path is the record's project, with an annotation
    let r = w.row("Wo liegt");
    let prj: String = w.one("SELECT id FROM projects WHERE path = '/Users/lena/code/atlas'");
    assert_eq!(r.project.as_deref(), Some(prj.as_str()));
    {
        let c = w.db.writer();
        assert_eq!(
            annotations(&c, &r.id, "project"),
            [(prj, Some(1.0), "rules".to_string(), true)]
        );
        // what the rules decided surely (kind ≥ 0.8, space set by a person) needs no model
        assert_eq!(queue(&c, &w_row_id(&c, "added 812")), None);
        assert_eq!(queue(&c, &w_row_id(&c, "Was macht")), None);
        assert_eq!(
            queue(&c, &w_row_id(&c, "She orders")).unwrap().0,
            "pending",
            "answer 0.6"
        );
        assert_eq!(
            queue(&c, &w_row_id(&c, "ok")).unwrap().0,
            "pending",
            "no rule for the kind"
        );
    }
    // the hint: assigned with 0.7, noted for a model, and one question in the Inbox
    let d = w.row("danke");
    assert_eq!(
        (d.space.as_deref(), d.space_conf),
        (Some(home.as_str()), Some(0.7))
    );
    assert_eq!(st.cards, 1);
    let (kind, object_type, object_id, payload): (String, String, String, String) =
        w.db.writer()
            .query_row(
                "SELECT kind, object_type, object_id, payload_json FROM inbox_items",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
    assert_eq!(
        (kind.as_str(), object_type.as_str(), object_id),
        ("space_unsure", "conversation", c3)
    );
    let payload: Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(payload["question"], "Is this Home?");
    assert_eq!(payload["value"], home);
    assert_eq!(st.unsorted, 0);
}

fn w_row_id(conn: &Connection, text_start: &str) -> String {
    row(conn, text_start).id
}

// ------------------------------------------------------------------------------- kNN and prior

fn harbour(i: usize) -> String {
    format!(
        "Harbour note {i}: the ferry leaves the northern pier at dawn, the pilot checks the tide table \
         and the spring flood before the slack water."
    )
}

fn bakery(i: usize) -> String {
    format!(
        "Bakery note {i}: the sourdough loaf rests overnight, the oven needs a new thermostat and the \
         baker kneads rye dough with caraway."
    )
}

#[test]
fn knn_against_space_centroids_with_softmax_and_incremental_update() {
    let w = world();
    let sea = w.space("Sea", None, "all", 0);
    let bread = w.space("Bread", None, "all", 1);
    let fake = FakeEmbedder::new("fake-e5", 384);
    let texts_a: Vec<String> = (1..=22).map(harbour).collect();
    let texts_b: Vec<String> = (1..=22).map(bakery).collect();
    let a: Vec<(&str, &str)> = texts_a.iter().map(|t| ("user", t.as_str())).collect();
    let b: Vec<(&str, &str)> = texts_b.iter().map(|t| ("user", t.as_str())).collect();
    let ca = w.add("claude_code", "sea", None, &a);
    let cb = w.add("claude_code", "bread", None, &b);
    w.person_sets_space(&ca, &sea);
    w.person_sets_space(&cb, &bread);
    w.embed(&fake);
    let st = w.classify(None);
    assert_eq!(st.classified, 44);
    // the centroids were built batch by batch from the 22 confident records of each space
    let set = active_set(&w.db.writer()).unwrap().unwrap();
    let stored: Vec<(String, i64)> = {
        let c = w.db.writer();
        let mut q = c
            .prepare(
                "SELECT space_id, n FROM space_centroids WHERE set_id = ?1 ORDER BY n, space_id",
            )
            .unwrap();
        let rows = q
            .query_map([set.id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        rows.map(Result::unwrap).collect()
    };
    let mut want = vec![(sea.clone(), 22), (bread.clone(), 22)];
    want.sort();
    let mut got = stored.clone();
    got.sort();
    assert_eq!(got, want);

    // new records without any hint from their conversation: the kNN decides
    let mixed = format!("{} {}", harbour(99), bakery(99));
    w.add(
        "claude_code",
        "new",
        None,
        &[
            ("user", "Tomorrow the ferry leaves the northern pier before the spring flood, says the pilot."),
            ("user", "The oven thermostat is broken again and the rye dough with caraway waits."),
            ("user", mixed.as_str()),
        ],
    );
    w.embed(&fake);
    // what §4.2 says the result has to be: cosine against both centroids, softmax with 0.05
    let expect = |text_start: &str| -> (String, f64) {
        let c = w.db.writer();
        let cs = Centroids::load(&c, set.id, T0).unwrap();
        let v = space::record_vector(&c, set.id, &row(&c, text_start).id)
            .unwrap()
            .unwrap();
        let sims = [
            f64::from(cosine(&v, &cs.centroid(&sea).unwrap())),
            f64::from(cosine(&v, &cs.centroid(&bread).unwrap())),
        ];
        let (best, p) = space::softmax(&sims, 0.05).unwrap();
        ([sea.clone(), bread.clone()][best].clone(), p[best])
    };
    let want = [
        expect("Tomorrow the ferry"),
        expect("The oven thermostat"),
        expect("Harbour note 99"),
    ];
    let st = w.classify(None);
    assert_eq!(st.classified, 3);
    let r = w.row("Tomorrow the ferry");
    assert_eq!(r.space.as_deref(), Some(sea.as_str()));
    assert!(
        close(r.space_conf.unwrap(), want[0].1),
        "{:?} {:?}",
        r.space_conf,
        want[0]
    );
    assert!(r.space_conf.unwrap() > 0.9, "{:?}", r.space_conf);
    let r2 = w.row("The oven thermostat");
    assert_eq!(r2.space.as_deref(), Some(bread.as_str()));
    assert!(close(r2.space_conf.unwrap(), want[1].1));
    assert!(r2.space_conf.unwrap() > 0.9);
    // between the two: no confidence, so no space (the softmax is near one half)
    let m = w.row("Harbour note 99");
    assert!(
        want[2].1 < 0.6,
        "the mixed text is not sure enough: {:?}",
        want[2]
    );
    assert_eq!((m.space.as_deref(), m.space_conf), (None, None));
    {
        let c = w.db.writer();
        let a = annotations(&c, &m.id, "space");
        assert_eq!(a.len(), 1);
        assert_eq!(
            (a[0].0.as_str(), a[0].3),
            (want[2].0.as_str(), true),
            "the guess is kept as an annotation"
        );
        assert!(close(a[0].1.unwrap(), want[2].1));
        assert_eq!(queue(&c, &m.id).unwrap().0, "pending");
        assert_eq!(annotations(&c, &r.id, "space")[0].2, "rules");
    }
    assert_eq!(st.unsorted, 1);

    // incremental update: the two confident records joined their centroids
    let c = w.db.writer();
    let now = w.clock.now_ms();
    let running = Centroids::load(&c, set.id, now).unwrap();
    assert_eq!((running.count(&sea), running.count(&bread)), (23, 23));
    // … and the running mean is the mean: a full rebuild gives the same centroids
    let rebuilt = Centroids::rebuild(&c, set.id, now).unwrap();
    assert_eq!((rebuilt.count(&sea), rebuilt.count(&bread)), (23, 23));
    for s in [&sea, &bread] {
        let cos = cosine(&running.centroid(s).unwrap(), &rebuilt.centroid(s).unwrap());
        assert!(cos > 0.999_99, "{cos}");
    }
}

#[test]
fn with_fewer_than_20_confident_records_the_keyword_prior_decides() {
    let w = world();
    let business = w.space("Business", Some("client work, offers, invoices"), "all", 0);
    let building = w.space("Building", Some("sync engine, merge queue, code"), "all", 1);
    w.space("Home", Some("flat, family"), "all", 2);
    w.add(
        "claude_code",
        "k1",
        None,
        &[
            (
                "user",
                "The client wants two offers and the invoices by Friday.",
            ),
            ("user", "Please send the invoices tomorrow."),
            ("user", "The merge queue of the sync engine drops a change."),
            ("user", "Tomorrow I visit the lighthouse."),
        ],
    );
    // vectors exist, but no space has 20 confident records: no centroid, the prior counts alone
    w.embed(&FakeEmbedder::new("fake-e5", 384));
    let st = w.classify(None);
    let r = w.row("The client wants");
    assert_eq!(r.space.as_deref(), Some(business.as_str()));
    assert!(close(r.space_conf.unwrap(), 0.875), "{:?}", r.space_conf);
    // one keyword is not enough to assign
    let r = w.row("Please send the invoices");
    assert_eq!((r.space.as_deref(), r.space_conf), (None, None));
    {
        let c = w.db.writer();
        let a = annotations(&c, &r.id, "space");
        assert_eq!(
            a,
            [(business.clone(), Some(0.5), "rules".to_string(), true)]
        );
    }
    let r = w.row("The merge queue of");
    assert_eq!(r.space.as_deref(), Some(building.as_str()));
    // no keyword at all, but the conversation has surely placed records: their space with 0.7
    let r = w.row("Tomorrow I visit");
    assert!(r.space.is_some());
    assert_eq!(r.space_conf, Some(0.7));
    assert_eq!(st.unsorted, 1);
    // the confident record went into a centroid, which is not used before it has 20
    let c = w.db.writer();
    let set = active_set(&c).unwrap().unwrap();
    let cs = Centroids::load(&c, set.id, T0).unwrap();
    assert_eq!(cs.count(&business), 1);
    assert!(cs.centroid(&business).is_none());
}

// ------------------------------------------------------------------------------- thresholds, Inbox

#[test]
fn below_0_6_unsorted_and_between_0_6_and_0_75_one_card_per_conversation() {
    // spec test 17
    let w = world();
    let business = w.space("Business", None, "all", 0);
    w.mode("local");
    let p = local();
    Account::create(&w.db.writer(), "ollama", Billing::FreeLocal, None, T0).unwrap();
    let t1 = w.add(
        "claude_code",
        "t1",
        None,
        &[
            (
                "user",
                "The harbour office needs the tide tables by Friday.",
            ),
            ("user", "Send them the neap ebb list as well."),
            ("user", "And the slack water times of the northern pier."),
        ],
    );
    let t2 = w.add(
        "claude_code",
        "t2",
        None,
        &[
            ("user", "Vela gets the retainer offer on Monday."),
            ("user", "Their invoice goes out with it."),
            ("user", "ok"),
        ],
    );
    let b = Some("Business");
    p.push_text(
        &answer(&[
            item("r1", "fact", 0.9, b, 0.55, None, 0.0, "en", 0.5),
            item("r2", "plan", 0.9, b, 0.7, None, 0.0, "en", 0.5),
            item("r3", "plan", 0.9, b, 0.7, None, 0.0, "en", 0.5),
            item("r4", "plan", 0.9, b, 0.92, None, 0.0, "en", 0.5),
            item("r5", "plan", 0.9, b, 0.9, None, 0.0, "en", 0.5),
            item("r6", "fact", 0.5, b, 0.7, None, 0.0, "en", 0.1),
        ]),
        900,
        200,
    );
    let st = w.classify(Some(&pass(&p)));
    assert_eq!(
        (st.mode.as_str(), st.classified, st.queued),
        ("local", 6, 6)
    );
    assert_eq!(
        (st.model_todo, st.model_calls, st.answered, p.calls()),
        (6, 1, 6, 1)
    );
    // 0.55: not assigned, the guess stays as an annotation
    let r = w.row("The harbour office");
    assert_eq!((r.space.as_deref(), r.space_conf), (None, None));
    {
        let c = w.db.writer();
        let a = annotations(&c, &r.id, "space");
        assert_eq!(a, [(business.clone(), Some(0.55), "ai".to_string(), true)]);
    }
    // 0.7: assigned
    for text in ["Send them", "And the slack water"] {
        let r = w.row(text);
        assert_eq!(
            (r.space.as_deref(), r.space_conf),
            (Some(business.as_str()), Some(0.7))
        );
    }
    // exactly one card for the conversation with two unsure records; none for t2, whose mean is
    // (0.92 + 0.9 + 0.7) / 3 ≥ 0.75
    assert_eq!(st.cards, 1);
    let cards: Vec<(String, String)> = {
        let c = w.db.writer();
        let mut q = c
            .prepare("SELECT object_id, payload_json FROM inbox_items WHERE kind = 'space_unsure'")
            .unwrap();
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(Result::unwrap).collect()
    };
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].0, t1);
    let payload: Value = serde_json::from_str(&cards[0].1).unwrap();
    assert_eq!(payload["question"], "Is this Business?");
    assert_eq!(payload["records"], 2);
    assert_eq!(payload["mean_conf"], 0.7);
    assert_eq!(w.row("ok").space_conf, Some(0.7));
    assert_eq!(st.unsorted, 1);
    assert_eq!(w.one::<i64>("SELECT count(*) FROM classify_queue"), 0);

    // more unsure records in the same conversation later: still one card
    w.add(
        "claude_code",
        "t1",
        None,
        &[("user", "The pilot wants a copy too.")],
    );
    p.push_text(
        &answer(&[item("r1", "plan", 0.9, b, 0.65, None, 0.0, "en", 0.5)]),
        300,
        40,
    );
    let st = w.classify(Some(&pass(&p)));
    assert_eq!((st.answered, st.cards), (1, 0));
    assert_eq!(w.one::<i64>("SELECT count(*) FROM inbox_items"), 1);
    // … also after the person answered it
    w.db.writer()
        .execute(
            "UPDATE inbox_items SET status = 'dismissed', resolved_at = ?1",
            [T0],
        )
        .unwrap();
    w.add(
        "claude_code",
        "t1",
        None,
        &[("user", "And the harbour master.")],
    );
    p.push_text(
        &answer(&[item("r1", "plan", 0.9, b, 0.65, None, 0.0, "en", 0.5)]),
        300,
        40,
    );
    assert_eq!(w.classify(Some(&pass(&p))).cards, 0);
    assert_eq!(w.one::<i64>("SELECT count(*) FROM inbox_items"), 1);
    let _ = t2;
}

// ------------------------------------------------------------------------------- the example of §4.7

#[test]
fn example_of_4_7() {
    let w = world();
    w.space("Business", Some("client work, offers, invoices"), "all", 0);
    let building = w.space("Building", Some("CORTEX app, code"), "all", 1);
    w.space("Home", Some("flat, family"), "all", 2);
    let app = w.project("cortex-app", &building);
    w.project(
        "loomseven-site",
        &w.one::<String>("SELECT id FROM spaces WHERE name = 'Business'"),
    );
    // earlier records of the conversation are surely in Building: that is the known conv_space
    w.add(
        "claude_code",
        "x1",
        None,
        &[
            (
                "assistant",
                "Soll die App mit Electron oder mit Tauri gebaut werden?",
            ),
            ("assistant", "Beide laufen auf macOS, Windows und Linux."),
        ],
    );
    w.classify(None);
    {
        let c = w.db.writer();
        c.execute(
            "UPDATE records SET space_id = ?1, space_conf = 0.9",
            [&building],
        )
        .unwrap();
        c.execute("DELETE FROM classify_queue", []).unwrap();
    }
    w.add(
        "claude_code",
        "x1",
        None,
        &[
            ("user", "nimm tauri, nicht electron. electron ist zu fett"),
            (
                "assistant",
                "Verstanden, ich setze das Projekt mit Tauri 2 auf …",
            ),
            ("user", "ok"),
        ],
    );
    w.mode("local");
    let p = local();
    Account::create(&w.db.writer(), "ollama", Billing::FreeLocal, None, T0).unwrap();
    // the output of the example, word for word
    p.push_text(
        r#"{"items":[
 {"r":"r1","kind":"decision","kind_conf":0.9,"space":"Building","space_conf":0.92,"project":"cortex-app","project_conf":0.85,"lang":"de","importance":0.9},
 {"r":"r2","kind":"answer","kind_conf":0.8,"space":"Building","space_conf":0.9,"project":"cortex-app","project_conf":0.85,"lang":"de","importance":0.4},
 {"r":"r3","kind":"fact","kind_conf":0.5,"space":"Building","space_conf":0.7,"project":"cortex-app","project_conf":0.6,"lang":"de","importance":0.1}
]}"#,
        700,
        160,
    );
    let st = w.classify(Some(&pass(&p)));
    assert_eq!(
        (st.classified, st.queued, st.model_calls, st.answered),
        (3, 3, 1, 3)
    );

    // the input of the example: context and records under their handles
    let seen = p.seen();
    assert_eq!(seen.len(), 1);
    let user = &seen[0].request.messages[0].content;
    let context = "<spaces>Business: client work, offers, invoices | Building: CORTEX app, code | Home: flat, family</spaces>\n\
                   <projects>cortex-app (Building) | loomseven-site (Business)</projects><conv_space>Building</conv_space>";
    assert!(
        user.starts_with(&format!("<context>\n{context}\n</context>\n<records>\n")),
        "{user}"
    );
    for (handle, speaker, text) in [
        (
            "r1",
            "user",
            "nimm tauri, nicht electron. electron ist zu fett",
        ),
        (
            "r2",
            "assistant",
            "Verstanden, ich setze das Projekt mit Tauri 2 auf …",
        ),
        ("r3", "user", "ok"),
    ] {
        let start = format!("<r id=\"{handle}\" speaker=\"{speaker}\" ");
        let line = user
            .lines()
            .find(|l| l.starts_with(&start))
            .unwrap_or_else(|| panic!("{user}"));
        assert!(line.ends_with(&format!(">{text}</r>")), "{line}");
    }
    assert_eq!(
        seen[0].request.system,
        llm::system_prompt(prompt::SYSTEM_PROMPT)
    );
    assert_eq!(seen[0].request.schema, Some(prompt::schema().unwrap()));
    assert_eq!(seen[0].request.max_tokens, 40 * 45);
    assert!(seen[0].request.temperature.abs() < f64::EPSILON);

    // r1: no rule matched, the model's decision stands; same space as the conversation: max(0.7, 0.92)
    let r1 = w.row("nimm tauri");
    assert_eq!(
        (r1.kind.as_deref(), r1.kind_conf, r1.kind_by.as_deref()),
        (Some("decision"), Some(0.9), Some("ai"))
    );
    assert_eq!(
        (r1.space.as_deref(), r1.space_conf),
        (Some(building.as_str()), Some(0.92))
    );
    assert_eq!(
        (r1.project.as_deref(), r1.lang.as_deref()),
        (Some(app.as_str()), Some("de"))
    );
    #[allow(clippy::cast_precision_loss, reason = "a token count")]
    let tokens = |r: &Row| 0.1 * (r.tokens as f64 / 300.0).min(1.0);
    assert!(close(
        r1.importance.unwrap(),
        0.35 * 0.9 + 0.20 + 0.15 + tokens(&r1)
    ));
    // r2: rule R8 said answer 0.6, the model agrees with 0.8
    let r2 = w.row("Verstanden");
    assert_eq!(
        (r2.kind.as_deref(), r2.kind_conf),
        (Some("answer"), Some(0.8))
    );
    assert_eq!(
        (r2.space.as_deref(), r2.space_conf),
        (Some(building.as_str()), Some(0.9))
    );
    assert!(close(r2.importance.unwrap(), 0.35 * 0.4 + tokens(&r2)));
    // r3: kind_conf 0.5 → the rule fallback checks "ok" against the praise lexicon (0.2 < 0.5) → stays
    // `fact`; space_conf 0.7 → assigned
    assert!(close(classify::signals::praise_score("ok"), 0.2));
    let r3 = w.row("ok");
    assert_eq!(
        (r3.kind.as_deref(), r3.kind_conf),
        (Some("fact"), Some(0.5))
    );
    assert_eq!(
        (r3.space.as_deref(), r3.space_conf),
        (Some(building.as_str()), Some(0.7))
    );
    assert_eq!(
        r3.project.as_deref(),
        Some(app.as_str()),
        "project_conf 0.6 is assigned"
    );
    assert!(close(
        r3.importance.unwrap(),
        0.35 * 0.1 + 0.15 + tokens(&r3)
    ));
    // … and no Inbox question: the conversation as a whole is not below 0.75
    assert_eq!(st.cards, 0);
    assert_eq!(w.one::<i64>("SELECT count(*) FROM inbox_items"), 0);
    // stored in record_annotations with the run, mirrored in records
    let c = w.db.writer();
    let a = annotations(&c, &r3.id, "space");
    assert_eq!(
        a.len(),
        2,
        "the rules pass and the model pass each wrote theirs: {a:?}"
    );
    assert_eq!(
        a[0],
        (building.clone(), Some(0.7), "rules".to_string(), false)
    );
    assert_eq!(a[1], (building.clone(), Some(0.7), "ai".to_string(), true));
    assert_eq!(
        annotations(&c, &r3.id, "project"),
        [(app, Some(0.6), "ai".to_string(), true)]
    );
    let (mode, provider, model, prompt_v, schema_v, tokens_in, tokens_out): (
        String,
        String,
        String,
        String,
        String,
        i64,
        i64,
    ) = c
        .query_row(
            "SELECT mode, provider, model, prompt_version, schema_version, tokens_in, tokens_out \
               FROM derivation_runs WHERE id = ?1",
            [st.run_id.as_ref().unwrap()],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        (mode.as_str(), provider.as_str(), model.as_str()),
        ("local", "ollama", "llama-test")
    );
    assert_eq!(
        (prompt_v.as_str(), schema_v.as_str()),
        ("classify.v2", "classify.v2")
    );
    assert_eq!((tokens_in, tokens_out), (700, 160));
}

// ------------------------------------------------------------------------------- the model pass

#[test]
fn only_unsure_records_go_to_the_model_in_batches_and_never_past_a_gate() {
    let w = world();
    let building = w.space("Building", None, "all", 0);
    let medical = w.space("Medical", Some("doctor, clinic"), "local_only", 1);
    let long: String = (1..=1000)
        .map(|i| format!("w{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut msgs: Vec<(&str, String)> = vec![
        ("machine", "added 812 packages in 4s".to_string()),
        ("user", "Was macht die Merge-Queue genau?".to_string()),
        (
            "assistant",
            "She orders changes by their vector clocks.".to_string(),
        ),
        ("user", "Order the queue by vector clocks.".to_string()),
        ("user", long),
    ];
    for i in 1..=45 {
        msgs.push((
            "assistant",
            format!("Answer number {i} about the replication test."),
        ));
    }
    let refs: Vec<(&str, &str)> = msgs.iter().map(|(s, t)| (*s, t.as_str())).collect();
    let c1 = w.add("claude_code", "b1", None, &refs);
    w.person_sets_space(&c1, &building);
    let c2 = w.add(
        "claude_code",
        "m1",
        None,
        &[("user", "The knee scan is on Thursday at nine.")],
    );
    w.person_sets_space(&c2, &medical);
    w.add(
        "claude_code",
        "u1",
        None,
        &[("user", "The lighthouse keeper called twice.")],
    );

    // No AI with a provider handed in: it is never called
    let p = remote();
    Account::create(
        &w.db.writer(),
        "anthropic",
        Billing::Metered,
        Some(50.0),
        T0,
    )
    .unwrap();
    let st = w.classify(Some(&pass(&p)));
    assert_eq!(
        (st.classified, st.model_pass.as_str(), p.calls()),
        (52, "mode_no_ai", 0)
    );
    // log (R2 0.9) and question (R5 0.8) are decided; 48 of the conversation and the two others wait
    assert_eq!(st.queued, 50);

    // API mode: 48 records in calls of 40 and 8
    w.mode("api");
    let all = |n: usize| -> String {
        let items: Vec<Value> = (1..=n)
            .map(|i| {
                item(
                    &format!("r{i}"),
                    "answer",
                    0.9,
                    Some("Building"),
                    0.9,
                    None,
                    0.0,
                    "en",
                    0.4,
                )
            })
            .collect();
        answer(&items)
    };
    p.push_text(&all(40), 9_000, 1_500);
    p.push_text(&all(8), 2_000, 300);
    let st = w.classify(Some(&pass(&p)));
    assert_eq!(
        (st.mode.as_str(), st.classified, st.model_todo),
        ("api", 0, 50)
    );
    assert_eq!((st.model_calls, st.answered, p.calls()), (2, 48, 2));
    assert_eq!((st.tokens_in, st.tokens_out), (11_000, 1_800));
    assert!(
        close(st.cost_usd, 11_000.0 * 1e-6 + 1_800.0 * 5e-6),
        "{}",
        st.cost_usd
    );
    let seen = p.seen();
    let first = &seen[0].request.messages[0].content;
    assert_eq!(first.matches("<r id=").count(), 40);
    assert_eq!(
        seen[1].request.messages[0]
            .content
            .matches("<r id=")
            .count(),
        8
    );
    // the first record sent is the assistant's answer: log and question stayed here
    assert!(first.contains("<r id=\"r1\" speaker=\"assistant\""));
    let everything = p.seen_text();
    assert!(!everything.contains("added 812 packages"));
    assert!(!everything.contains("Was macht die Merge-Queue"));
    // a long record travels as its first 200 and last 100 tokens
    assert!(everything.contains(prompt::CUT_MARK));
    assert!(everything.contains("w1 w2 ") && everything.contains("w1000"));
    assert!(!everything.contains(" w500 "));
    // what may not leave this Mac did not: the Medical record, the record without a space, and the
    // name of the space that is closed to a remote model
    assert!(!everything.contains("knee scan"));
    assert!(!everything.contains("lighthouse keeper"));
    assert!(!everything.contains("Medical"));
    assert!(first.contains("<spaces>Building</spaces>"));
    assert_eq!(st.held, 2);
    {
        let c = w.db.writer();
        let knee = row(&c, "The knee scan");
        assert_eq!(
            queue(&c, &knee.id),
            Some(("held".into(), Some("SpaceAccess".into())))
        );
        assert_eq!(
            (knee.space.as_deref(), knee.space_conf),
            (Some(medical.as_str()), Some(1.0))
        );
        let keeper = row(&c, "The lighthouse keeper");
        assert_eq!(queue(&c, &keeper.id).unwrap().0, "held");
        // usage is booked on the run
        let (n, run): (i64, Option<String>) = c
            .query_row("SELECT count(*), min(run_id) FROM ai_usage", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((n, run), (2, st.run_id.clone()));
    }
    // a sure rule keeps its kind; the model's kind counts where the rule was not sure
    let a = w.row("Answer number 7 ");
    assert_eq!(
        (a.kind.as_deref(), a.kind_conf, a.kind_by.as_deref()),
        (Some("answer"), Some(0.9), Some("ai"))
    );
    assert_eq!(
        a.space_conf,
        Some(1.0),
        "what the person set is not changed by the model"
    );
    // importance now uses the model's value
    #[allow(clippy::cast_precision_loss, reason = "a token count")]
    let want = 0.35 * 0.4 + 0.1 * (a.tokens as f64 / 300.0);
    assert!(close(a.importance.unwrap(), want));

    // local mode: calls of 15; a local model may see local_only spaces and records without a space
    w.mode("local");
    let l = local();
    Account::create(&w.db.writer(), "ollama", Billing::FreeLocal, None, T0).unwrap();
    assert_eq!(classify::retry(&w.db.writer(), "held", T0).unwrap(), 2);
    let more: Vec<String> = (1..=14)
        .map(|i| format!("Reply number {i} about the change log."))
        .collect();
    let refs: Vec<(&str, &str)> = more.iter().map(|t| ("assistant", t.as_str())).collect();
    w.add("claude_code", "b1", None, &refs);
    let fifteen: Vec<Value> = (1..=15)
        .map(|i| {
            item(
                &format!("r{i}"),
                "fact",
                0.9,
                None,
                0.0,
                None,
                0.0,
                "en",
                0.5,
            )
        })
        .collect();
    l.push_text(&answer(&fifteen), 3_000, 500);
    l.push_text(
        &answer(&[item("r1", "answer", 0.9, None, 0.0, None, 0.0, "en", 0.5)]),
        300,
        40,
    );
    let st = w.classify(Some(&pass(&l)));
    assert_eq!(
        (st.mode.as_str(), st.classified, st.model_todo),
        ("local", 14, 16)
    );
    assert_eq!(
        (st.model_calls, st.answered, st.held, l.calls()),
        (2, 16, 0, 2)
    );
    let seen = l.seen();
    assert_eq!(
        seen[0].request.messages[0]
            .content
            .matches("<r id=")
            .count(),
        15
    );
    assert!(l.seen_text().contains("knee scan"));
    // several conversations in one call: each is named with its handles
    let first = &seen[0].request.messages[0].content;
    assert!(first.contains("<conversations>\n<conv r=\"r1\" conv_space=\"Medical\"/>\n<conv r=\"r2\"/>\n<conv r=\"r3-r15\" conv_space=\"Building\"/>\n</conversations>"), "{first}");
    assert_eq!(w.one::<i64>("SELECT count(*) FROM classify_queue"), 0);
}

#[test]
fn the_gate_judges_by_what_a_person_set_and_names_stay_here() {
    let w = world();
    let building = w.space("Building", Some("sync engine, merge queue, code"), "all", 0);
    let medical = w.space("Medical", None, "local_only", 1);
    w.project("atlas", &building);
    // a project without a space: a remote model does not hear of it
    w.db.writer()
        .execute(
            "INSERT INTO projects(id, name, slug, created_by, created_at) VALUES (?1, 'knee-rehab', 'knee-rehab', 'user', ?2)",
            params![new_id("prj"), T0],
        )
        .unwrap();
    // 1. a conversation nobody placed, with a title: its records are sure of Building by their words
    let c1 = w.add(
        "claude_code",
        "p1",
        None,
        &[
            (
                "user",
                "The merge queue of the sync engine code is fine, says the doctor.",
            ),
            (
                "user",
                "Sara Keller wants the merge queue of the sync engine code by Friday.",
            ),
        ],
    );
    // 2. a conversation the person placed in Building, with a title
    let c2 = w.add(
        "claude_code",
        "p2",
        None,
        &[("user", "The device clock moved the change log again.")],
    );
    w.person_sets_space(&c2, &building);
    let placed = w.row("The merge queue of the sync engine code is fine").id;
    {
        let c = w.db.writer();
        c.execute(
            "UPDATE conversations SET title = 'Knee scan and sync notes' WHERE id = ?1",
            [&c1],
        )
        .unwrap();
        c.execute(
            "UPDATE conversations SET title = 'Clock drift' WHERE id = ?1",
            [&c2],
        )
        .unwrap();
        // the person put the first record into Medical
        c.execute(
            "UPDATE records SET space_id = ?2, space_conf = 1.0 WHERE id = ?1",
            [&placed, &medical],
        )
        .unwrap();
        c.execute(
            "INSERT INTO human_overrides(object_type, object_id, field, value, created_at) \
             VALUES ('record', ?1, 'space', ?2, ?3)",
            params![placed, medical, T0],
        )
        .unwrap();
        // another person the record knows
        c.execute(
            "INSERT INTO entities(id, type, name, name_norm, created_by, created_at, updated_at) \
             VALUES (?1, 'person', 'Sara Keller', 'sara keller', 'user', ?2, ?2)",
            params![new_id("ent"), T0],
        )
        .unwrap();
    }
    w.mode("api");
    let p = remote();
    Account::create(
        &w.db.writer(),
        "anthropic",
        Billing::Metered,
        Some(50.0),
        T0,
    )
    .unwrap();
    p.push_text(
        &answer(&[
            item(
                "r1",
                "fact",
                0.9,
                Some("Building"),
                0.9,
                Some("atlas"),
                0.8,
                "en",
                0.5,
            ),
            item("r2", "fact", 0.9, None, 0.0, None, 0.0, "en", 0.5),
        ]),
        500,
        80,
    );
    let st = w.classify(Some(&pass(&p)));
    assert_eq!(
        (st.classified, st.model_calls, st.answered, st.held),
        (3, 1, 2, 1)
    );
    let out = p.seen_text();
    // the step itself would say Building (0.97) for the first record — the person said Medical, and
    // Medical is closed to a remote model
    assert!(!out.contains("says the doctor"), "{out}");
    {
        let c = w.db.writer();
        assert_eq!(
            queue(&c, &placed),
            Some(("held".into(), Some("SpaceAccess".into())))
        );
        let a = annotations(&c, &placed, "space");
        assert_eq!((a[0].0.as_str(), a[0].3), (building.as_str(), false));
    }
    assert_eq!(
        w.row("The merge queue of the sync engine code is fine")
            .space
            .as_deref(),
        Some(medical.as_str())
    );
    // the other person travels as a placeholder
    assert!(
        out.contains("\u{2039}person:P1\u{203a} wants the merge queue"),
        "{out}"
    );
    assert!(!out.contains("Sara") && !out.contains("Keller"));
    // the title of a conversation nobody placed stays here; the placed one's travels
    assert!(!out.contains("Knee scan"));
    assert!(
        out.contains(
            "<conv r=\"r1\"/>\n<conv r=\"r2\" title=\"Clock drift\" conv_space=\"Building\"/>"
        ),
        "{out}"
    );
    // only projects in a space open to the model are named, and the closed space is not
    assert!(out.contains("<projects>atlas (Building)</projects>"));
    assert!(!out.contains("knee-rehab") && !out.contains("Medical"));
    // the model's project is taken
    let prj: String = w.one("SELECT id FROM projects WHERE name = 'atlas'");
    assert_eq!(
        w.row("Sara Keller wants").project.as_deref(),
        Some(prj.as_str())
    );
}

#[test]
fn an_answer_the_ladder_gives_up_on_leaves_the_no_ai_result() {
    let w = world();
    let building = w.space("Building", None, "all", 0);
    w.space("Home", None, "all", 1);
    let c1 = w.add(
        "claude_code",
        "f1",
        None,
        &[
            ("assistant", "The replication test passes on both devices."),
            ("user", "Order the queue by vector clocks."),
        ],
    );
    w.person_sets_space(&c1, &building);
    w.mode("api");
    let p = remote();
    Account::create(
        &w.db.writer(),
        "anthropic",
        Billing::Metered,
        Some(50.0),
        T0,
    )
    .unwrap();
    // a space that does not exist is a validation error with a repair turn; then the halves fail too
    let invented = answer(&[
        item(
            "r1",
            "answer",
            0.9,
            Some("Garden"),
            0.9,
            None,
            0.0,
            "en",
            0.4,
        ),
        item("r2", "plan", 0.9, Some("Garden"), 0.9, None, 0.0, "en", 0.4),
    ]);
    p.push_text(&invented, 500, 100);
    p.push_text(&invented, 500, 100);
    for _ in 0..2 {
        p.push_text("no json at all", 300, 10);
    }
    let st = w.classify(Some(&pass(&p)));
    assert_eq!(
        (st.classified, st.model_calls, st.answered, st.failed),
        (2, 1, 0, 2)
    );
    assert_eq!(p.calls(), 4, "call, repair, two halves");
    let repair = &p.seen()[1].request.messages;
    assert!(repair
        .last()
        .unwrap()
        .content
        .contains("space \"Garden\" is not one of the spaces in <context>"));
    // the records keep what the rules said, and the run is partial
    let a = w.row("The replication test");
    assert_eq!(
        (a.kind.as_deref(), a.kind_conf, a.kind_by.as_deref()),
        (Some("answer"), Some(0.6), Some("rules"))
    );
    {
        let c = w.db.writer();
        assert_eq!(
            queue(&c, &a.id),
            Some(("failed".into(), Some("invalid".into())))
        );
        let status: String = c
            .query_row(
                "SELECT status FROM derivation_runs WHERE id = ?1",
                [st.run_id.as_ref().unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "partial");
    }
    // nothing is asked again by itself …
    assert_eq!(w.classify(Some(&pass(&p))).model_todo, 0);
    assert_eq!(p.calls(), 4);
    // … until the owner says retry
    assert_eq!(classify::retry(&w.db.writer(), "failed", T0).unwrap(), 2);
    p.push_text(
        &answer(&[
            item("r1", "answer", 0.85, None, 0.0, None, 0.0, "en", 0.4),
            item(
                "r2",
                "plan",
                0.9,
                Some("building"),
                0.8,
                None,
                0.0,
                "en",
                0.6,
            ),
        ]),
        500,
        100,
    );
    let st = w.classify(Some(&pass(&p)));
    assert_eq!((st.answered, st.failed), (2, 0));
    let plan = w.row("Order the queue");
    assert_eq!(
        (plan.kind.as_deref(), plan.kind_conf),
        (Some("plan"), Some(0.9))
    );
}

// ------------------------------------------------------------------------------- what a person set

#[test]
fn what_a_person_set_is_never_overwritten() {
    let w = world();
    let building = w.space("Building", Some("sync engine, merge queue, code"), "all", 0);
    let home = w.space("Home", Some("flat, family"), "all", 1);
    w.add(
        "claude_code",
        "h1",
        None,
        &[
            (
                "user",
                "nein, nicht so, die merge queue im sync engine code bleibt",
            ),
            ("user", "The merge queue keeps the sync engine code small."),
            ("user", "perfekt"),
        ],
    );
    let (first, second, third) = (
        w.row("nein, nicht so").id,
        w.row("The merge queue keeps").id,
        w.row("perfekt").id,
    );
    {
        let c = w.db.writer();
        // 1. the person said: this is a plan, and it belongs to Home (annotation + override)
        c.execute(
            "INSERT INTO record_annotations(record_id, field, value, created_by, created_at) \
             VALUES (?1, 'kind', 'plan', 'user', ?2)",
            params![first, T0],
        )
        .unwrap();
        c.execute("UPDATE records SET kind = 'plan', kind_conf = NULL, space_id = ?2, space_conf = 1.0 WHERE id = ?1", [&first, &home])
            .unwrap();
        c.execute(
            "INSERT INTO human_overrides(object_type, object_id, field, value, created_at) \
             VALUES ('record', ?1, 'space', ?2, ?3)",
            params![first, home, T0],
        )
        .unwrap();
        // 2. only the kind is the person's (marked in meta, as the import marks its own)
        c.execute(
            "UPDATE records SET kind = 'decision', meta = json_set(meta, '$.kind_by', 'user') WHERE id = ?1",
            [&second],
        )
        .unwrap();
        // 3. importance and language set by the person
        for (field, value) in [("importance", "0.9900"), ("lang", "de-CH")] {
            c.execute(
                "INSERT INTO record_annotations(record_id, field, value, created_by, created_at) \
                 VALUES (?1, ?2, ?3, 'user', ?4)",
                params![third, field, value, T0],
            )
            .unwrap();
        }
        c.execute(
            "UPDATE records SET importance = 0.99, lang = 'de-CH' WHERE id = ?1",
            [&third],
        )
        .unwrap();
    }
    w.mode("local");
    let p = local();
    Account::create(&w.db.writer(), "ollama", Billing::FreeLocal, None, T0).unwrap();
    // the third record is the only one left open for the model (no importance annotation of the step
    // exists for it yet, so the rules pass classifies it; its kind `praise` 0.6 is unsure)
    p.push_text(
        &answer(&[item(
            "r1",
            "praise",
            0.9,
            Some("Building"),
            0.9,
            None,
            0.0,
            "de",
            0.2,
        )]),
        300,
        40,
    );
    let st = w.classify(Some(&pass(&p)));
    assert!(st.protected >= 4, "{}", st.protected);

    // 1. kind and space stay; what the step would say stands next to it, not current
    let r = w.row("nein, nicht so");
    assert_eq!(
        (r.kind.as_deref(), r.space.as_deref(), r.space_conf),
        (Some("plan"), Some(home.as_str()), Some(1.0))
    );
    {
        let c = w.db.writer();
        let kinds = annotations(&c, &first, "kind");
        assert_eq!(
            kinds[0],
            ("plan".to_string(), None, "user".to_string(), true)
        );
        assert_eq!(kinds[1].0, "correction");
        assert_eq!((kinds[1].2.as_str(), kinds[1].3), ("rules", false));
        let spaces = annotations(&c, &first, "space");
        assert_eq!(spaces.len(), 1);
        assert_eq!(
            (spaces[0].0.as_str(), spaces[0].3),
            (building.as_str(), false),
            "AI would say Building"
        );
        // nothing of it is open for a model
        assert_eq!(queue(&c, &first), None);
    }
    // 2. the kind stays, the space is the step's to set
    let r = w.row("The merge queue keeps");
    assert_eq!(
        (r.kind.as_deref(), r.kind_by.as_deref()),
        (Some("decision"), Some("user"))
    );
    assert_eq!(r.space.as_deref(), Some(building.as_str()));
    // 3. importance and language stay, also when a model answered
    let r = w.row("perfekt");
    assert_eq!(
        (r.importance, r.lang.as_deref()),
        (Some(0.99), Some("de-CH"))
    );
    assert_eq!(
        (r.kind.as_deref(), r.kind_conf),
        (Some("praise"), Some(0.9))
    );
    let c = w.db.writer();
    let imp = annotations(&c, &third, "importance");
    assert_eq!(
        imp[0],
        ("0.9900".to_string(), None, "user".to_string(), true)
    );
    assert!(imp[1..].iter().all(|a| !a.3), "{imp:?}");
    assert_eq!(
        annotations(&c, &third, "lang").last().unwrap(),
        &("de".to_string(), None, "ai".to_string(), false)
    );
}

// ------------------------------------------------------------------------------- the job

fn claimed(w: &World, payload: &Value) -> String {
    let c = w.db.writer();
    let id = jobs::enqueue(
        &c,
        classify::STEP,
        payload,
        classify::PRIORITY,
        Some("classify"),
        T0,
    )
    .unwrap();
    let job = jobs::claim(&c, "test", T0).unwrap().unwrap();
    assert_eq!(job.id, id);
    id
}

fn job_state(w: &World, id: &str) -> (String, i64, Option<String>, Option<String>) {
    w.db.writer()
        .query_row(
            "SELECT status, attempts, error_code, error FROM jobs WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
}

#[test]
fn the_job_runs_in_batches_is_safe_to_stop_and_writes_one_run_per_run() {
    let w = world();
    let texts: Vec<String> = (1..=5)
        .map(|i| format!("Wie viele Fähren fahren am Tag {i}?"))
        .collect();
    let refs: Vec<(&str, &str)> = texts.iter().map(|t| ("user", t.as_str())).collect();
    let conv = w.add("claude_code", "j1", None, &refs);
    w.add(
        "claude_code",
        "j2",
        None,
        &[("user", "Wann ist Hochwasser?")],
    );

    // two records per transaction, one batch, then stopped from outside
    let mut run = ClassifyRun::new(&w.tok, None);
    run.scan_batch = 2;
    run.max_batches = 1;
    let st = classify_pending(&w.db, &w.clock, &run).unwrap();
    assert_eq!((st.todo, st.classified, st.stopped), (6, 2, true));
    let status: String = w.one("SELECT status FROM derivation_runs");
    assert_eq!(status, "partial");
    // the next run goes on where the first stopped; nothing is written twice
    run.max_batches = usize::MAX;
    run.scope = Scope::Conversation(conv.clone());
    let st = classify_pending(&w.db, &w.clock, &run).unwrap();
    assert_eq!(
        (st.todo, st.classified, st.stopped),
        (3, 3, false),
        "only the conversation asked for"
    );
    assert_eq!(w.one::<i64>("SELECT count(*) FROM derivation_runs"), 2);
    assert_eq!(
        w.one::<String>("SELECT scope_json FROM derivation_runs ORDER BY started_at DESC LIMIT 1"),
        json!({"conversation": conv}).to_string()
    );
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM record_annotations WHERE field = 'importance'"),
        5
    );

    // the job: the rest, progress, done
    let id = claimed(&w, &json!({}));
    let detail = classify::run_job(&w.db, &w.clock, &id, &w.tok, None).unwrap();
    assert_eq!(detail["classified"], 1);
    let (status, attempts, ..) = job_state(&w, &id);
    assert_eq!((status.as_str(), attempts), ("done", 0));
    assert_eq!(w.one::<f64>("SELECT progress FROM jobs"), 1.0);
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM derivation_runs WHERE job_id IS NOT NULL"),
        1
    );
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM record_annotations WHERE field = 'importance'"),
        6
    );

    // a job paused while it runs keeps its state; resumed, it finishes
    w.add(
        "claude_code",
        "j3",
        None,
        &[("user", "Wo liegt die Lotsenstation?")],
    );
    let id = claimed(&w, &json!({}));
    jobs::set_state(&w.db.writer(), &id, "pause").unwrap();
    classify::run_job(&w.db, &w.clock, &id, &w.tok, None).unwrap();
    assert_eq!(job_state(&w, &id).0, "paused");
    jobs::set_state(&w.db.writer(), &id, "resume").unwrap();
    jobs::claim(&w.db.writer(), "test", T0).unwrap().unwrap();
    classify::run_job(&w.db, &w.clock, &id, &w.tok, None).unwrap();
    assert_eq!(job_state(&w, &id).0, "done");
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM record_annotations WHERE field = 'importance'"),
        7
    );
    // a job for one conversation
    let conv = w.add(
        "claude_code",
        "j4",
        None,
        &[("user", "Was kostet die Überfahrt?")],
    );
    w.add("claude_code", "j5", None, &[("user", "Wer fährt heute?")]);
    let c = w.db.writer();
    let id = jobs::enqueue(
        &c,
        "classify",
        &json!({"conversation_id": conv}),
        classify::PRIORITY,
        None,
        T0,
    )
    .unwrap();
    jobs::claim(&c, "test", T0).unwrap().unwrap();
    drop(c);
    let detail = classify::run_job(&w.db, &w.clock, &id, &w.tok, None).unwrap();
    assert_eq!(
        (detail["todo"].clone(), detail["classified"].clone()),
        (json!(1), json!(1))
    );
    assert_eq!(w.row("Wer fährt").kind_conf, None);
}

#[test]
fn budget_set_up_and_provider_failures_leave_the_rules_result_and_a_waiting_job() {
    let w = world();
    let building = w.space("Building", None, "all", 0);
    let conv = w.add(
        "claude_code",
        "g1",
        None,
        &[("assistant", "The change log is replayed on start.")],
    );
    w.person_sets_space(&conv, &building);
    w.mode("api");
    let p = remote();

    // 1. no account for the provider: blocked, with the rules result stored
    let id = claimed(&w, &json!({}));
    let detail = classify::run_job(&w.db, &w.clock, &id, &w.tok, Some(&pass(&p))).unwrap();
    assert_eq!(detail["classified"], 1);
    let (status, _, code, error) = job_state(&w, &id);
    assert_eq!(
        (status.as_str(), code.as_deref()),
        ("blocked", Some("E_CLASSIFY_SETUP"))
    );
    assert_eq!(error.as_deref(), Some("No account is set up for anthropic"));
    let a = w.row("The change log");
    assert_eq!(
        (a.kind.as_deref(), a.kind_conf),
        (Some("answer"), Some(0.6))
    );
    assert_eq!(p.calls(), 0);

    // 2. a metered account without a monthly limit: waiting_budget, no attempt used up; a new record
    //    wakes the same job instead of queueing a second one
    Account::create(&w.db.writer(), "anthropic", Billing::Metered, None, T0).unwrap();
    w.add(
        "claude_code",
        "g1",
        None,
        &[("assistant", "The device clock is read once.")],
    );
    assert_eq!(
        classify::enqueue(&w.db.writer(), T0).unwrap(),
        id,
        "the blocked job is woken"
    );
    assert_eq!(job_state(&w, &id).0, "queued");
    jobs::claim(&w.db.writer(), "test", T0).unwrap().unwrap();
    let detail = classify::run_job(&w.db, &w.clock, &id, &w.tok, Some(&pass(&p))).unwrap();
    assert_eq!(
        (detail["classified"].clone(), detail["model_todo"].clone()),
        (json!(1), json!(2))
    );
    let (status, attempts, code, error) = job_state(&w, &id);
    assert_eq!(
        (status.as_str(), code.as_deref()),
        ("waiting_budget", Some("waiting_budget"))
    );
    assert_eq!(error.as_deref(), Some("Set a monthly limit to start"));
    assert_eq!(p.calls(), 0);
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM classify_queue WHERE state = 'pending'"),
        2
    );
    assert_eq!(
        w.row("The device clock").kind_conf,
        Some(0.6),
        "the rules pass ran all the same"
    );
    let first_attempts = attempts;

    // 3. the limit is set: the same job is woken; the provider fails → retry_wait, the queue waits
    w.db.writer()
        .execute("UPDATE ai_accounts SET monthly_cap = 20.0", [])
        .unwrap();
    assert_eq!(classify::enqueue(&w.db.writer(), T0).unwrap(), id);
    jobs::claim(&w.db.writer(), "test", T0).unwrap().unwrap();
    classify::run_job(&w.db, &w.clock, &id, &w.tok, Some(&pass(&p))).unwrap();
    let (status, attempts, code, _) = job_state(&w, &id);
    assert_eq!(
        (status.as_str(), code.as_deref()),
        ("retry_wait", Some("E_CLASSIFY_PROVIDER"))
    );
    assert_eq!(attempts, first_attempts + 1);
    assert_eq!(p.calls(), 1, "the fake had no answer: one failed request");
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM classify_queue WHERE state = 'pending'"),
        2
    );

    // 4. the provider answers: done
    p.push_text(
        &answer(&[
            item("r1", "fact", 0.9, None, 0.0, None, 0.0, "en", 0.5),
            item("r2", "fact", 0.9, None, 0.0, None, 0.0, "en", 0.5),
        ]),
        400,
        80,
    );
    w.db.writer()
        .execute("UPDATE jobs SET status = 'running' WHERE id = ?1", [&id])
        .unwrap();
    let detail = classify::run_job(&w.db, &w.clock, &id, &w.tok, Some(&pass(&p))).unwrap();
    assert_eq!(detail["answered"], 2);
    assert_eq!(job_state(&w, &id).0, "done");
    assert_eq!(w.row("The change log").kind.as_deref(), Some("fact"));
    // one derivation run per run of the job that wrote something
    assert_eq!(
        w.one::<i64>("SELECT count(*) FROM derivation_runs WHERE job_id IS NOT NULL"),
        4
    );
    // with nothing waiting, enqueue makes a new job, and only one
    let c = w.db.writer();
    let next = classify::enqueue(&c, T0).unwrap();
    assert_ne!(next, id);
    assert_eq!(classify::enqueue(&c, T0).unwrap(), next);
}

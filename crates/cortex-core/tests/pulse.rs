//! Pulse (`spec/12_pulse_dashboard.md`): every tile's number against an SQL reference query on an
//! invented record (12 tests 3, 8, 9, 10, 13, 18, 20), the minutely aggregate against the raw
//! tables, its retention and its bounded batches, and `usage_summary` with its sources.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::cast_possible_wrap,
    reason = "tests"
)]

use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::Db;
use cortex_core::ids::new_id;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::ledger::Ledger;
use cortex_core::llm::budget::{Account, Billing};
use cortex_core::pulse::{self, minutely, tiles, Pulse, Tile};
use cortex_core::record;
use rusqlite::{params, Connection};
use serde_json::{json, Value};

/// Thursday 3 December 2026, 09:00 UTC (10:00 in Zurich).
const T0: i64 = 1_796_288_400_000;
const MIN: i64 = 60_000;
const HOUR: i64 = 3_600_000;
const DAY: i64 = 86_400_000;

fn zurich() -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::get("Europe/Zurich").unwrap()
}

struct W {
    _dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
    n: std::cell::Cell<u32>,
}

fn world() -> W {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[9u8; 32]).unwrap();
    let clock = TestClock::new(T0 - 2 * MIN, 1);
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
    }
    W {
        _dir: dir,
        db,
        clock,
        n: std::cell::Cell::new(0),
    }
}

impl W {
    /// A Claude Code conversation whose messages claim the given times.
    fn conv(&self, ext: &str, times: &[i64]) -> String {
        let messages: Vec<NormMessage> = times
            .iter()
            .enumerate()
            .map(|(i, &t)| {
                let n = self.n.get() + 1;
                self.n.set(n);
                NormMessage {
                    external_id: format!("{ext}-m{n}"),
                    speaker: if i % 2 == 0 { "user" } else { "assistant" }.into(),
                    author: if i % 2 == 0 { "human" } else { "machine" }.into(),
                    claimed_at_ms: Some(t),
                    text: format!("message number {n} of {ext}"),
                    ..NormMessage::default()
                }
            })
            .collect();
        let conv = NormConversation {
            external_id: ext.to_string(),
            title: Some(format!("Conversation {ext}")),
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
        ingest::store_batch(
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
    fn exec(&self, sql: &str, p: impl rusqlite::Params) {
        self.db.writer().execute(sql, p).unwrap();
    }
    fn one<T: rusqlite::types::FromSql>(&self, sql: &str, p: impl rusqlite::Params) -> T {
        self.db
            .reader()
            .unwrap()
            .query_row(sql, p, |r| r.get(0))
            .unwrap()
    }
    fn account(&self, provider: &str, billing: Billing, cap: Option<f64>) -> String {
        Account::create(&self.db.writer(), provider, billing, cap, T0 - 40 * DAY)
            .unwrap()
            .id
    }
    #[allow(clippy::too_many_arguments, reason = "one usage row")]
    fn usage(
        &self,
        acc: &str,
        step: &str,
        model: &str,
        at: i64,
        tin: i64,
        cached: i64,
        cw: i64,
        tout: i64,
        usd: f64,
    ) {
        self.exec(
            "INSERT INTO ai_usage(account_id, step, model, tokens_in, tokens_cached, tokens_cache_write, tokens_out, cost_usd, at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![acc, step, model, tin, cached, cw, tout, usd, at],
        );
    }
    fn recall(&self, client: &str, at: i64, latency: i64, tokens: i64, lessons: usize) -> String {
        let id = new_id("rcl");
        let returned: Vec<Value> = (0..lessons)
            .map(|i| json!({"t": "lesson", "id": format!("les_{i}")}))
            .collect();
        self.exec(
            "INSERT INTO recall_log(id, client, channel, tool, returned, tokens, latency_ms, created_at)
             VALUES (?1, ?2, 'hook', 'hook:UserPromptSubmit', ?3, ?4, ?5, ?6)",
            params![id, client, Value::Array(returned).to_string(), tokens, latency, at],
        );
        for i in 0..lessons {
            self.exec(
                "INSERT INTO recall_items(recall_id, rank, object_type, object_id, section, score, tokens) VALUES (?1, ?2, 'lesson', ?3, 'LESSONS', 0.9, 10)",
                params![id, i64::try_from(i).unwrap(), format!("les_{i}")],
            );
        }
        id
    }
    fn snap(&self, now: i64) -> Pulse {
        pulse::snapshot(&self.db.reader().unwrap(), now, &zurich()).unwrap()
    }
}

fn tile<'a>(p: &'a Pulse, id: &str) -> &'a Tile {
    p.tiles.iter().find(|t| t.id == id).unwrap()
}

fn day0() -> i64 {
    tiles::day_start(T0, &zurich(), 0).unwrap()
}

fn month0() -> i64 {
    tiles::span(T0, &zurich()).unwrap().month
}

#[test]
fn the_page_has_the_eighteen_tiles_in_order_and_every_tile_names_its_source() {
    let w = world();
    let p = w.snap(T0);
    let ids: Vec<&str> = p.tiles.iter().map(|t| t.id).collect();
    assert_eq!(
        ids,
        [
            "TOKENS_TODAY",
            "SPEND_MONTH",
            "RECALL_LATENCY",
            "ACTIVITY_HEATMAP",
            "MEMORY_GROWTH",
            "CONTEXT_SAVED",
            "MISTAKES_AVOIDED",
            "SPEND_BY_AGENT",
            "INGEST_RATE",
            "LEDGER",
            "SESSIONS_LIVE",
            "TOOLS_TOP",
            "MODELS",
            "BRAIN_HEALTH",
            "CACHE_HIT",
            "RANGE",
            "BRIDGES",
            "TRANSFERS",
        ]
    );
    let mut units = 0;
    for t in &p.tiles {
        assert!(!t.source.is_empty(), "{} names its source", t.id);
        assert!(!t.calc.is_empty(), "{} says how its number is made", t.id);
        assert!(["1x1", "2x1", "2x2"].contains(&t.size), "{}", t.id);
        units += match t.size {
            "2x2" => 4,
            "2x1" => 2,
            _ => 1,
        };
        assert!(!t.spoken.is_empty(), "{} reads to VoiceOver", t.id);
    }
    assert_eq!(units, 36, "three full rows of twelve units, no holes");
    // an empty record: nothing invented, every empty tile says so in words
    for id in [
        "TOKENS_TODAY",
        "SPEND_MONTH",
        "SPEND_BY_AGENT",
        "CONTEXT_SAVED",
        "MISTAKES_AVOIDED",
        "RECALL_LATENCY",
        "CACHE_HIT",
        "TOOLS_TOP",
        "MODELS",
        "RANGE",
        "BRIDGES",
        "TRANSFERS",
    ] {
        let t = tile(&p, id);
        assert!(t.value.is_none(), "{id} has no number on an empty record");
        assert!(t.empty.is_some(), "{id} says why");
        assert_eq!(t.display, "—");
    }
    // spec 19 §3 tiles: honest "no data yet"
    for id in ["RANGE", "BRIDGES", "TRANSFERS"] {
        assert!(
            tile(&p, id)
                .empty
                .as_deref()
                .unwrap()
                .starts_with("No data yet"),
            "{id}"
        );
    }
}

#[test]
fn spend_month_matches_ai_usage_to_the_cent_and_a_used_limit_fills_the_bar_and_says_why() {
    let w = world();
    let acc = w.account("anthropic", Billing::Metered, Some(10.0));
    // amounts that do not add up evenly in binary
    let costs = [0.1, 0.2, 0.005, 3.333_333, 1.234_567, 0.015, 2.675];
    for (i, c) in costs.iter().enumerate() {
        w.usage(
            &acc,
            "classify",
            "claude-haiku-4-5",
            month0() + (i as i64) * HOUR,
            100,
            0,
            0,
            10,
            *c,
        );
    }
    // last month: not counted
    w.usage(
        &acc,
        "classify",
        "claude-haiku-4-5",
        month0() - HOUR,
        100,
        0,
        0,
        10,
        99.0,
    );
    let p = w.snap(T0);
    let t = tile(&p, "SPEND_MONTH");
    let reference: i64 = w.one(
        "SELECT CAST(round(sum(cost_usd) * 100) AS INTEGER) FROM ai_usage WHERE at >= ?1 AND at < ?2",
        params![month0(), tiles::span(T0, &zurich()).unwrap().next_month],
    );
    assert_eq!(t.data["cents"], json!(reference));
    assert_eq!(t.display, tiles::dollars(reference));
    assert_eq!(t.display, "$7.56");
    let used = t.data["used"].as_f64().unwrap();
    assert!((used - 0.756).abs() < 1e-9, "{used}");
    assert!(t.data["status"].is_null(), "below 80 % nothing is said");

    // the limit is reached: the bar is full and the status line explains the pause (12 test 13)
    w.usage(
        &acc,
        "ask",
        "claude-haiku-4-5",
        T0 - HOUR,
        100,
        0,
        0,
        10,
        2.5,
    );
    let p = w.snap(T0);
    let t = tile(&p, "SPEND_MONTH");
    assert_eq!(t.data["used"], json!(1.0));
    assert_eq!(t.data["state"], json!("paused"));
    let status = t.data["status"].as_str().unwrap();
    assert!(
        status.starts_with("The monthly AI limit is used up. AI work is paused until 1 Jan"),
        "{status}"
    );
    assert_eq!(t.note, status);
}

#[test]
fn tokens_models_cache_and_agents_match_their_sql() {
    let w = world();
    let a = w.account("anthropic", Billing::Metered, Some(50.0));
    let o = w.account("ollama", Billing::FreeLocal, None);
    w.usage(
        &a,
        "classify",
        "claude-haiku-4-5",
        day0() + 10 * MIN,
        1000,
        400,
        50,
        200,
        0.01,
    );
    w.usage(
        &a,
        "ask",
        "claude-sonnet-4-5",
        day0() + 20 * MIN,
        3000,
        0,
        0,
        900,
        0.05,
    );
    w.usage(
        &a,
        "mcp_ask",
        "claude-sonnet-4-5",
        day0() + 30 * MIN,
        500,
        500,
        0,
        100,
        0.02,
    );
    w.usage(
        &o,
        "classify",
        "llama3.1:8b",
        day0() + 40 * MIN,
        800,
        0,
        0,
        300,
        0.0,
    );
    // yesterday: in the 30-day tiles, not in today's
    w.usage(
        &a,
        "classify",
        "claude-haiku-4-5",
        day0() - 2 * HOUR,
        7000,
        1000,
        0,
        70,
        0.07,
    );
    let p = w.snap(T0);

    let t = tile(&p, "TOKENS_TODAY");
    let (tin, tout): (i64, i64) = w.db.reader().unwrap().query_row(
        "SELECT sum(tokens_in + tokens_cache_write), sum(tokens_out) FROM ai_usage WHERE at >= ?1 AND at <= ?2",
        params![day0(), T0],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).unwrap();
    assert_eq!(
        (
            t.data["in"].as_i64().unwrap(),
            t.data["out"].as_i64().unwrap()
        ),
        (tin, tout)
    );
    assert_eq!(t.value, Some((tin + tout) as f64));
    assert_eq!(t.display, tiles::tokens(tin + tout));
    let by = t.data["by_provider"].as_array().unwrap();
    assert_eq!(by.len(), 2);
    assert_eq!(by[0]["provider"], "anthropic");
    assert_eq!(by[0]["in"], json!(1000 + 50 + 3000 + 500));

    let t = tile(&p, "MODELS");
    let total: i64 = w.one(
        "SELECT sum(tokens_in + tokens_cache_write + tokens_out) FROM ai_usage WHERE at > ?1 AND at <= ?2",
        params![T0 - 30 * DAY, T0],
    );
    assert_eq!(t.data["total"], json!(total));
    let rows = t.data["rows"].as_array().unwrap();
    assert_eq!(rows[0]["model"], "claude-haiku-4-5");
    assert_eq!(rows[0]["tokens"], json!(1000 + 50 + 200 + 7000 + 70));
    assert_eq!(t.display, "3 models");

    let t = tile(&p, "CACHE_HIT");
    let (c, pr): (i64, i64) = w.db.reader().unwrap().query_row(
        "SELECT sum(tokens_cached), sum(tokens_in + tokens_cache_write) FROM ai_usage WHERE at > ?1 AND at <= ?2",
        params![T0 - 30 * DAY, T0],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).unwrap();
    assert_eq!(
        t.value,
        Some(((c as f64 / pr as f64) * 1000.0).round() / 10.0)
    );

    let t = tile(&p, "SPEND_BY_AGENT");
    let rows = t.data["rows"].as_array().unwrap();
    let agents: Vec<(&str, i64)> = rows
        .iter()
        .map(|r| (r["agent"].as_str().unwrap(), r["cents"].as_i64().unwrap()))
        .collect();
    assert_eq!(agents, [("CORTEX", 13), ("MCP clients", 2)]);
}

#[test]
fn recall_latency_and_context_saved_match_their_sql_and_the_estimate_is_marked() {
    let w = world();
    let lat = [
        12, 30, 45, 60, 75, 90, 110, 180, 250, 420, 900, 35, 40, 55, 65, 70, 80, 95, 100, 130,
    ];
    for (i, l) in lat.iter().enumerate() {
        w.recall(
            "claude-code",
            T0 - (i as i64 + 1) * 10 * MIN,
            *l,
            100 + i as i64,
            i % 3,
        );
    }
    // older than a day: not in the latency tile, but in the 30 days of CONTEXT_SAVED
    w.recall("cursor", T0 - 3 * DAY, 5_000, 777, 0);
    let p = w.snap(T0);
    let t = tile(&p, "RECALL_LATENCY");
    let r = w.db.reader().unwrap();
    let n: i64 = r
        .query_row(
            "SELECT count(*) FROM recall_log WHERE created_at > ?1 AND created_at <= ?2",
            params![T0 - DAY, T0],
            |r| r.get(0),
        )
        .unwrap();
    // nearest rank in SQL: the value at position ceil(p · n)
    let rank = |p: f64| -> i64 {
        r.query_row(
            "SELECT latency_ms FROM recall_log WHERE created_at > ?1 AND created_at <= ?2 ORDER BY latency_ms LIMIT 1 OFFSET ?3",
            params![T0 - DAY, T0, ((p * n as f64).ceil() as i64) - 1],
            |r| r.get(0),
        ).unwrap()
    };
    assert_eq!(t.data["p50"], json!(rank(0.5)));
    assert_eq!(t.data["p95"], json!(rank(0.95)));
    assert_eq!(t.display, format!("{} ms", rank(0.95)));
    let hist: i64 = t.data["hist"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .sum();
    assert_eq!(hist, n);
    let under25: i64 = r.query_row("SELECT count(*) FROM recall_log WHERE created_at > ?1 AND created_at <= ?2 AND latency_ms < 25", params![T0 - DAY, T0], |r| r.get(0)).unwrap();
    assert_eq!(t.data["hist"][0], json!(under25));

    let t = tile(&p, "CONTEXT_SAVED");
    let sum: i64 = r.query_row("SELECT sum(tokens) FROM recall_log WHERE created_at >= ?1 AND created_at <= ?2 AND tokens > 0", params![T0 - 30 * DAY, T0], |r| r.get(0)).unwrap();
    assert_eq!(t.value, Some(sum as f64));
    assert!(t.estimate, "12 test 10: marked as an estimate");
    assert!(
        t.calc.starts_with("≈ estimate"),
        "and it explains the calculation"
    );
    assert!(
        t.spoken.ends_with(", estimate"),
        "12 test 20: VoiceOver says estimate"
    );

    // the ticker shows recalls in the words of 12 §1
    let first = &p.ticker[0];
    assert_eq!(first.kind, "recall");
    assert_eq!(
        first.text,
        format!(
            "{} · Claude Code · recall · 0 entries · 12 ms",
            tiles::clock(T0 - 10 * MIN, &zurich())
        )
    );
}

#[test]
fn mistakes_avoided_shows_the_newest_replay_run_with_its_date() {
    let w = world();
    let p = w.snap(T0);
    assert_eq!(
        tile(&p, "MISTAKES_AVOIDED").empty.as_deref(),
        Some("No lesson replay run yet.")
    );
    let run = |id: &str, at: i64, metrics: Value| {
        w.exec(
            "INSERT INTO eval_runs(id, kind, config, metrics, status, started_at, finished_at) VALUES (?1, 'lesson_replay', '{}', ?2, 'done', ?3, ?3)",
            params![id, metrics.to_string(), at],
        );
    };
    run(
        "eval_old",
        T0 - 9 * DAY,
        json!({"metrics": {"F_without": 0.5, "F_with": 0.25, "mistakes_avoided": 0.5}}),
    );
    run(
        "eval_new",
        T0 - 2 * DAY,
        json!({"metrics": {"F_without": 0.53, "F_with": 0.07, "mistakes_avoided": 0.87}}),
    );
    // a recall bringing two lessons today
    w.recall("claude-code", T0 - MIN, 40, 50, 2);
    let p = w.snap(T0);
    let t = tile(&p, "MISTAKES_AVOIDED");
    let reference: f64 = w.one(
        "SELECT json_extract(metrics, '$.metrics.mistakes_avoided') FROM eval_runs WHERE kind = 'lesson_replay' ORDER BY finished_at DESC LIMIT 1",
        [],
    );
    assert_eq!(t.value, Some((reference * 1000.0).round() / 10.0));
    assert_eq!(t.display, "87%");
    assert_eq!(t.data["run"], "eval_new");
    assert_eq!(
        t.data["date"], "2026-12-01",
        "the date is in the tooltip (12 test 9)"
    );
    assert_eq!(t.data["lessons_today"], 2);
    // too few mistakes: no percentage (05 §20.1)
    run(
        "eval_newest",
        T0 - DAY,
        json!({"metrics": {"F_without": 0.05, "F_with": 0.0, "mistakes_avoided": 1.0}}),
    );
    let p = w.snap(T0);
    assert_eq!(
        tile(&p, "MISTAKES_AVOIDED").empty.as_deref(),
        Some("Too few mistakes to measure.")
    );
}

#[test]
fn the_heatmap_matches_the_sql_reference_of_hour_by_weekday() {
    let w = world();
    // entries over several weeks and hours (claimed times), and one older than 12 weeks
    let mut times = Vec::new();
    for d in 0..40 {
        for h in [7, 9, 13, 22] {
            if (d + h) % 3 != 0 {
                times.push(T0 - d * DAY - h * HOUR / 3);
            }
        }
    }
    w.conv("hm1", &times);
    w.conv("hm2", &[T0 - 100 * DAY, T0 - 100 * DAY + MIN]);
    let p = w.snap(T0);
    let t = tile(&p, "ACTIVITY_HEATMAP");
    let since = tiles::local_day(T0, &zurich(), 12 * 7 - 1).unwrap();
    let r = w.db.reader().unwrap();
    let mut st = r
        .prepare("SELECT weekday, hour, count(*) FROM records WHERE is_current = 1 AND hidden = 0 AND local_day >= ?1 GROUP BY weekday, hour")
        .unwrap();
    let mut reference = vec![vec![0i64; 24]; 7];
    let rows = st
        .query_map([&since], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .unwrap();
    for row in rows {
        let (wd, h, n) = row.unwrap();
        reference[usize::try_from(wd - 1).unwrap()][usize::try_from(h).unwrap()] = n;
    }
    let cells: Vec<Vec<i64>> = serde_json::from_value(t.data["cells"].clone()).unwrap();
    assert_eq!(cells, reference, "12 test 8");
    let total: i64 = reference.iter().flatten().sum();
    assert_eq!(t.value, Some(total as f64));
    let all: i64 = w.one("SELECT count(*) FROM records", []);
    assert_eq!(
        total,
        all - 2,
        "the entries older than 12 weeks are left out"
    );
    // six steps of brightness, the busiest hour at the top
    let levels: Vec<Vec<i64>> = serde_json::from_value(t.data["levels"].clone()).unwrap();
    let max = reference.iter().flatten().copied().max().unwrap();
    for (row, lrow) in reference.iter().zip(&levels) {
        for (&n, &l) in row.iter().zip(lrow) {
            assert!((0..6).contains(&l));
            assert_eq!(l == 0, n == 0);
            if n == max {
                assert_eq!(l, 5);
            }
        }
    }
}

#[test]
fn sessions_ledger_growth_health_and_tools_match_their_sql() {
    let w = world();
    // a live session (last message 4 minutes ago) and one resting since an hour
    let live = w.conv("live", &[T0 - 30 * MIN, T0 - 4 * MIN]);
    w.conv("old", &[T0 - 2 * HOUR, T0 - HOUR]);
    let p = w.snap(T0);
    let t = tile(&p, "SESSIONS_LIVE");
    let reference: i64 = w.one(
        "SELECT count(*) FROM conversations WHERE resting = 0 AND ended_at >= ?1",
        [T0 - 10 * MIN],
    );
    assert_eq!(t.value, Some(reference as f64));
    assert_eq!(reference, 1);
    let s = &t.data["sessions"][0];
    assert_eq!(s["id"], json!(live));
    assert_eq!(s["agent"], "Claude Code");
    assert_eq!(s["duration_ms"], json!(30 * MIN));

    let t = tile(&p, "LEDGER");
    let today: i64 = w.one(
        "SELECT count(*) FROM ledger_entries WHERE sealed_at >= ?1 AND sealed_at <= ?2",
        params![day0(), T0],
    );
    assert_eq!(t.value, Some(today as f64));
    let last: i64 = w.one("SELECT max(seq) FROM ledger_entries", []);
    assert_eq!(t.data["last_seq"], json!(last));

    // lessons, notes; tags and the inbox
    for (i, reviewed) in [1, 0, 1, 1].iter().enumerate() {
        w.exec(
            "INSERT INTO lessons(id, title, rule, severity, confidence, created_at, updated_at, created_by, reviewed)
             VALUES (?1, 't', 'Ask first', 'high', 0.8, ?2, ?2, 'ai', ?3)",
            params![new_id("les"), T0 - (i as i64) * 5 * DAY - HOUR, reviewed],
        );
    }
    w.exec(
        "INSERT INTO notes(id, title, slug, body_md, origin, created_at, updated_at, created_by) VALUES (?1, 'n', 'n', '', 'generated', ?2, ?2, 'ai')",
        params![new_id("note"), T0 - 40 * DAY],
    );
    w.exec(
        "INSERT INTO inbox_items(id, kind, created_at) VALUES (?1, 'conflict', ?2)",
        params![new_id("inb"), T0],
    );
    w.exec("INSERT INTO inbox_items(id, kind, status, created_at) VALUES (?1, 'conflict', 'resolved', ?2)", params![new_id("inb"), T0]);
    let tag = new_id("tag");
    w.exec(
        "INSERT INTO tags(id, name, created_by, created_at) VALUES (?1, 'x', 'user', ?2)",
        params![tag, T0],
    );
    let rec: String = w.one("SELECT id FROM records ORDER BY num LIMIT 1", []);
    w.exec("INSERT INTO taggings(tag_id, object_type, object_id, created_by, created_at) VALUES (?1, 'record', ?2, 'user', ?3)", params![tag, rec, T0]);
    // tool calls of MCP today, one yesterday, one of the CLI
    for tool in ["recall", "recall", "search", "lessons_for", "recall"] {
        w.exec("INSERT INTO tool_calls(surface, tool, status, created_at) VALUES ('mcp', ?1, 'ok', ?2)", params![tool, T0 - MIN]);
    }
    w.exec("INSERT INTO tool_calls(surface, tool, status, created_at) VALUES ('mcp', 'search', 'ok', ?1)", [day0() - MIN]);
    w.exec("INSERT INTO tool_calls(surface, tool, status, created_at) VALUES ('cli', 'search', 'ok', ?1)", [T0 - MIN]);

    let p = w.snap(T0);
    let t = tile(&p, "MEMORY_GROWTH");
    let lessons: Vec<i64> = serde_json::from_value(t.data["lessons"].clone()).unwrap();
    assert_eq!(lessons.len(), 30);
    assert_eq!(
        lessons[29],
        w.one::<i64>("SELECT count(*) FROM lessons WHERE merged_into IS NULL", [])
    );
    // at the end of each day: the lessons created before the next local midnight
    for back in 1..30i64 {
        let end = tiles::day_start(T0, &zurich(), back - 1).unwrap();
        let n: i64 = w.one("SELECT count(*) FROM lessons WHERE created_at < ?1", [end]);
        assert_eq!(
            lessons[usize::try_from(29 - back).unwrap()],
            n,
            "day -{back}"
        );
    }
    let notes: Vec<i64> = serde_json::from_value(t.data["notes"].clone()).unwrap();
    assert!(
        notes.iter().all(|&n| n == 1),
        "a note from 40 days ago counts every day"
    );
    assert_eq!(t.value, Some(5.0));

    let t = tile(&p, "BRAIN_HEALTH");
    let visible: i64 = w.one(
        "SELECT count(*) FROM records WHERE is_current = 1 AND hidden = 0",
        [],
    );
    assert_eq!(t.data["entries"], json!(visible));
    assert_eq!(t.data["tagged"], 1);
    assert_eq!(
        t.data["tags_pct"],
        json!(((1.0 / visible as f64) * 1000.0).round() / 10.0)
    );
    assert_eq!(t.data["review_pct"], json!(75.0));
    assert_eq!(t.data["inbox_open"], 1);

    let t = tile(&p, "TOOLS_TOP");
    assert_eq!(t.value, Some(5.0));
    assert_eq!(t.data["rows"][0], json!({"tool": "recall", "calls": 3}));
    assert_eq!(t.data["rows"].as_array().unwrap().len(), 3);

    // ticker: the new lessons and the import job are there, newest first
    assert!(p.ticker.windows(2).all(|w| w[0].at >= w[1].at));
}

#[test]
fn range_bridges_and_transfers_count_when_their_tables_have_rows() {
    let w = world();
    w.conv("r", &[T0 - DAY, T0 - DAY + MIN, T0 - DAY + 2 * MIN]);
    let recs: Vec<String> = {
        let r = w.db.reader().unwrap();
        let mut st = r.prepare("SELECT id FROM records ORDER BY num").unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    // the migration seeds the field taxonomy (V0036); this test uses its own three fields
    w.exec("DELETE FROM fields", []);
    w.exec(
        "INSERT INTO fields(id, name) VALUES (1, 'Software'), (2, 'Physics'), (3, 'Music')",
        [],
    );
    w.exec(
        "INSERT INTO record_fields(record_id, field_id, weight) VALUES (?1, 1, 1.0)",
        [&recs[0]],
    );
    w.exec(
        "INSERT INTO record_fields(record_id, field_id, weight) VALUES (?1, 2, 0.5), (?1, 1, 0.5)",
        [&recs[1]],
    );
    w.exec(
        "INSERT INTO record_fields(record_id, field_id, weight) VALUES (?1, 3, 0.005)",
        [&recs[2]],
    );
    w.exec(
        "INSERT INTO bridges(id, a_type, a_id, c_type, c_id, status, created_at, object_type, object_id, fields_json, strength, first_at)
         VALUES ('brg_1', 'record', ?1, 'record', ?2, 'candidate', ?3, 'conversation', 'conv_x', '[1,2]', 0.7, ?3),
                ('brg_2', 'record', ?2, 'record', ?1, 'candidate', ?3, 'note', 'note_x', '[1,3]', 0.9, ?3)",
        params![recs[0], recs[1], T0 - HOUR],
    );
    w.exec(
        "INSERT INTO transfers(id, from_field, to_field, from_seq, to_seq, similarity, gap_days, created_at)
         VALUES (?1, 2, 1, 1, 2, 0.85, 120, ?3), (?2, 1, 3, 2, 3, 0.9, 30, ?3)",
        params![new_id("trf"), new_id("trf"), T0],
    );
    let p = w.snap(T0);
    let t = tile(&p, "RANGE");
    // weights: Software 1.5, Physics 0.5, Music 0.005 → Music is under 1 %
    assert_eq!(t.value, Some(2.0));
    let shares = [1.5 / 2.005, 0.5 / 2.005, 0.005 / 2.005];
    let h: f64 = shares.iter().map(|p: &f64| -p * p.ln()).sum();
    let e = t.data["entropy"].as_f64().unwrap();
    assert!((e - h / 3f64.ln()).abs() < 1e-9);
    let t = tile(&p, "BRIDGES");
    assert_eq!(t.value, Some(2.0));
    assert_eq!(t.data["strongest"]["id"], "brg_2");
    let t = tile(&p, "TRANSFERS");
    assert_eq!(t.value, Some(2.0));
    assert_eq!(t.data["mean_gap_days"], json!(75.0));
}

#[test]
fn the_cli_text_and_the_json_carry_the_same_numbers_and_voiceover_reads_title_and_value() {
    let w = world();
    let acc = w.account("anthropic", Billing::Metered, Some(200.0));
    w.usage(
        &acc,
        "classify",
        "claude-haiku-4-5",
        T0 - HOUR,
        1234,
        0,
        0,
        567,
        1.239,
    );
    w.recall("claude-code", T0 - MIN, 33, 400, 1);
    w.conv("c", &[T0 - 3 * MIN]);
    let p = w.snap(T0);
    let v = serde_json::to_value(&p).unwrap();
    let text = tiles::text(&v);
    for t in &p.tiles {
        let line = text.lines().find(|l| l.starts_with(t.id)).unwrap();
        match &t.empty {
            Some(why) => assert!(line.ends_with(why.as_str()), "{line}"),
            None => assert!(line.contains(&t.display), "{line} has {}", t.display),
        }
        if t.estimate && t.empty.is_none() {
            assert!(line.ends_with("≈ estimate"));
        }
        // VoiceOver: title + value (+ estimate)
        assert_ne!(t.title, "Tile", "{} has a plain-English title", t.id);
        assert!(
            t.spoken.starts_with(&format!("{}: ", t.title)),
            "{}",
            t.spoken
        );
        if t.empty.is_none() {
            assert!(t.spoken.contains(&t.display));
        }
    }
    assert!(
        text.contains("SPEND_MONTH       $1.24  of $200.00 limit"),
        "{text}"
    );
    assert_eq!(v["hero"]["tokens_today"], json!(1234 + 567));
}

#[test]
fn the_minutely_job_matches_the_raw_tables_minute_by_minute() {
    let w = world();
    let a = w.account("anthropic", Billing::Metered, Some(10.0));
    let now = T0 + 37_000; // inside the minute T0
                           // usage and recalls in minutes before now, and some in the current minute (not yet)
    for i in 0..30i64 {
        w.usage(
            &a,
            "classify",
            "m",
            T0 - i * 7 * MIN - 5_000,
            10 + i,
            0,
            3,
            7,
            0.001 * i as f64,
        );
        w.recall("claude-code", T0 - i * 3 * MIN - 1_000, 20 + i * 5, 10, 0);
    }
    w.usage(&a, "classify", "m", T0 + 5_000, 99, 0, 0, 1, 0.5);
    w.conv("ses", &[T0 - 50 * MIN, T0 - 20 * MIN]);
    let run = minutely::run(&w.db, now).unwrap();
    assert_eq!(run.until, T0);
    {
        let r = w.db.reader().unwrap();
        // tokens and cost per minute
        let mut st = r.prepare(
        "SELECT (at / 60000) * 60000 AS m, sum(tokens_in + tokens_cache_write), sum(tokens_out), CAST(round(sum(cost_usd) * 100) AS INTEGER)
           FROM ai_usage WHERE at < ?1 GROUP BY m ORDER BY m",
    ).unwrap();
        let raw: Vec<(i64, i64, i64, i64)> = st
            .query_map([T0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(raw.len(), 30);
        for (m, tin, tout, cents) in &raw {
            let got: (i64, i64, i64) = r.query_row("SELECT tokens_in, tokens_out, cost_minor FROM pulse_minutely WHERE minute_at = ?1", [m], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
            assert_eq!(got, (*tin, *tout, *cents), "minute {m}");
        }
        let in_current: i64 = r
            .query_row(
                "SELECT count(*) FROM pulse_minutely WHERE minute_at >= ?1",
                [T0],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(in_current, 0, "the current minute waits until it is full");
        // recalls and their p95 per minute
        let mut st = r.prepare("SELECT (created_at / 60000) * 60000 AS m, count(*), max(latency_ms) FROM recall_log WHERE created_at < ?1 GROUP BY m").unwrap();
        let raw: Vec<(i64, i64, i64)> = st
            .query_map([T0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for (m, n, max) in raw {
            let got: (i64, Option<i64>) = r
                .query_row(
                    "SELECT recalls, recall_p95_ms FROM pulse_minutely WHERE minute_at = ?1",
                    [m],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(
                got,
                (n, Some(max)),
                "one recall a minute: p95 is the recall itself"
            );
        }
        // records by the minute they were sealed in
        let mut st = r
            .prepare("SELECT (sealed_at / 60000) * 60000 AS m, count(*) FROM records GROUP BY m")
            .unwrap();
        let raw: Vec<(i64, i64)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_ne!(raw.len(), 0);
        for (m, n) in &raw {
            let got: i64 = r
                .query_row(
                    "SELECT records_ingested FROM pulse_minutely WHERE minute_at = ?1",
                    [m],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(got, *n);
        }
        // the session counts in each of its minutes
        let live: i64 = r
            .query_row(
                "SELECT count(*) FROM pulse_minutely WHERE sessions_live = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            live, 31,
            "from its first to its last message, both minutes included"
        );
        // estimates stay empty: no sourced factors (12 §3)
        let energy: i64 = r.query_row("SELECT count(*) FROM pulse_minutely WHERE energy_mwh IS NOT NULL OR water_ul IS NOT NULL OR co2_mg IS NOT NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(energy, 0);
    }

    // running again changes nothing (records are not counted twice; minutes are recomputed)
    let before: Vec<(i64, i64, i64, i64)> = dump(&w.db.reader().unwrap());
    let again = minutely::run(&w.db, now + 1_000).unwrap();
    assert_eq!(again.records, 0);
    assert_eq!(dump(&w.db.reader().unwrap()), before);

    // usage written late for a finished minute (an imported history) is counted on the next run
    w.usage(&a, "classify", "m", T0 - 3 * DAY + 30_000, 5, 0, 0, 6, 0.04);
    minutely::run(&w.db, now + 2_000).unwrap();
    let late: (i64, i64, i64) =
        w.db.reader()
            .unwrap()
            .query_row(
                "SELECT tokens_in, tokens_out, cost_minor FROM pulse_minutely WHERE minute_at = ?1",
                [T0 - 3 * DAY],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
    assert_eq!(late, (5, 6, 4));

    // a minute later the current minute is in, and the ingest tile reads it
    let later = minutely::run(&w.db, T0 + MIN + 2_000).unwrap();
    assert_eq!(later.from, T0 - minutely::OVERLAP_MS);
    let got: i64 = w.one(
        "SELECT tokens_in FROM pulse_minutely WHERE minute_at = ?1",
        [T0],
    );
    assert_eq!(got, 99);
    let p = w.snap(T0 + MIN + 2_000);
    let t = tile(&p, "INGEST_RATE");
    let bars: Vec<i64> = serde_json::from_value(t.data["bars"].clone()).unwrap();
    let reference: i64 = w.one(
        "SELECT count(*) FROM records WHERE sealed_at >= ?1 AND sealed_at < ?2",
        params![T0 + MIN - 60 * MIN, T0 + MIN],
    );
    assert_eq!(bars.iter().sum::<i64>(), reference);
    assert_eq!(t.data["total"], json!(reference));
}

fn dump(c: &Connection) -> Vec<(i64, i64, i64, i64)> {
    let mut st = c
        .prepare("SELECT minute_at, tokens_in, recalls, records_ingested FROM pulse_minutely ORDER BY minute_at")
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn the_minutely_job_keeps_thirteen_months_and_cleans_up_its_own_rows() {
    let w = world();
    let a = w.account("anthropic", Billing::Metered, Some(10.0));
    let keep = minutely::retention_start(T0).unwrap();
    assert_eq!(
        keep,
        "2025-11-03T09:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond()
    );
    w.usage(&a, "x", "m", keep - DAY, 5, 0, 0, 5, 0.0);
    w.usage(&a, "x", "m", keep + DAY, 5, 0, 0, 5, 0.0);
    // an old row from before (as if written 14 months ago)
    w.exec(
        "INSERT INTO pulse_minutely(minute_at, tokens_in) VALUES (?1, 1)",
        [keep - 30 * DAY],
    );
    let r = minutely::run(&w.db, T0).unwrap();
    assert_eq!(
        r.from, keep,
        "a first run fills from the start of the 13 months"
    );
    assert_eq!(r.pruned, 1);
    let old: i64 = w.one(
        "SELECT count(*) FROM pulse_minutely WHERE minute_at < ?1",
        [keep],
    );
    assert_eq!(old, 0);
    let kept: i64 = w.one(
        "SELECT count(*) FROM pulse_minutely WHERE minute_at = ?1",
        [minutely::minute_of(keep + DAY)],
    );
    assert_eq!(kept, 1);
    // jobs: the queue holds one waiting run at most; done runs older than an hour go
    let j1 = minutely::enqueue(&w.db.writer(), T0).unwrap();
    let j2 = minutely::enqueue(&w.db.writer(), T0 + 1).unwrap();
    assert_eq!(j1, j2);
    w.exec(
        "UPDATE jobs SET status = 'done', finished_at = ?2 WHERE id = ?1",
        params![j1, T0 - 2 * HOUR],
    );
    let j3 = minutely::enqueue(&w.db.writer(), T0 + 2).unwrap();
    assert_ne!(j1, j3);
    minutely::run(&w.db, T0 + 3).unwrap();
    let left: i64 = w.one(
        "SELECT count(*) FROM jobs WHERE type = 'pulse_minutely'",
        [],
    );
    assert_eq!(left, 1, "the old done run is gone, the waiting one stays");
}

#[test]
fn the_minutely_job_counts_records_in_bounded_batches() {
    let w = world();
    // more records than one batch (a batch of 7 here; 20,000 in the service)
    let times: Vec<i64> = (0..30).map(|i| T0 - 3 * HOUR + i * 20_000).collect();
    w.conv("many", &times);
    let n: i64 = w.one("SELECT count(*) FROM records", []);
    let r = minutely::run_batched(&w.db, T0, 7).unwrap();
    assert_eq!(r.records, u64::try_from(n).unwrap());
    let sum: i64 = w.one("SELECT sum(records_ingested) FROM pulse_minutely", []);
    assert_eq!(sum, n);
    let cursor: Value = cortex_core::db::get_setting(&w.db.reader().unwrap(), minutely::CURSOR_KEY)
        .unwrap()
        .unwrap();
    let max: i64 = w.one("SELECT max(num) FROM records", []);
    assert_eq!(cursor["record_num"], json!(max));
    // ten minutes of entries: each minute holds what was sealed in it
    let minutes: i64 = w.one(
        "SELECT count(*) FROM pulse_minutely WHERE records_ingested > 0",
        [],
    );
    let reference: i64 = w.one("SELECT count(DISTINCT sealed_at / 60000) FROM records", []);
    assert_eq!(minutes, reference);
}

#[test]
fn usage_summary_names_its_sources_and_has_no_number_without_a_sourced_factor() {
    let w = world();
    let a = w.account("anthropic", Billing::Metered, Some(10.0));
    w.usage(
        &a,
        "classify",
        "claude-haiku-4-5",
        T0 - HOUR,
        100,
        20,
        5,
        40,
        0.125,
    );
    w.usage(
        &a,
        "mcp_ask",
        "claude-sonnet-4-5",
        T0 - 3 * DAY,
        300,
        0,
        0,
        60,
        0.3,
    );
    w.recall("claude-code", T0 - MIN, 30, 123, 0);
    let r = w.db.reader().unwrap();
    let today = pulse::usage_summary(&r, "today", T0, &zurich()).unwrap();
    assert_eq!(today["tokens"]["total"], json!(100 + 5 + 40));
    assert_eq!(today["cost"]["cents"], json!(13));
    assert_eq!(today["recall"]["tokens_handed_over"], json!(123));
    let week = pulse::usage_summary(&r, "week", T0, &zurich()).unwrap();
    assert_eq!(week["tokens"]["in"], json!(400));
    assert_eq!(
        week["by_agent"],
        json!([{"agent": "CORTEX", "cost_cents": 13, "calls": 1}, {"agent": "MCP clients", "cost_cents": 30, "calls": 1}])
    );
    let e = &week["estimates"];
    assert!(e["energy_wh"].is_null() && e["water_ml"].is_null() && e["co2_g"].is_null());
    assert_eq!(e["status"], "no reliable estimate");
    assert!(e["sources"]
        .as_str()
        .unwrap()
        .contains("pricing_energy.json"));
    for k in ["tokens", "cost", "agents", "recall", "estimates"] {
        assert!(week["sources"][k].is_string(), "source of {k}");
    }
    assert!(pulse::usage_summary(&r, "decade", T0, &zurich()).is_err());
}

/// 12 test 1: Pulse opens in < 400 ms with 13 months of data and a million entries. Run on a
/// release build: `cargo test --release -p cortex-core --test pulse -- --ignored --nocapture`.
#[test]
#[ignore = "fills a million entries; run on a release build"]
fn a_million_entries_and_thirteen_months_open_fast() {
    let w = world();
    w.conv("seed", &[T0 - DAY]);
    let a = w.account("anthropic", Billing::Metered, Some(100.0));
    let keep = minutely::retention_start(T0).unwrap();
    let t = std::time::Instant::now();
    {
        let mut c = w.db.writer();
        let tx = c.transaction().unwrap();
        let src: String = tx
            .query_row("SELECT id FROM sources LIMIT 1", [], |r| r.get(0))
            .unwrap();
        // one million entries spread over 13 months (straight SQL: the importer would take hours)
        tx.execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1000000)
             INSERT INTO records(id, source_id, speaker, author, text, sealed_at, created_at, claimed_at, created_tz_min, tz_source,
                                 local_day, hour, weekday, verified, token_count, char_count, hash, text_fp, ledger_seq)
             SELECT printf('rec_%026d', i), ?1, 'user', 'human', 'x', ?2 + i * 34000, ?2 + i * 34000, ?2 + i * 34000, 60, 'device',
                    date((?2 + i * 34000) / 1000, 'unixepoch'), ((?2 + i * 34000) / 3600000) % 24,
                    ((CAST(strftime('%w', (?2 + i * 34000) / 1000, 'unixepoch') AS INTEGER) + 6) % 7) + 1, 0, 1, 1,
                    randomblob(32), randomblob(16), 1 FROM n",
            params![src, keep],
        )
        .unwrap();
        for i in 0..200_000i64 {
            tx.execute(
                "INSERT INTO ai_usage(account_id, step, model, tokens_in, tokens_out, cost_usd, at) VALUES (?1, 'classify', 'm', 100, 10, 0.001, ?2)",
                params![a, keep + i * 170_000],
            )
            .unwrap();
            if i % 2 == 0 {
                tx.execute(
                    "INSERT INTO recall_log(id, client, channel, tool, latency_ms, tokens, created_at) VALUES (printf('rcl_%026d', ?1), 'claude-code', 'hook', 'recall', 40, 100, ?2)",
                    params![i, keep + i * 170_000],
                )
                .unwrap();
            }
        }
        tx.commit().unwrap();
    }
    eprintln!("filled in {:?}", t.elapsed());
    let t = std::time::Instant::now();
    minutely::run(&w.db, T0).unwrap();
    eprintln!("minutely backfill of 13 months in {:?}", t.elapsed());
    let rows: i64 = w.one("SELECT count(*) FROM pulse_minutely", []);
    eprintln!("{rows} minute rows");
    for _ in 0..3 {
        let t = std::time::Instant::now();
        let p = w.snap(T0);
        let ms = t.elapsed().as_millis();
        eprintln!("snapshot in {ms} ms, {} tiles", p.tiles.len());
        assert!(ms < 400, "Pulse opens in < 400 ms (12 test 1): {ms} ms");
    }
}

/// Screenshots and the demo film of Pulse need AI usage, which no service writes yet (no language
/// model is wired in). This puts invented rows into an invented development record — never a real
/// one — marked as demo rows: an account `acc_…` of provider `demo`, eval run `eval_demo_seed` with
/// `{"demo": true}`. Run with the service stopped:
/// `CORTEX_PULSE_SEED_HOME=<worktree>/target/pl cargo test -p cortex-core --test pulse -- --ignored seed_demo`
/// (or a record under /tmp, as `scripts/p5_record.sh seed` makes).
#[test]
#[ignore = "writes invented demo rows into the development record named by CORTEX_PULSE_SEED_HOME"]
fn seed_demo_usage_into_a_development_record() {
    let Some(home) = std::env::var_os("CORTEX_PULSE_SEED_HOME") else {
        return;
    };
    let home = std::path::PathBuf::from(home);
    // only an invented development record: under target/ or a temporary folder, never the real one
    assert!(
        (home.components().any(|c| c.as_os_str() == "target")
            || home.starts_with("/tmp")
            || home.starts_with("/private/tmp"))
            && !home.to_string_lossy().contains("Application Support"),
        "only a development record under target/ or /tmp"
    );
    let rec = cortex_core::Record::open(
        Some(&home),
        &cortex_core::keys::KeySource::File,
        &cortex_core::clock::SystemClock,
    )
    .unwrap();
    let now = cortex_core::clock::SystemClock.now_ms();
    let w = rec.db.writer();
    let acc = Account::create(&w, "demo", Billing::Metered, Some(50.0), now - 40 * DAY)
        .unwrap()
        .id;
    let models = ["claude-haiku-4-5", "claude-sonnet-4-5", "llama3.1:8b"];
    let steps = [
        "classify",
        "detect_lessons",
        "extract_conv",
        "ask",
        "mcp_ask",
        "write_notes",
    ];
    // 30 days, a few calls an hour in the working hours, more today
    let mut k = 0i64;
    for d in 0..30i64 {
        for h in 8..20i64 {
            for c in 0..=((d + h) % 3) {
                k += 1;
                let at = now - d * DAY - (h - 8) * HOUR - c * 7 * MIN - 60_000;
                if at > now {
                    continue;
                }
                let m = models[usize::try_from(k % 3).unwrap()];
                let step = steps[usize::try_from(k % 6).unwrap()];
                let tin = 800 + (k * 37) % 2400;
                let tout = 120 + (k * 13) % 600;
                let cached = if k % 4 == 0 { tin / 2 } else { 0 };
                let usd = if m.starts_with("llama") {
                    0.0
                } else {
                    (tin as f64 * 1.0e-6 + tout as f64 * 5.0e-6)
                        * if m.contains("sonnet") { 3.0 } else { 1.0 }
                };
                w.execute(
                    "INSERT INTO ai_usage(account_id, step, model, tokens_in, tokens_cached, tokens_out, cost_usd, at, duration_ms) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                    params![acc, step, m, tin, cached, tout, usd, at, 900 + k % 700],
                )
                .unwrap();
            }
        }
    }
    for (i, tool) in [
        "recall",
        "lessons_for",
        "recall",
        "search",
        "recall",
        "get_note",
        "lessons_for",
        "recall",
        "timeline",
    ]
    .iter()
    .enumerate()
    {
        for j in 0..(3 + i64::try_from(i).unwrap() % 4) {
            w.execute(
                "INSERT INTO tool_calls(surface, tool, status, latency_ms, created_at) VALUES ('mcp', ?1, 'ok', 40, ?2)",
                params![tool, now - (i64::try_from(i).unwrap() * 11 + j * 3) * MIN],
            )
            .unwrap();
        }
    }
    w.execute(
        "INSERT OR REPLACE INTO eval_runs(id, kind, config, metrics, status, started_at, finished_at) VALUES ('eval_demo_seed', 'lesson_replay', '{\"demo\": true}', ?1, 'done', ?2, ?2)",
        params![json!({"demo": true, "metrics": {"F_without": 0.53, "F_with": 0.07, "mistakes_avoided": 0.87}}).to_string(), now - 2 * DAY],
    )
    .unwrap();
    eprintln!("seeded {k} usage rows");
}

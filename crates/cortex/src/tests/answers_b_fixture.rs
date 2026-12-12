//! The record behind the number tests of the ANSWERS views 6.10–6.17 (phase-5 acceptance: every
//! number a view shows is checked against an SQL reference query).
//!
//! An invented record is built through the real write path (ledger, day blocks, seals, a chain
//! check) with the real schema; then the canvas snapshot (`viz::snapshot`, exactly as
//! `/api/viz/snapshot` frames it), the two routes of `answers_b_api` and the reference numbers —
//! each from a plain SQL query on the same database — are compared with the files in
//! `app/src/canvas/answers/fixture/`. The page's test (`answersB.test.ts`) lays those columns out with
//! the worker's code and checks every number against `refs.json`. `CORTEX_WRITE_FIXTURES=1` writes
//! the files instead of comparing them.

use super::{directions_data, seals_data, VISIBLE};
use cortex_core::clock::TestClock;
use cortex_core::db::Db;
use cortex_core::ledger::Ledger;
use cortex_core::record::{self, NewRecord};
use cortex_core::{verify, viz};
use rusqlite::{params, Connection, TransactionBehavior};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

const DAY: i64 = 86_400_000;
/// 2026-06-26 08:00 UTC: the day the history is imported; live entries follow for 20 days.
const IMPORT_AT: i64 = 1_782_460_800_000;
/// 2024-03-04 00:00 UTC: the oldest claimed date.
const HISTORY_FROM: i64 = 1_709_510_400_000;
/// "Now" of the Quiet view in the tests: 2026-07-20 12:00 UTC.
pub const QUIET_NOW: i64 = 1_784_548_800_000;

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn id(prefix: &str, i: usize, width: usize) -> String {
    format!("{prefix}{i:0width$}")
}

const SPACES: [(&str, &str); 4] = [
    ("Work", "#7B5CFF"),
    ("Studio", "#FF4FD8"),
    ("Research", "#4CFF9A"),
    ("Home", "#E6E6F0"),
];
/// project name, space (index or none), active from / to (days after `HISTORY_FROM`)
const PROJECTS: [(&str, Option<usize>, i64, i64); 9] = [
    ("Atlas", Some(0), 0, 830),
    ("Harbor", Some(0), 120, 470),
    ("Pebble", Some(1), 40, 300),
    ("Lantern", Some(1), 380, 840),
    ("Quarry", Some(2), 0, 210),
    ("Meridian", Some(2), 500, 843),
    ("Garden", Some(3), 200, 640),
    ("Kettle", None, 600, 843),
    ("Orbit", Some(0), 700, 843),
];
const KINDS: [Option<&str>; 8] = [
    None,
    Some("question"),
    Some("answer"),
    Some("code"),
    Some("error"),
    Some("idea"),
    Some("plan"),
    Some("decision"),
];

/// What the invented entries say: a plain sentence from two parts, so no picture or film shows
/// "fixture entry 40 of session 1" (phase-5 critic A, item 13). The serial goes only into the
/// fingerprint text, which is never shown.
const OPENERS: [&str; 16] = [
    "Moved the sync check",
    "Tried a smaller batch size",
    "Asked why the import stalls",
    "Wrote down the pricing idea",
    "Split the reading notes",
    "Fixed the date parser",
    "Planned the client call",
    "Compared two layouts",
    "Logged the failing build",
    "Answered the schema question",
    "Sketched the onboarding page",
    "Checked the backup restore",
    "Drafted the weekly summary",
    "Measured the cold start",
    "Renamed the export folder",
    "Reviewed the survey answers",
];
const DETAILS: [&str; 13] = [
    "before the weekend",
    "after the long pause",
    "with the new test data",
    "for the second time",
    "on the old laptop",
    "while waiting for review",
    "together with the notes",
    "and it held",
    "but it is still slow",
    "with fewer steps",
    "for the demo",
    "against last month",
    "in the quiet hour",
];

fn sentence(serial: usize) -> String {
    let a = OPENERS[serial % OPENERS.len()];
    let b = DETAILS[(serial / OPENERS.len() + serial * 7) % DETAILS.len()];
    format!("{a} {b}.")
}

/// The ideas of the Directions view and the dead ends: invented, but worded like a person's.
const IDEAS: [&str; 8] = [
    "What if the sync runs only on Wi-Fi",
    "What if notes sort themselves by project",
    "What if the export keeps one file per day",
    "What if pricing were per seat",
    "What if the reader saves highlights as cards",
    "What if quiet hours pause all reminders",
    "What if the backup checks itself every night",
    "What if the import skips duplicates by date",
];
const DEAD_ENDS: [&str; 3] = [
    "Polling every minute drained the battery",
    "One big file per year was too slow to open",
    "Sorting by colour alone hid the dates",
];

/// Key of the fixture record (`dev.key` of a record folder written by `write_fixture_home`).
const KEY: [u8; 32] = [9u8; 32];

struct Built {
    _dir: tempfile::TempDir,
    db: Db,
}

#[allow(
    clippy::too_many_lines,
    clippy::unwrap_used,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    reason = "test fixture"
)]
fn build() -> Built {
    let dir = tempfile::tempdir().unwrap();
    let db = build_at(&dir.path().join("cortex.db"), &KEY);
    Built { _dir: dir, db }
}

#[allow(
    clippy::too_many_lines,
    clippy::unwrap_used,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    reason = "test fixture"
)]
fn build_at(path: &std::path::Path, key: &[u8; 32]) -> Db {
    let db = Db::open(path, key).unwrap();
    let clock = TestClock::new(IMPORT_AT, 1_000);
    let mut rng = Lcg(0xC0C7E);
    {
        let mut w = db.writer();
        let tx = w
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&tx, "dev_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD", None)
            .unwrap();
        for (k, (kind, label)) in [
            ("claude_code", "Claude Code"),
            ("chatgpt_export", "ChatGPT export"),
            ("quick_capture", "Quick capture"),
        ]
        .iter()
        .enumerate()
        {
            tx.execute(
                "INSERT INTO sources(id, kind, label, status, created_at) VALUES (?1, ?2, ?3, 'active', ?4)",
                params![id("src_", k, 26), kind, label, IMPORT_AT],
            )
            .unwrap();
        }
        for (k, (name, color)) in SPACES.iter().enumerate() {
            tx.execute(
                "INSERT INTO spaces(id, name, slug, color, created_by, created_at) VALUES (?1, ?2, ?3, ?4, 'user', ?5)",
                params![id("spc_", k, 26), name, name.to_lowercase(), color, IMPORT_AT],
            )
            .unwrap();
        }
        for (k, (name, space, _, _)) in PROJECTS.iter().enumerate() {
            tx.execute(
                "INSERT INTO projects(id, name, slug, space_id, created_by, created_at) VALUES (?1, ?2, ?3, ?4, 'user', ?5)",
                params![id("prj_", k, 26), name, name.to_lowercase(), space.map(|s| id("spc_", s, 26)), IMPORT_AT],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    // the history: 60 conversations, each inside its project's active window
    let mut serial = 0_usize;
    {
        let mut w = db.writer();
        let tx = w
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let l = Ledger::load(&tx, &clock).unwrap();
        for conv in 0..60_usize {
            let p = conv % PROJECTS.len();
            let (_, space, from, to) = PROJECTS[p];
            let start_day = from + (rng.below(u64::try_from(to - from).unwrap_or(1)) as i64);
            let start = HISTORY_FROM + start_day * DAY + (rng.below(20 * 60) as i64) * 60_000;
            let cid = id("conv_", conv, 26);
            // project-bound conversations are Claude Code sessions, the rest ChatGPT
            let unbound = conv % 7 == 3;
            let src = id("src_", usize::from(unbound), 26);
            let n = 8 + rng.below(28) as usize;
            tx.execute(
                "INSERT INTO conversations(id, source_id, conv_key, title, started_at, started_tz_min, ended_at,
                                           project_id, space_id, message_count)
                 VALUES (?1, ?2, ?3, ?4, ?5, 60, ?6, ?7, ?8, ?9)",
                params![
                    cid,
                    src,
                    format!("fixture:{conv}"),
                    format!("Session {conv}"),
                    start,
                    start + (n as i64) * 7 * 60_000,
                    (!unbound).then(|| id("prj_", p, 26)),
                    space.filter(|_| !unbound).map(|s| id("spc_", s, 26)),
                    n as i64
                ],
            )
            .unwrap();
            let mut at = start;
            for pos in 0..n {
                at += (1 + rng.below(25) as i64) * 60_000;
                let roll = rng.below(20);
                let (speaker, author) = match (pos % 2, roll) {
                    (0, 19) => ("other", "quoted"),
                    (0, _) => ("user", "human"),
                    (_, 0..=3) => ("machine", "machine"),
                    _ => ("assistant", "machine"),
                };
                let kind = KINDS[rng.below(KINDS.len() as u64) as usize];
                let reaction = (speaker == "assistant")
                    .then(|| match rng.below(10) {
                        0..=3 => Some("kept"),
                        4 => Some("revised"),
                        5 => Some("followed"),
                        6 | 7 => Some("rejected"),
                        _ => None,
                    })
                    .flatten();
                serial += 1;
                let r = NewRecord {
                    source_id: src.clone(),
                    source_kind: if unbound {
                        "chatgpt_export"
                    } else {
                        "claude_code"
                    }
                    .into(),
                    dedupe_key: format!("h{serial}"),
                    conversation_id: Some(cid.clone()),
                    position: pos as i64,
                    speaker: speaker.into(),
                    author: author.into(),
                    actor: (author == "machine").then(|| "import:claude_code".to_string()),
                    kind: kind.map(str::to_string),
                    text: sentence(serial),
                    text_for_fp: format!("{} #{serial} {conv}", sentence(serial)),
                    claimed_at_ms: Some(at),
                    reaction: reaction.map(|x| (x.to_string(), 0.9, "rules".to_string())),
                    meta: json!({}),
                    // every 41st entry is hidden by a rule: it must not count anywhere
                    hidden_reason: serial.is_multiple_of(41).then(|| "exclusion".to_string()),
                    ..NewRecord::default()
                };
                let (rid, _) = record::write_record(&tx, &l, &r).unwrap();
                // classification: most entries take their conversation's space and project
                let keep = rng.below(10);
                tx.execute(
                    "UPDATE records SET space_id = ?2, project_id = ?3 WHERE id = ?1",
                    params![
                        rid,
                        if keep < 8 {
                            space.filter(|_| !unbound).map(|s| id("spc_", s, 26))
                        } else {
                            None
                        },
                        if keep < 9 && !unbound {
                            Some(id("prj_", p, 26))
                        } else {
                            None
                        }
                    ],
                )
                .unwrap();
            }
        }
        // one conversation is "Not mine": none of it may count
        tx.execute(
            "UPDATE conversations SET not_mine = 1, not_mine_at = ?2 WHERE id = ?1",
            params![id("conv_", 11, 26), IMPORT_AT],
        )
        .unwrap();
        tx.commit().unwrap();
    }
    // twenty days of live notes, a block sealed every night
    for d in 0..21_i64 {
        clock.set(IMPORT_AT + d * DAY + 3_600_000);
        {
            let w = db.writer();
            Ledger::load(&w, &clock).unwrap().seal_due(&w).unwrap();
        }
        let mut w = db.writer();
        let tx = w
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let l = Ledger::load(&tx, &clock).unwrap();
        for _ in 0..(2 + rng.below(6)) {
            serial += 1;
            let r = NewRecord {
                source_id: id("src_", 2, 26),
                source_kind: "quick_capture".into(),
                dedupe_key: format!("l{serial}"),
                speaker: "user".into(),
                author: "human".into(),
                kind: KINDS[rng.below(KINDS.len() as u64) as usize].map(str::to_string),
                text: sentence(serial + 7),
                text_for_fp: format!("{} #{serial} live", sentence(serial + 7)),
                live: true,
                meta: json!({}),
                ..NewRecord::default()
            };
            let (rid, _) = record::write_record(&tx, &l, &r).unwrap();
            tx.execute(
                "UPDATE records SET space_id = ?2, project_id = ?3 WHERE id = ?1",
                params![
                    rid,
                    id("spc_", (serial % 3) * 2 % 4, 26),
                    (!serial.is_multiple_of(4)).then(|| id("prj_", 7 + serial % 2, 26))
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    {
        let w = db.writer();
        // public stamps: four blocks confirmed, two still waiting
        for (k, day) in ["2026-06-27", "2026-06-28", "2026-06-29", "2026-06-30"]
            .iter()
            .enumerate()
        {
            w.execute(
                "UPDATE blocks SET timestamp_token = x'00', timestamp_service = 'opentimestamps',
                        timestamped_at = ?2, status = 'stamped' WHERE day = ?1",
                params![day, IMPORT_AT + (k as i64 + 2) * DAY],
            )
            .unwrap();
        }
        for (k, day) in ["2026-07-01", "2026-07-02"].iter().enumerate() {
            w.execute(
                "INSERT INTO block_timestamps(id, day, service, provider, status, requested_at)
                 VALUES (?1, ?2, 'opentimestamps', 'calendar.example', 'pending', ?3)",
                params![id("tsp_", k, 26), day, IMPORT_AT + 6 * DAY],
            )
            .unwrap();
        }
        let l = Ledger::load(&w, &clock).unwrap();
        let rep = verify::verify(&w, &l, true).unwrap();
        assert_eq!(rep.result(), "ok", "{rep:?}");
    }
    add_directions(&db);
    db
}

/// Eight directions over the history (three open, two held, one each tested, failed, dropped),
/// three dead ends; one direction's first record is hidden (it is not embedded anywhere).
#[allow(clippy::unwrap_used, reason = "test fixture")]
fn add_directions(db: &Db) {
    let w = db.writer();
    let rec = |num: i64| -> (String, i64) {
        w.query_row(
            "SELECT id, ledger_seq FROM records WHERE num = ?1",
            [num],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    let statuses = [
        "open", "held", "tested", "open", "failed", "held", "dropped", "open",
    ];
    for (k, status) in statuses.iter().enumerate() {
        let k64 = i64::try_from(k).unwrap_or(0);
        // first evidence: spread over the history; direction 6 starts at a hidden entry (num 41·n)
        let first = if k == 6 { 41 * 9 } else { 30 + k64 * 131 };
        let (rid, seq) = rec(first);
        let did = id("dir_", k, 26);
        let outcome = (*status != "open").then_some(seq + 3);
        w.execute(
            "INSERT INTO directions(id, statement, kind, first_seq, first_record_id, status, outcome_seq,
                                    created_at, updated_at, created_by)
             VALUES (?1, ?2, 'idea', ?3, ?4, ?5, ?6, ?7, ?7, 'cortex')",
            params![
                did,
                IDEAS[k % IDEAS.len()],
                seq,
                rid,
                status,
                outcome,
                IMPORT_AT
            ],
        )
        .unwrap();
        for j in 0..=(k64 % 4) {
            let (r2, _) = rec(first + j * 9);
            w.execute(
                "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('direction', ?1, ?2, ?3)",
                params![did, r2, IMPORT_AT],
            )
            .unwrap();
        }
        if let Some(oseq) = outcome {
            let oid = id("out_", k, 26);
            let result = match *status {
                "held" => "implemented",
                "tested" => "confirmed",
                "failed" => "refuted",
                _ => "dropped",
            };
            w.execute(
                "INSERT INTO outcomes(id, direction_id, result, ledger_seq, detected_by, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'ai', ?5)",
                params![oid, did, result, oseq, IMPORT_AT + k64 * DAY],
            )
            .unwrap();
            let (r3, _) = rec(first + 60);
            w.execute(
                "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('outcome', ?1, ?2, ?3)",
                params![oid, r3, IMPORT_AT],
            )
            .unwrap();
        }
    }
    for k in 0..3_usize {
        let k64 = i64::try_from(k).unwrap_or(0);
        let (rid, seq) = rec(200 + k64 * 290);
        let eid = id("dead_", k, 26);
        w.execute(
            "INSERT INTO dead_ends(id, statement, reason, direction_id, first_seq, created_at, updated_at, created_by)
             VALUES (?1, ?2, 'too slow', ?3, ?4, ?5, ?5, 'cortex')",
            params![eid, DEAD_ENDS[k % DEAD_ENDS.len()], id("dir_", k * 2, 26), seq, IMPORT_AT],
        )
        .unwrap();
        w.execute(
            "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('dead_end', ?1, ?2, ?3)",
            params![eid, rid, IMPORT_AT],
        )
        .unwrap();
    }
}

#[allow(clippy::unwrap_used, reason = "test")]
fn snapshot_bytes(c: &Connection) -> Vec<u8> {
    let snap = viz::snapshot(c).unwrap();
    let meta = serde_json::to_vec(&snap.meta).unwrap_or_default();
    let mut out = u32::try_from(meta.len())
        .unwrap_or(0)
        .to_le_bytes()
        .to_vec();
    out.extend_from_slice(&meta);
    out.extend_from_slice(&snap.bytes);
    out
}

/// Rows of an SQL query as JSON arrays.
fn rows(c: &Connection, sql: &str) -> Vec<Value> {
    let mut st = c.prepare(sql).unwrap_or_else(|e| panic_stmt(sql, &e));
    let n = st.column_count();
    let mut q = st.query([]).unwrap_or_else(|e| panic_stmt(sql, &e));
    let mut out = Vec::new();
    while let Ok(Some(r)) = q.next() {
        let mut row = Vec::new();
        for i in 0..n {
            let v = match r.get_ref(i) {
                Ok(rusqlite::types::ValueRef::Integer(x)) => json!(x),
                Ok(rusqlite::types::ValueRef::Real(x)) => json!(x),
                Ok(rusqlite::types::ValueRef::Text(t)) => json!(String::from_utf8_lossy(t)),
                _ => Value::Null,
            };
            row.push(v);
        }
        out.push(Value::Array(row));
    }
    out
}

#[allow(clippy::panic, reason = "test")]
fn panic_stmt<T>(sql: &str, e: &rusqlite::Error) -> T {
    panic!("{e}: {sql}")
}

fn one(c: &Connection, sql: &str) -> Value {
    rows(c, sql)
        .into_iter()
        .next()
        .and_then(|r| r.as_array().and_then(|a| a.first().cloned()))
        .unwrap_or(Value::Null)
}

/// The visible records with their group keys and labels, for `WITH v AS (…)`. Entries outside a
/// project group by their source, named as the canvas names sources (`layouts/anatomy.ts`).
fn visible_cte() -> String {
    format!(
        "WITH v AS (
           SELECT r.*, r.space_id AS gspace, COALESCE(s.name, 'Not in a space') AS lspace,
                  COALESCE(r.project_id, 'src:' || r.source_id) AS gproject,
                  COALESCE(p.name, CASE src.kind WHEN 'claude_code' THEN 'Claude Code'
                    WHEN 'chatgpt_export' THEN 'ChatGPT' WHEN 'quick_capture' THEN 'Quick capture'
                    ELSE src.kind END) AS lproject,
                  COALESCE(r.kind, 'none') AS gkind
             FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id
             LEFT JOIN spaces s ON s.id = r.space_id LEFT JOIN projects p ON p.id = r.project_id
             JOIN sources src ON src.id = r.source_id
            WHERE {VISIBLE})"
    )
}

/// Rank movement of 09 §6.12 from the ranks SQL computed: mean rank of the last k periods against
/// the k before (k = 3, or fewer when there are fewer periods), for groups ever in the top 10.
#[allow(clippy::cast_precision_loss, reason = "ranks are small")]
fn movement(ranks: &[Value]) -> Value {
    let mut by: BTreeMap<String, Vec<(String, i64, i64)>> = BTreeMap::new();
    let mut periods: Vec<String> = Vec::new();
    for r in ranks {
        let m = r[0].as_str().unwrap_or_default().to_string();
        if periods.last() != Some(&m) {
            periods.push(m.clone());
        }
        by.entry(r[1].as_str().unwrap_or_default().to_string())
            .or_default()
            .push((m, r[2].as_i64().unwrap_or(0), r[3].as_i64().unwrap_or(0)));
    }
    let k = (periods.len() / 2).min(3);
    let mut best: Option<(f64, String, f64, f64)> = None;
    let mut worst: Option<(f64, String, f64, f64)> = None;
    for (g, list) in &by {
        if !list.iter().any(|x| x.1 > 0 && x.2 <= 10) {
            continue;
        }
        let rank_of = |p: &String| list.iter().find(|x| &x.0 == p).map_or(0, |x| x.2) as f64;
        let n = periods.len();
        let a = periods[n - 2 * k..n - k].iter().map(rank_of).sum::<f64>() / k as f64;
        let b = periods[n - k..].iter().map(rank_of).sum::<f64>() / k as f64;
        let d = a - b;
        if d > 0.0 && best.as_ref().is_none_or(|x| d > x.0) {
            best = Some((d, g.clone(), a, b));
        }
        if d < 0.0 && worst.as_ref().is_none_or(|x| -d > x.0) {
            worst = Some((-d, g.clone(), a, b));
        }
    }
    json!({
        "periods": periods.len(),
        "rise": best.map(|x| json!([x.1, x.2.round(), x.3.round()])),
        "fall": worst.map(|x| json!([x.1, x.2.round(), x.3.round()])),
    })
}

/// Every reference number of the eight views, each from SQL on the record.
#[allow(clippy::too_many_lines, reason = "one query block per view")]
fn refs(c: &Connection) -> Value {
    let v = visible_cte();
    let mut out = Map::new();
    // 6.10 Columns: entries per local month and per (month, kind)
    out.insert(
        "columns".into(),
        json!({
            "total": one(c, &format!("{v} SELECT count(*) FROM v")),
            "months": one(c, &format!("{v} SELECT (CAST(substr(max(local_day),1,4) AS INTEGER) * 12 + CAST(substr(max(local_day),6,2) AS INTEGER))
                                              - (CAST(substr(min(local_day),1,4) AS INTEGER) * 12 + CAST(substr(min(local_day),6,2) AS INTEGER)) + 1 FROM v")),
            "max": one(c, &format!("{v} SELECT max(n) FROM (SELECT count(*) n FROM v GROUP BY substr(local_day,1,7))")),
            "perMonth": rows(c, &format!("{v} SELECT substr(local_day,1,7), count(*) FROM v GROUP BY 1 ORDER BY 1")),
            "perKind": rows(c, &format!("{v} SELECT substr(local_day,1,7), gkind, count(*) FROM v GROUP BY 1, 2 ORDER BY 1, 2")),
        }),
    );
    // 6.11 Bars, by space and by project
    for (key, g, l) in [
        ("bars_space", "gspace", "lspace"),
        ("bars_project", "gproject", "lproject"),
    ] {
        out.insert(
            key.into(),
            json!({
                "total": one(c, &format!("{v} SELECT count(*) FROM v")),
                "groups": rows(c, &format!("{v} SELECT {l}, count(*) n FROM v GROUP BY {g} ORDER BY n DESC, {l}")),
            }),
        );
    }
    // 6.12 Ranks by space: rank of every group in every month with entries (count desc, name)
    let ranks = rows(
        c,
        &format!(
            "{v}, per AS (SELECT DISTINCT substr(local_day,1,7) m FROM v),
                  grp AS (SELECT DISTINCT gspace g, lspace name FROM v),
                  cnt AS (SELECT per.m, grp.name, (SELECT count(*) FROM v WHERE substr(v.local_day,1,7) = per.m
                                                     AND v.gspace IS grp.g) n FROM per, grp)
             SELECT m, name, n, ROW_NUMBER() OVER (PARTITION BY m ORDER BY n DESC, name) FROM cnt ORDER BY m, 4"
        ),
    );
    out.insert(
        "ranks".into(),
        json!({ "ranks": ranks, "move": movement(&ranks) }),
    );
    // 6.13 Quiet by project, now = QUIET_NOW, X = 30 and 365 days
    let quiet = rows(
        c,
        &format!(
            "{v} SELECT lproject, count(*) n, max(created_at), max(local_day),
                        ({QUIET_NOW} - max(created_at)) / 86400000.0 FROM v GROUP BY gproject ORDER BY n DESC, lproject"
        ),
    );
    out.insert("quiet".into(), json!({ "now": QUIET_NOW, "groups": quiet }));
    // 6.14 Strata: years, or months below two years; directions and dead ends embedded
    let span: i64 = one(
        c,
        &format!("{v} SELECT CAST(julianday(max(local_day)) - julianday(min(local_day)) AS INTEGER) FROM v"),
    )
    .as_i64()
    .unwrap_or(0);
    let width = if span < 730 { 7 } else { 4 };
    out.insert(
        "strata".into(),
        json!({
            "periods": rows(c, &format!("{v} SELECT substr(local_day,1,{width}), count(*) FROM v GROUP BY 1 ORDER BY 1")),
            "directions": one(c, &format!(
                "SELECT count(*) FROM directions d WHERE EXISTS (SELECT 1 FROM records r
                   LEFT JOIN conversations c ON c.id = r.conversation_id
                  WHERE {VISIBLE} AND (r.id = d.first_record_id OR (d.first_record_id IS NULL AND r.ledger_seq = d.first_seq)))")),
            "dead_ends": one(c, &format!(
                "SELECT count(*) FROM dead_ends e WHERE EXISTS (SELECT 1 FROM provenance p JOIN records r ON r.id = p.record_id
                   LEFT JOIN conversations c ON c.id = r.conversation_id
                  WHERE p.object_type = 'dead_end' AND p.object_id = e.id AND {VISIBLE})")),
        }),
    );
    // 6.15 Seals
    out.insert(
        "seals".into(),
        json!({
            "days": one(c, "SELECT count(*) FROM blocks"),
            "sealed": one(c, "SELECT count(*) FROM blocks WHERE status IN ('sealed','stamped')"),
            "stamped": one(c, "SELECT count(*) FROM blocks WHERE status = 'stamped'"),
            "pending": one(c, "SELECT count(DISTINCT day) FROM block_timestamps WHERE status = 'pending'"),
            "chain": one(c, "SELECT result FROM ledger_verifications WHERE finished_at IS NOT NULL ORDER BY id DESC LIMIT 1"),
            "perDay": rows(c, &format!(
                "SELECT b.day, (SELECT count(*) FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id
                   WHERE {VISIBLE} AND r.ledger_seq BETWEEN b.first_seq AND COALESCE(b.last_seq, 9223372036854775807))
                   FROM blocks b ORDER BY b.day")),
        }),
    );
    // 6.16 Origins
    out.insert(
        "origins".into(),
        json!({
            "all": one(c, &format!("{v} SELECT count(*) FROM v")),
            "human": one(c, &format!("{v} SELECT count(*) FROM v WHERE author = 'human'")),
            "machine": one(c, &format!("{v} SELECT count(*) FROM v WHERE author = 'machine'")),
            "quoted": one(c, &format!("{v} SELECT count(*) FROM v WHERE author = 'quoted'")),
            "known": one(c, &format!("{v} SELECT count(*) FROM v WHERE author = 'machine' AND reaction IS NOT NULL")),
            "kept": one(c, &format!("{v} SELECT count(*) FROM v WHERE author = 'machine' AND reaction IN ('kept','revised','followed')")),
            "rejected": one(c, &format!("{v} SELECT count(*) FROM v WHERE author = 'machine' AND reaction = 'rejected'")),
        }),
    );
    // 6.17 Directions
    out.insert(
        "directions".into(),
        json!({
            "open": one(c, "SELECT count(*) FROM directions WHERE status = 'open'"),
            "held": one(c, "SELECT count(*) FROM directions WHERE status = 'held'"),
            "oldestHeld": one(c, "SELECT min(COALESCE(l.claimed_at, l.sealed_at)) FROM directions d
                                    JOIN ledger_entries l ON l.seq = d.first_seq WHERE d.status = 'held'"),
            "oldestHeldDay": one(c, "SELECT r.local_day FROM directions d JOIN records r ON r.id = d.first_record_id
                                       WHERE d.status = 'held' ORDER BY r.created_at LIMIT 1"),
            "all": one(c, "SELECT count(*) FROM directions"),
        }),
    );
    Value::Object(out)
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src/canvas/answers/fixture")
}

/// Fingerprints are random per build (fresh salts): left out of the comparison.
fn without_fp(mut v: Value) -> Value {
    if let Some(list) = v["blocks"].as_array_mut() {
        for b in list {
            if let Some(o) = b.as_object_mut() {
                o.remove("fp");
            }
        }
    }
    v
}

#[test]
#[allow(clippy::unwrap_used, clippy::panic, reason = "test")]
fn fixture_matches_the_record_and_its_sql_references() {
    let built = build();
    let c = built.db.reader().unwrap();
    let snap = snapshot_bytes(&c);
    let seals = seals_data(&c).unwrap();
    let dirs = directions_data(&c).unwrap();
    let refs = refs(&c);
    let dir = fixture_dir();
    if std::env::var("CORTEX_WRITE_FIXTURES").is_ok_and(|x| x == "1") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("snapshot.bin"), &snap).unwrap();
        for (name, v) in [
            ("seals.json", &seals),
            ("directions.json", &dirs),
            ("refs.json", &refs),
        ] {
            std::fs::write(
                dir.join(name),
                format!("{}\n", serde_json::to_string_pretty(v).unwrap()),
            )
            .unwrap();
        }
        return;
    }
    let read = |n: &str| -> Value {
        serde_json::from_slice(
            &std::fs::read(dir.join(n))
                .unwrap_or_else(|_| panic!("{n} missing: run with CORTEX_WRITE_FIXTURES=1")),
        )
        .unwrap()
    };
    assert!(
        std::fs::read(dir.join("snapshot.bin")).unwrap() == snap,
        "the committed snapshot is not what viz::snapshot gives for the fixture record"
    );
    assert_eq!(without_fp(read("seals.json")), without_fp(seals));
    assert_eq!(read("directions.json"), dirs);
    assert_eq!(read("refs.json"), refs);
}

#[test]
#[allow(clippy::unwrap_used, reason = "test")]
fn seals_name_the_broken_day_of_the_last_check() {
    let built = build();
    {
        let w = built.db.writer();
        w.execute(
            "INSERT INTO ledger_verifications(started_at, finished_at, scope, result, first_bad_seq, entries_checked)
             VALUES (?1, ?1, 'full', 'broken', NULL, 10)",
            [QUIET_NOW],
        )
        .unwrap();
        let id = w.last_insert_rowid();
        w.execute(
            "INSERT INTO ledger_verify_days(verification_id, day, status) VALUES (?1, '2026-07-03', 'broken'),
                    (?1, '2026-07-05', 'broken'), (?1, '2026-07-04', 'ok')",
            [id],
        )
        .unwrap();
    }
    let v = seals_data(&built.db.reader().unwrap()).unwrap();
    assert_eq!(v["verify"]["result"], "broken");
    assert_eq!(v["verify"]["broken_day"], "2026-07-03");
    let states: BTreeMap<String, String> = v["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["day"].as_str().unwrap().to_string(),
                b["state"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(states["2026-07-03"], "broken");
    assert_eq!(states["2026-07-04"], "sealed");
    assert_eq!(states["2026-07-05"], "broken");
    assert_eq!(states["2026-06-27"], "stamped");
    assert_eq!(states["2026-07-01"], "pending");
    assert_eq!(states["2026-07-16"], "open");
    // every visible record is in exactly one block
    let total: i64 = v["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["records"].as_i64().unwrap())
        .sum();
    let c = built.db.reader().unwrap();
    let visible: i64 = c
        .query_row(
            &format!("SELECT count(*) FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id WHERE {VISIBLE}"),
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(total, visible);
}

#[test]
fn the_routes_are_closed_while_locked() {
    let get = axum::http::Method::GET;
    assert!(!crate::lock::open_while_locked(&get, "/api/answers/seals"));
    assert!(!crate::lock::open_while_locked(
        &get,
        "/api/answers/directions"
    ));
}

/// Writes the fixture record into a record folder for a development service, to look at the views
/// and film them (`CORTEX_FIXTURE_HOME=<folder> cargo test -p cortex write_fixture_home -- --ignored`;
/// the service then runs with `CORTEX_HOME=<folder> CORTEX_KEY_SOURCE=file`). Never a real record.
#[test]
#[ignore = "writes a record folder for a development service"]
#[allow(clippy::unwrap_used, reason = "test")]
fn write_fixture_home() {
    let Ok(home) = std::env::var("CORTEX_FIXTURE_HOME") else {
        return;
    };
    let home = PathBuf::from(home);
    assert!(
        !home.join("cortex.db").exists(),
        "the folder already holds a record"
    );
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("dev.key"), hex::encode(KEY)).unwrap();
    // dev.key holds the master key; the database key is derived from it as the service derives it
    let key = cortex_core::keys::db_key(&KEY, cortex_core::keys::DB_EPOCH);
    drop(build_at(&home.join("cortex.db"), &key));
}

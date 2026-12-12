//! Phase 8 views (D-065) against SQL reference queries: the Lab run behind Candidates and the
//! Hypothesis tree (13 tests 14, 15), the Scoreboard (13 tests 10, 16), the Session Spectrum (14 test
//! 12) and the numbers of the CRT start (14 test 16).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    reason = "tests"
)]

use cortex_core::alive::bridges;
use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::Db;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::labviews::{day, demo, run, scoreboard, spectrum};
use cortex_core::ledger::Ledger;
use cortex_core::record;
use rusqlite::{params, Connection};
use std::cell::Cell;

/// Thursday 3 December 2026, 09:00 UTC.
const T0: i64 = 1_796_288_400_000;
const DAY: i64 = 86_400_000;

struct World {
    _dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
    n: Cell<u32>,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[7u8; 32]).unwrap();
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
    /// Store a conversation; every message `(speaker, tool name, text, claimed time)`.
    fn add(&self, ext: &str, msgs: &[(&str, Option<&str>, &str, i64)]) -> Vec<String> {
        let messages: Vec<NormMessage> = msgs
            .iter()
            .map(|(speaker, name, text, at)| {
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
                    display_name: name.map(str::to_string),
                    claimed_at_ms: Some(*at),
                    text: (*text).to_string(),
                    ..NormMessage::default()
                }
            })
            .collect();
        let conv = NormConversation {
            external_id: ext.to_string(),
            ..NormConversation::default()
        };
        let mut w = self.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &self.clock).unwrap();
        let src =
            record::ensure_source(&tx, "claude_code", "claude_code", None, self.clock.now_ms())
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
        let ids: Vec<String> = {
            let mut st = tx
                .prepare(
                    "SELECT r.id FROM records r JOIN conversations c ON c.id = r.conversation_id \
                      WHERE c.external_id = ?1 ORDER BY r.num",
                )
                .unwrap();
            st.query_map([ext], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        tx.commit().unwrap();
        ids
    }

    fn conv(&self, ext: &str) -> String {
        self.db
            .writer()
            .query_row(
                "SELECT id FROM conversations WHERE external_id = ?1",
                [ext],
                |r| r.get(0),
            )
            .unwrap()
    }
}

fn count(c: &Connection, sql: &str, p: impl rusqlite::Params) -> i64 {
    c.query_row(sql, p, |r| r.get(0)).unwrap()
}

// ------------------------------------------------------------------------------------- Spectrum

#[test]
fn spectrum_points_are_the_sessions_events() {
    let w = world();
    let t = T0 - 3 * DAY;
    w.add(
        "s1",
        &[
            ("user", None, "fix the failing build please", t),
            (
                "assistant",
                Some("claude"),
                "Looking at the build log now.",
                t + 2_000,
            ),
            ("machine", Some("Read"), "src/main.rs 120 lines", t + 4_000),
            ("machine", Some("Grep"), "error[E0308]", t + 5_000),
            ("machine", Some("Edit"), "src/main.rs changed", t + 9_000),
            ("machine", Some("Bash"), "cargo test: ok", t + 30_000),
            ("machine", Some("TodoWrite"), "1 task done", t + 31_000),
            (
                "assistant",
                Some("claude"),
                "The build passes again.",
                t + 40_000,
            ),
        ],
    );
    w.add(
        "s2",
        &[
            ("user", None, "a short chat about lunch", t + DAY),
            ("assistant", None, "Soup sounds good.", t + DAY + 1_000),
            ("user", None, "thanks", t + DAY + 2_000),
        ],
    );
    w.add("s3", &[("user", None, "just one line", t + 2 * DAY)]);
    let s1 = w.conv("s1");
    let s2 = w.conv("s2");
    // one record of s1 hidden: it is no event any more (the snapshot does not hold it either)
    {
        let c = w.db.writer();
        c.execute(
            "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE id = \
               (SELECT id FROM records WHERE conversation_id = ?1 ORDER BY num LIMIT 1 OFFSET 3)",
            [&s1],
        )
        .unwrap();
    }
    let c = w.db.reader().unwrap();
    let list = spectrum::sessions(&c, 12, 3).unwrap();
    // s3 has one event (below the minimum); newest first
    assert_eq!(
        list.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        [s2.as_str(), s1.as_str()]
    );
    for s in &list {
        let want = count(
            &c,
            "SELECT COUNT(*) FROM records r JOIN conversations c ON c.id = r.conversation_id \
              WHERE r.conversation_id = ?1 AND r.is_current = 1 AND r.hidden = 0 AND c.not_mine = 0",
            [&s.id],
        );
        assert_eq!(s.events, want, "{}", s.id);
        assert_eq!(s.types.iter().sum::<i64>(), want);
    }
    let one = list.iter().find(|s| s.id == s1).unwrap();
    // you, ai, read (Read; Grep hidden), edit, run, tool (TodoWrite), other
    assert_eq!(one.types, [1, 2, 1, 1, 1, 1, 0]);
    assert_eq!(one.duration_ms, 40_000);
    // the canvas's events: one row per event, sorted by number, time since the first event
    let bin = spectrum::events_bin(&c, &list).unwrap();
    assert_eq!(bin.len(), 12 * (one.events + 3) as usize);
    let nums: Vec<u32> = bin
        .chunks(12)
        .map(|r| u32::from_le_bytes([r[0], r[1], r[2], r[3]]))
        .collect();
    assert!(nums.windows(2).all(|x| x[0] < x[1]));
    let last_s1 = bin
        .chunks(12)
        .filter(|r| u16::from_le_bytes([r[4], r[5]]) == 1)
        .map(|r| u32::from_le_bytes([r[8], r[9], r[10], r[11]]))
        .max()
        .unwrap();
    assert_eq!(last_s1, 40_000);
    // the log in order, the hidden line left out
    let log = spectrum::log(&c, &s1, 400).unwrap();
    assert_eq!(log.len(), 7);
    assert_eq!(log[0].kind, 0);
    assert_eq!(log[3].name.as_deref(), Some("Edit"));
    // "Not mine" takes the session out of the fan
    drop(c);
    w.db.writer()
        .execute(
            "UPDATE conversations SET not_mine = 1, not_mine_at = 1 WHERE id = ?1",
            [&s2],
        )
        .unwrap();
    let c = w.db.reader().unwrap();
    assert!(spectrum::named(&c, std::slice::from_ref(&s2))
        .unwrap()
        .is_empty());
    assert!(spectrum::log(&c, &s2, 10).unwrap().is_empty());
    drop(c);
    // an importer that writes the call into the text ("Edit: path") instead of the speaker's name
    w.add(
        "s4",
        &[
            ("user", None, "rename the module", t - 9 * DAY),
            ("machine", None, "Read: src/a.rs", t - 9 * DAY + 1_000),
            (
                "machine",
                None,
                "Edit: src/a.rs (3 lines)",
                t - 9 * DAY + 2_000,
            ),
            ("machine", None, "Bash: cargo test", t - 9 * DAY + 3_000),
            ("machine", None, "test result: ok", t - 9 * DAY + 4_000),
            (
                "machine",
                None,
                "warning: unused import in a very long line of output",
                t - 9 * DAY + 5_000,
            ),
        ],
    );
    let c = w.db.reader().unwrap();
    let s4 = spectrum::named(&c, &[w.conv("s4")]).unwrap();
    assert_eq!(s4[0].types, [1, 0, 1, 1, 1, 2, 0]);
}

// ------------------------------------------------------------------------------------------ CRT

#[test]
fn crt_letter_numbers_match_the_record() {
    let w = world();
    w.add(
        "d1",
        &[
            ("user", None, "old words from last year", T0 - 300 * DAY),
            ("assistant", None, "an old answer", T0 - 300 * DAY + 1_000),
        ],
    );
    {
        let c = w.db.writer();
        for (k, at) in [T0 - DAY, T0 + 1_000, T0 + 2_000].iter().enumerate() {
            c.execute(
                "INSERT INTO lessons(id, title, rule, severity, confidence, created_at, updated_at, created_by) \
                 VALUES (?1, 'Ask first', 'Ask before long renders.', 'med', 0.8, ?2, ?2, 'user')",
                params![format!("les_{:026}", k), at],
            )
            .unwrap();
        }
    }
    let c = w.db.reader().unwrap();
    // the day of the clock (sealed_at = now): both entries came in today, though said last year
    let from = T0 - 9 * 3_600_000;
    let to = from + DAY;
    let d = day::read(&c, from, to).unwrap();
    assert_eq!(
        d.new_entries,
        count(
            &c,
            "SELECT COUNT(*) FROM records WHERE is_current = 1 AND hidden = 0 AND sealed_at >= ?1 AND sealed_at < ?2",
            params![from, to]
        )
    );
    assert_eq!(d.new_entries, 2);
    assert_eq!(d.new_lessons, 2);
    assert_eq!(d.total_lessons, 3);
    assert_eq!(d.total_entries, 2);
    assert_eq!(
        d.head_seq,
        Some(count(&c, "SELECT MAX(seq) FROM ledger_entries", []))
    );
    assert_eq!(
        d.open_block.as_ref().map(|b| b.0.clone()),
        c.query_row("SELECT day FROM blocks WHERE status = 'open'", [], |r| {
            r.get::<_, String>(0)
        })
        .ok()
    );
    // yesterday: nothing new
    let y = day::read(&c, from - DAY, from).unwrap();
    assert_eq!((y.new_entries, y.new_lessons), (0, 1));
}

// ----------------------------------------------------------------------------------- Scoreboard

#[test]
fn scoreboard_lines_are_the_snapshots_and_too_few_shows() {
    let w = world();
    {
        let c = w.db.writer();
        let put = |m: &str, k: &str, month: &str, wins: f64, trials: i64| {
            c.execute(
                "INSERT INTO model_score_snapshots(model, task_kind, month, wins, trials) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![m, k, month, wins, trials],
            )
            .unwrap();
        };
        put("m1", "code", "2026-01", 6.0, 12);
        put("m1", "writing", "2026-01", 4.0, 10);
        put("m1", "code", "2026-03", 9.0, 15);
        put("m1", "writing", "2026-03", 6.0, 15);
        put("m2", "code", "2026-02", 3.0, 9); // too few all along
        c.execute(
            "INSERT INTO model_scores(model, task_kind, wins, trials, score, updated_at) VALUES \
               ('m1','code',15,27,0.55,1), ('m2','code',3,9,NULL,1)",
            [],
        )
        .unwrap();
    }
    let c = w.db.reader().unwrap();
    let s = scoreboard::read(&c).unwrap();
    assert!(!s.demo);
    assert_eq!(s.lines.len(), 2);
    let m1 = &s.lines[0];
    assert_eq!(m1.connected, "2026-01");
    // SQL reference: the share per model and month over all task kinds
    let mut st = c
        .prepare(
            "SELECT model, month, SUM(wins) / SUM(trials), SUM(trials) FROM model_score_snapshots \
              GROUP BY model, month ORDER BY model, month",
        )
        .unwrap();
    let want: Vec<(String, String, f64, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let got: Vec<(String, String, Option<f64>, i64)> = s
        .lines
        .iter()
        .flat_map(|l| {
            l.points
                .iter()
                .map(|p| (l.model.clone(), p.month.clone(), p.share, p.trials))
        })
        .collect();
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(&want) {
        assert_eq!((&g.0, &g.1, g.3), (&w.0, &w.1, w.3));
        if w.3 >= 20 {
            assert!((g.2.unwrap() - w.2).abs() < 1e-12);
        } else {
            assert_eq!(g.2, None, "too few");
        }
    }
    assert_eq!(m1.points.iter().map(|p| p.x).collect::<Vec<_>>(), [0, 2]);
    assert_eq!(m1.last, Some(0.5));
    assert_eq!(s.lines[1].last, None);
    // the cells: under 20 observations "too few" and no score (13 test 10)
    let m2 = s.cells.iter().find(|x| x.model == "m2").unwrap();
    assert!(m2.too_few && m2.score.is_none());
    let m1c = s.cells.iter().find(|x| x.model == "m1").unwrap();
    assert!(!m1c.too_few && m1c.score == Some(0.55));
}

#[test]
fn demo_council_rows_are_marked_and_go_again() {
    let w = world();
    let c = w.db.writer();
    let v = demo::fill(&c, T0).unwrap();
    assert!(v["runs"].as_u64().unwrap() > 0);
    let s = scoreboard::read(&c).unwrap();
    assert!(s.demo);
    assert_eq!(s.lines.len(), 4);
    assert!(s.cells.iter().any(|x| x.model == "local" && x.too_few));
    assert_eq!(
        count(
            &c,
            "SELECT COUNT(*) FROM council_runs WHERE question NOT LIKE 'demo:%'",
            []
        ),
        0
    );
    let first = s.runs;
    demo::fill(&c, T0).unwrap();
    assert_eq!(
        scoreboard::read(&c).unwrap().runs,
        first,
        "a second call replaces"
    );
    demo::clear(&c).unwrap();
    let s = scoreboard::read(&c).unwrap();
    assert!(!s.demo && s.lines.is_empty() && s.runs == 0);
    assert_eq!(demo::month_of(T0), 2026 * 12 + 11);
}

// --------------------------------------------------------------------------------- the Lab run

#[test]
fn lab_run_counts_and_best_path_are_the_searchs() {
    let w = world();
    // recent, important thoughts (anchors) and old ones that share some of their words
    let topics = [
        "pricing tiers for the agency with monthly retainer packages and setup fee",
        "render farm queue for blender frames with gpu nodes and priority",
        "particle shader bloom pass with half resolution mip chain",
        "dataset import streaming batches with bounded memory and cursor",
    ];
    let mut ids = Vec::new();
    for (k, t) in topics.iter().enumerate() {
        let now = T0 - (k as i64 + 1) * DAY;
        ids.extend(w.add(&format!("new{k}"), &[("user", None, t, now)]));
        let old = format!("{t} draft notes from long ago about another idea entirely");
        ids.extend(w.add(
            &format!("old{k}"),
            &[("user", None, &old, T0 - 400 * DAY - k as i64 * DAY)],
        ));
        let other = format!(
            "{} plus unrelated words",
            t.split(' ').take(4).collect::<Vec<_>>().join(" ")
        );
        ids.extend(w.add(
            &format!("mid{k}"),
            &[("user", None, &other, T0 - 200 * DAY)],
        ));
    }
    {
        let c = w.db.writer();
        c.execute("UPDATE records SET importance = 0.9", [])
            .unwrap();
    }
    let c = w.db.reader().unwrap();
    let r = run::run(&c, T0).unwrap();
    let (cands, _) = bridges::candidates(&c, T0).unwrap();
    assert!(r.examined > 0);
    // 13 test 14: the counter and the cut share are the run's
    assert_eq!(r.examined as usize, r.threads.len());
    assert_eq!(r.kept as usize, cands.len());
    assert_eq!(
        r.threads.iter().filter(|t| t.stage == "kept").count(),
        cands.len()
    );
    let cuts = &r.cuts;
    assert_eq!(
        (cuts.band + cuts.near + cuts.graph + cuts.blocked + cuts.duplicate) as usize,
        r.threads.iter().filter(|t| t.stage != "kept").count()
    );
    let pct = (f64::from(r.examined) - f64::from(r.kept)) / f64::from(r.examined) * 100.0;
    assert!((r.cut_pct - pct).abs() < 1e-9);
    // 13 test 15: the best path is the highest-scored candidate
    if cands.is_empty() {
        assert!(r.best.is_none());
    } else {
        let b = &r.threads[r.best.unwrap() as usize];
        assert_eq!(b.rank, Some(0));
        let top = r
            .threads
            .iter()
            .filter_map(|t| t.score)
            .fold(f64::MIN, f64::max);
        assert_eq!(b.score, Some(top));
        assert_eq!(b.score, Some(cands[0].score));
        let (a, cc) = (&r.items[b.a as usize], &r.items[b.c as usize]);
        assert_eq!(
            (a.ty, a.id.as_str()),
            (cands[0].a.0.as_str(), cands[0].a.1.as_str())
        );
        assert_eq!(
            (cc.ty, cc.id.as_str()),
            (cands[0].c.0.as_str(), cands[0].c.1.as_str())
        );
        assert!(r.shots.len() <= run::SHOTS && r.shots[0] == r.best.unwrap());
    }
    // records carry their particle's number
    for it in r.items.iter().filter(|i| i.ty == "record") {
        let num = count(&c, "SELECT num FROM records WHERE id = ?1", [&it.id]);
        assert_eq!(it.num, Some(num));
        assert!(it.label.chars().count() <= run::LABEL_CHARS);
    }
    // anchors are thoughts of the last 14 days
    for &a in &r.anchors {
        assert!(r.items[a as usize].at >= T0 - 14 * DAY);
    }
}

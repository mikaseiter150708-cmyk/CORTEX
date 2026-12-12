//! Phase 6 "alive", items 1–3: reinforcement and forgetting (05 §16), bridges between distant
//! thoughts (§14), consolidation (§15) and the morning brief (§15.4). Invented data only.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "tests"
)]

mod views_common;

use cortex_core::alive::{bridges, brief, hubs, sleep, strength};
use cortex_core::clock::Clock as _;
use cortex_core::ids::new_id;
use rusqlite::params;
use serde_json::{json, Value};
use views_common::{world, World, T0};

const DAY: i64 = 86_400_000;

fn space(w: &World, name: &str) -> String {
    let id = new_id("spc");
    w.db.writer()
        .execute(
            "INSERT INTO spaces(id, name, slug, color, created_by, created_at) VALUES (?1, ?2, ?3, '#FF0066', 'user', ?4)",
            params![id, name, name.to_lowercase(), T0],
        )
        .unwrap();
    id
}

fn lesson(w: &World, severity: &str, created_by: &str, created_at: i64) -> String {
    let id = new_id("les");
    w.db.writer()
        .execute(
            "INSERT INTO lessons(id, title, rule, severity, confidence, created_at, updated_at, created_by) \
             VALUES (?1, 'A rule', 'Ask before long renders.', ?2, 0.8, ?3, ?3, ?4)",
            params![id, severity, created_at, created_by],
        )
        .unwrap();
    id
}

fn recall(w: &World, at: i64, items: &[(&str, &str)], helpful: Option<bool>) -> String {
    let id = new_id("rcl");
    let c = w.db.writer();
    c.execute(
        "INSERT INTO recall_log(id, client, channel, tool, latency_ms, created_at, helpful) \
         VALUES (?1, 'claude-code', 'mcp', 'recall', 12, ?2, ?3)",
        params![id, at, helpful],
    )
    .unwrap();
    for (rank, (ty, oid)) in items.iter().enumerate() {
        c.execute(
            "INSERT INTO recall_items(recall_id, rank, object_type, object_id, section, score, tokens) \
             VALUES (?1, ?2, ?3, ?4, 'LESSONS', 0.9, 30)",
            params![id, i64::try_from(rank).unwrap(), ty, oid],
        )
        .unwrap();
    }
    id
}

#[test]
fn strength_events_apply_in_order_and_mirror_the_object() {
    let w = world();
    let l = lesson(&w, "med", "ai", T0 - 10 * DAY);
    let c = w.db.writer();
    // start values: extracted 0.6, τ0 240 for a medium rule, decayed from its creation
    let st = strength::load(&c, "lesson", &l, T0).unwrap().unwrap();
    assert_eq!(st.s, 0.6);
    assert_eq!(st.stability_days, Some(240.0));
    let (before, after) = strength::apply(&c, "lesson", &l, strength::Event::Helpful, T0)
        .unwrap()
        .unwrap();
    let expected_before = 0.05 + 0.55 * (-10.0f64 / 240.0).exp();
    assert!((before - expected_before).abs() < 1e-9);
    assert!((after - (before + 0.25 * (1.0 - before))).abs() < 1e-9);
    let mirrored: f64 = c
        .query_row("SELECT strength FROM lessons WHERE id = ?1", [&l], |r| {
            r.get(0)
        })
        .unwrap();
    assert!((mirrored - after).abs() < 1e-9);
    let (s, stab, n): (f64, f64, i64) = c
        .query_row(
            "SELECT s, stability_days, reinforce_count FROM memory_strength WHERE object_type = 'lesson' AND object_id = ?1",
            [&l],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert!((s - after).abs() < 1e-9);
    assert_eq!(stab, 360.0);
    assert_eq!(n, 1);
    // a violated rule becomes more important, a critical rule never decays
    strength::apply(&c, "lesson", &l, strength::Event::Violated, T0 + DAY).unwrap();
    assert_eq!(
        strength::now_of(&c, "lesson", &l, T0 + DAY).unwrap(),
        Some(1.0)
    );
    drop(c);
    let crit = lesson(&w, "critical", "ai", T0 - 900 * DAY);
    let c = w.db.writer();
    assert_eq!(
        strength::now_of(&c, "lesson", &crit, T0).unwrap(),
        Some(0.6)
    );
    assert_eq!(
        strength::now_of(&c, "lesson", "les_missing", T0).unwrap(),
        None
    );
}

#[test]
fn settlement_applies_recalls_feedback_and_lesson_events_since_the_last_run() {
    let w = world();
    let a = lesson(&w, "med", "ai", T0 - DAY);
    let b = lesson(&w, "high", "ai", T0 - DAY);
    recall(&w, T0 - 3 * DAY, &[("lesson", &a)], None); // before the last run: ignored
    recall(
        &w,
        T0 + 1_000,
        &[("lesson", &a), ("lesson", &b)],
        Some(true),
    );
    recall(&w, T0 + 2_000, &[("lesson", &b)], None);
    w.db.writer()
        .execute(
            "INSERT INTO lesson_events(lesson_id, event, at) VALUES (?1, 'violated', ?2)",
            params![a, T0 + 3_000],
        )
        .unwrap();
    let c = w.db.writer();
    let out = strength::settle(&c, T0, T0 + DAY).unwrap();
    assert_eq!(out.events, 4);
    assert_eq!(out.objects, 2);
    // a: helpful, then violated → 1.0
    assert_eq!(
        strength::now_of(&c, "lesson", &a, T0 + 3_000).unwrap(),
        Some(1.0)
    );
    // b: helpful (×1.5 stability), then a plain recall
    let st = strength::load(&c, "lesson", &b, T0 + 2_000)
        .unwrap()
        .unwrap();
    assert_eq!(st.stability_days, Some(720.0));
    assert_eq!(st.reinforce_count, 1);
}

#[test]
fn weak_rules_are_archived_only_when_low_and_untouched_and_undo_restores_them() {
    let w = world();
    let old = T0 - 2_000 * DAY;
    let weak = lesson(&w, "low", "ai", old);
    let high = lesson(&w, "high", "ai", old);
    let mine = lesson(&w, "low", "user", old);
    let used = lesson(&w, "med", "ai", old);
    w.db.writer()
        .execute(
            "UPDATE lessons SET last_triggered_at = ?2 WHERE id = ?1",
            params![used, T0 - 10 * DAY],
        )
        .unwrap();
    let c = w.db.writer();
    let archived = strength::archive_weak(&c, T0).unwrap();
    let ids: Vec<&str> = archived.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, vec![weak.as_str()]);
    let status = |id: &str| -> String {
        c.query_row("SELECT status FROM lessons WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .unwrap()
    };
    assert_eq!(status(&weak), "archived");
    assert_eq!(status(&high), "active");
    assert_eq!(status(&mine), "active");
    assert_eq!(status(&used), "active");
    assert!(strength::restore(&c, &weak, T0).unwrap());
    assert_eq!(status(&weak), "active");
    // restored by the person: strong again, never archived by the next run
    assert_eq!(strength::archive_weak(&c, T0 + DAY).unwrap(), Vec::new());
}

#[test]
fn hub_scores_follow_links() {
    let w = world();
    let c = w.db.writer();
    let mut notes = Vec::new();
    for (i, t) in ["Hub", "Leaf one", "Leaf two", "Island"].iter().enumerate() {
        let id = new_id("note");
        c.execute(
            "INSERT INTO notes(id, title, slug, body_md, origin, created_at, updated_at, created_by) \
             VALUES (?1, ?2, ?3, 'text', 'human', ?4, ?4, 'user')",
            params![id, t, format!("n{i}"), T0],
        )
        .unwrap();
        notes.push(id);
    }
    for leaf in &notes[1..3] {
        c.execute(
            "INSERT INTO links(id, from_type, from_id, to_type, to_id, rel, created_at, created_by) \
             VALUES (?1, 'note', ?2, 'note', ?3, 'mentions', ?4, 'user')",
            params![new_id("link"), leaf, notes[0], T0],
        )
        .unwrap();
    }
    let out = hubs::recompute(&c, T0).unwrap();
    assert_eq!(out.notes, 4);
    let hub = |id: &str| -> f64 {
        c.query_row("SELECT hub_score FROM notes WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .unwrap()
    };
    assert!(hub(&notes[0]) > hub(&notes[1]));
    assert!(hub(&notes[1]) > hub(&notes[3]) || (hub(&notes[1]) - hub(&notes[3])).abs() < 1e-9);
    assert!(hub(&notes[0]) <= 1.0);
}

/// Two thoughts in different spaces that share their subject, plus a near-duplicate and an
/// unrelated one.
fn bridge_world() -> (World, Vec<String>) {
    let w = world();
    let (_, a) = w.add(
        "thesis",
        None,
        &[(
            "user",
            "panel data model for the thesis uses pricing per seat",
        )],
    );
    let (_, c) = w.add(
        "agency",
        None,
        &[("user", "pricing per seat model for the agency offer")],
    );
    let (_, x) = w.add(
        "garden",
        None,
        &[("user", "tomatoes need water every morning in summer")],
    );
    let work = space(&w, "Business");
    let study = space(&w, "Writing");
    {
        let c2 = w.db.writer();
        c2.execute(
            "UPDATE records SET importance = 0.8, space_id = ?2 WHERE id = ?1",
            params![a[0], study],
        )
        .unwrap();
        c2.execute(
            "UPDATE records SET importance = 0.7, space_id = ?2 WHERE id = ?1",
            params![c[0], work],
        )
        .unwrap();
        c2.execute(
            "UPDATE records SET importance = 0.9, space_id = ?2 WHERE id = ?1",
            params![x[0], work],
        )
        .unwrap();
    }
    (w, vec![a[0].clone(), c[0].clone(), x[0].clone()])
}

#[test]
fn bridges_find_the_distant_pair_and_word_it_without_a_model() {
    let (w, ids) = bridge_world();
    let c = w.db.writer();
    let (cands, method) = bridges::candidates(&c, T0).unwrap();
    assert_eq!(method, bridges::Method::Words);
    assert!(!cands.is_empty(), "the pricing pair is a candidate");
    let top = &cands[0];
    let ends = [top.a.1.clone(), top.c.1.clone()];
    assert!(ends.contains(&ids[0]) && ends.contains(&ids[1]));
    assert!((0.55..=0.85).contains(&top.cos));
    assert!(top.dist.is_none());
    // score of §14.3: cos · gap · dist · imp · human
    let gap = 1.0 + 0.3 + 0.2 * (1.0f64).log10();
    let expected = top.cos * gap * 1.0 * (0.8f64 * 0.7).sqrt() * 1.2;
    assert!(
        (top.score - expected).abs() < 1e-9,
        "{} vs {expected}",
        top.score
    );
    // the garden thought never pairs
    assert!(cands.iter().all(|k| k.a.1 != ids[2] && k.c.1 != ids[2]));
    let shown = bridges::run_no_ai(&c, "2026-12-03", None, T0).unwrap();
    assert_eq!(shown.len(), 1);
    assert!(
        shown[0].idea.starts_with("Both talk about "),
        "{}",
        shown[0].idea
    );
    // shown once: never proposed again
    assert!(bridges::candidates(&c, T0).unwrap().0.is_empty());
    // Useful links the two ends, by the person
    let fb = bridges::feedback(&c, &shown[0].id, true, true, T0).unwrap();
    assert_eq!(fb["status"], "useful");
    let (rel, by, weight): (String, String, f64) = c
        .query_row(
            "SELECT rel, created_by, weight FROM links WHERE origin = 'bridge'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (rel.as_str(), by.as_str(), weight),
        ("relates_to", "user", 0.7)
    );
    assert!(fb["direction"].as_str().unwrap().starts_with("dir_"));
    assert_eq!(bridges::useful_rate(&c).unwrap(), Some(1.0));
}

#[test]
fn not_useful_blocks_the_pair_for_good() {
    let (w, _) = bridge_world();
    let c = w.db.writer();
    let shown = bridges::run_no_ai(&c, "2026-12-03", None, T0).unwrap();
    bridges::feedback(&c, &shown[0].id, false, false, T0).unwrap();
    assert!(bridges::candidates(&c, T0 + DAY).unwrap().0.is_empty());
    let links: i64 = c
        .query_row("SELECT count(*) FROM links", [], |r| r.get(0))
        .unwrap();
    assert_eq!(links, 0);
    assert!(bridges::feedback(&c, "brg_missing", true, false, T0).is_err());
}

#[test]
fn a_sleep_run_does_every_task_once_a_day_and_writes_the_brief() {
    let (w, _) = bridge_world();
    let l = lesson(&w, "critical", "ai", T0 - 2 * DAY);
    recall(&w, T0 - 1_000, &[("lesson", &l)], None);
    // 03:30 in Zurich on 3 Dec 2026 is due; 12:00 is not
    let at_0330 = 1_796_265_000_000; // 2026-12-03T02:30:00Z = 03:30 CET
    {
        let r = w.db.reader().unwrap();
        assert!(sleep::due(&r, at_0330, sleep::Machine::default()).unwrap());
        assert!(!sleep::due(&r, T0 + 3 * 3_600_000, sleep::Machine::default()).unwrap());
        // after 18:00, idle for ten minutes on power
        let at_1900 = 1_796_320_800_000; // 19:00 CET
        assert!(!sleep::due(
            &r,
            at_1900,
            sleep::Machine {
                idle_secs: Some(60),
                power_ok: true
            }
        )
        .unwrap());
        assert!(sleep::due(
            &r,
            at_1900,
            sleep::Machine {
                idle_secs: Some(600),
                power_ok: true
            }
        )
        .unwrap());
        assert!(!sleep::due(
            &r,
            at_1900,
            sleep::Machine {
                idle_secs: Some(600),
                power_ok: false
            }
        )
        .unwrap());
    }
    let rep = sleep::run(&w.db, &w.clock, None).unwrap();
    let ids: Vec<&str> = rep.tasks.iter().map(|t| t.id).collect();
    assert_eq!(
        ids,
        vec!["S1", "S2", "S3", "S4", "S5", "S7", "S8", "S9", "S10", "S11", "S12", "S13"]
    );
    assert_eq!(
        rep.brief["unconnected_thoughts"].as_array().unwrap().len(),
        1
    );
    let r = w.db.reader().unwrap();
    // run once per day
    assert!(!sleep::due(
        &r,
        w.clock.now_ms(),
        sleep::Machine {
            idle_secs: Some(9_999),
            power_ok: true
        }
    )
    .unwrap());
    let stored = brief::get(&r, Some(&rep.day)).unwrap().unwrap();
    assert_eq!(stored["day"], json!(rep.day));
    let run: (String, String) = r
        .query_row(
            "SELECT step, status FROM derivation_runs WHERE id = ?1",
            [&rep.run_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .unwrap();
    assert_eq!(run, ("sleep".into(), "ok".into()));
    let queued: i64 = r
        .query_row(
            "SELECT count(*) FROM jobs WHERE type IN ('write_notes','assign_folders','merge_lessons')",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(queued, 3);
}

#[test]
fn the_brief_counts_match_reference_queries() {
    let (w, ids) = bridge_world();
    let l = lesson(&w, "high", "ai", T0 - 1_000);
    let rid = recall(&w, T0 - 500, &[("lesson", &l)], None);
    w.db.writer()
        .execute("UPDATE lessons SET times_violated = 1 WHERE id = ?1", [&l])
        .unwrap();
    // an open direction, quiet for 200 days
    let d = new_id("dir");
    w.db.writer()
        .execute(
            "INSERT INTO directions(id, statement, kind, first_seq, strength, created_at, updated_at, created_by, last_seen) \
             VALUES (?1, 'A local proxy could give every app memory.', 'idea', 1, 0.7, ?2, ?2, 'ai', ?2)",
            params![d, T0 - 200 * DAY],
        )
        .unwrap();
    let c = w.db.writer();
    let now = T0 + 1_000;
    let b = brief::build(&c, "2026-12-03", now, &[], &[]).unwrap();
    let reference = |sql: &str| -> i64 {
        c.query_row(sql, params![now - DAY, now], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(
        b["new_counts"]["records"],
        json!(reference("SELECT count(*) FROM records WHERE sealed_at > ?1 AND sealed_at <= ?2 AND is_current = 1"))
    );
    assert_eq!(b["new_counts"]["records"], json!(ids.len()));
    assert_eq!(b["new_lessons"].as_array().unwrap().len(), 1);
    assert_eq!(b["recall_stats"]["reads_today"], json!(1));
    assert_eq!(b["recall_stats"]["lessons_delivered"], json!(1));
    assert_eq!(b["recall_stats"]["mistakes_avoided_estimate"], json!(1));
    let f = b["forgotten_ideas"].as_array().unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0]["direction_id"], json!(d));
    assert_eq!(f[0]["days_quiet"], json!(200));
    assert_eq!(b["mistakes_avoided_benchmark"], Value::Null);
    // shown yesterday as forgotten → not again within 30 days
    brief::store(&c, "2026-12-02", &b, now).unwrap();
    let again = brief::build(&c, "2026-12-03", now, &[], &[]).unwrap();
    assert_eq!(again["forgotten_ideas"], json!([]));
    let _ = rid;
    assert!(brief::mark_seen(&c, "2026-12-02", now).unwrap());
    assert_eq!(
        brief::get(&c, None).unwrap().unwrap()["seen_at"],
        json!(now)
    );
}

mod judged {
    use super::*;
    use cortex_core::db::set_setting;
    use cortex_core::ingest::chunk::Tokens;
    use cortex_core::llm::budget::{Account, Billing};
    use cortex_core::llm::call::{Jitter, Sleeper};
    use cortex_core::llm::pricing::Price;
    use cortex_core::llm::{FakeProvider, Llm, Route};

    struct Words;
    impl Tokens for Words {
        fn count(&self, text: &str) -> usize {
            text.split_whitespace().count()
        }
    }
    struct NoNap;
    impl Sleeper for NoNap {
        fn sleep_ms(&self, _ms: u64) {}
    }
    struct Half;
    impl Jitter for Half {
        fn unit(&self) -> f64 {
            0.5
        }
    }

    #[test]
    fn the_judge_keeps_only_scores_of_four_and_more() {
        let (w, ids) = bridge_world();
        {
            let c = w.db.writer();
            set_setting(&c, "memory.mode", &json!("api"), T0).unwrap();
            Account::create(&c, "anthropic", Billing::Metered, Some(100.0), T0).unwrap();
        }
        let p = FakeProvider::remote("anthropic", "test-model")
            .with_price(Price::per_million(1.0, 5.0, None, None));
        p.push_text(
            r#"{"verdicts":[{"pair":"p1","score":4,"idea":"Your thesis panel could reuse the per-seat pricing of the agency offer.","why_nonobvious":"Different areas."}]}"#,
            100,
            40,
        );
        let c = w.db.writer();
        let llm = Llm {
            conn: &c,
            clock: &w.clock,
            tok: &Words,
            sleeper: &NoNap,
            jitter: &Half,
            tz: jiff::tz::TimeZone::get("Europe/Zurich").unwrap(),
        };
        let route = Route {
            provider: &p,
            escalate: None,
            local_available: false,
        };
        let shown = bridges::run_judged(&llm, &route, "2026-12-03", None, T0).unwrap();
        assert_eq!(p.calls(), 1);
        assert_eq!(shown.len(), 1);
        assert!(shown[0].idea.starts_with("Your thesis panel"));
        let judge: i64 = c
            .query_row(
                "SELECT judge_score FROM bridges WHERE id = ?1",
                [&shown[0].id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(judge, 4);
        // the garden thought never reached the model
        assert!(!p.seen_text().contains("tomatoes"));
        let _ = ids;
    }

    #[test]
    fn a_low_verdict_shows_nothing() {
        let (w, _) = bridge_world();
        {
            let c = w.db.writer();
            set_setting(&c, "memory.mode", &json!("api"), T0).unwrap();
            Account::create(&c, "anthropic", Billing::Metered, Some(100.0), T0).unwrap();
        }
        let p = FakeProvider::remote("anthropic", "test-model")
            .with_price(Price::per_million(1.0, 5.0, None, None));
        p.push_text(
            r#"{"verdicts":[{"pair":"p1","score":3,"idea":"","why_nonobvious":"Obvious."}]}"#,
            100,
            20,
        );
        let c = w.db.writer();
        let llm = Llm {
            conn: &c,
            clock: &w.clock,
            tok: &Words,
            sleeper: &NoNap,
            jitter: &Half,
            tz: jiff::tz::TimeZone::get("Europe/Zurich").unwrap(),
        };
        let route = Route {
            provider: &p,
            escalate: None,
            local_available: false,
        };
        assert_eq!(
            bridges::run_judged(&llm, &route, "2026-12-03", None, T0).unwrap(),
            Vec::new()
        );
    }
}

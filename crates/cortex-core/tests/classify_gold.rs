//! 05 §20.4 for step 5.1: a small gold set of invented conversations (`tests/fixtures/classify/gold.jsonl`,
//! the fictional person of the fixtures) with the kind every record should get and the space every
//! conversation belongs to, run through the rules-only path — No AI, no embeddings, no provider.
//!
//! The spec names targets for lessons, facts and directions (§20.4) but none for kind or space. The one
//! number it gives for this step is §4.2: the rules decide about 40 % of the records without a model.
//! That is asserted. The other limits below are this test's own floors against regressions, set from
//! the measured values; the set contains records the rules get wrong on purpose (a passing test run
//! that prints "0 failed", a Rust panic message, "What a great idea" as a question).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::type_complexity,
    reason = "tests"
)]

use cortex_core::classify::{classify_pending, ClassifyRun, KIND_SURE};
use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::Db;
use cortex_core::ids::new_id;
use cortex_core::ingest::chunk::Cl100k;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::ledger::Ledger;
use cortex_core::record;
use rusqlite::params;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const T0: i64 = 1_796_288_400_000;

const SPACES: [(&str, &str, &str); 5] = [
    (
        "Building",
        "Atlas sync engine, Tidepool app, code, merge queue, replication, device clock",
        "all",
    ),
    (
        "Business",
        "client work, offers, invoices, licence, retainer, Vela, Kunden, Offerte",
        "all",
    ),
    (
        "Home",
        "Wohnung, Familie, Küche, flat, family, kitchen",
        "all",
    ),
    ("Medical", "doctor, clinic, knee, scan", "local_only"),
    ("Writing", "essay, thesis, fieldnotes, chapter", "all"),
];

struct Case {
    id: String,
    source: String,
    space: String,
    /// (speaker, text, expected kind)
    records: Vec<(String, String, String)>,
}

fn cases() -> Vec<Case> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/classify/gold.jsonl");
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let v: Value = serde_json::from_str(line).unwrap();
            let s = |v: &Value| v.as_str().unwrap().to_string();
            let kinds: BTreeMap<String, String> = v["expected"]["records"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| (s(&r["h"]), s(&r["kind"])))
                .collect();
            Case {
                id: s(&v["id"]),
                source: s(&v["source"]),
                space: s(&v["expected"]["space"]),
                records: v["records"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| (s(&r["speaker"]), s(&r["text"]), kinds[&s(&r["h"])].clone()))
                    .collect(),
            }
        })
        .collect()
}

#[test]
fn the_gold_set_is_well_formed() {
    let cases = cases();
    assert_eq!(cases.len(), 12);
    assert_eq!(cases.iter().map(|c| c.records.len()).sum::<usize>(), 59);
    let kinds = cortex_core::classify::prompt::KINDS;
    for c in &cases {
        assert!(SPACES.iter().any(|s| s.0 == c.space), "{}", c.id);
        for (speaker, text, kind) in &c.records {
            assert!(["user", "assistant", "machine", "other"].contains(&speaker.as_str()));
            assert_ne!(text, "");
            assert!(kinds.contains(&kind.as_str()), "{}: {kind}", c.id);
        }
    }
}

#[test]
fn rules_only_accuracy_on_the_gold_set() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    let mut space_ids = BTreeMap::new();
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
        for (i, (name, description, access)) in SPACES.iter().enumerate() {
            let id = new_id("spc");
            w.execute(
                "INSERT INTO spaces(id, name, slug, color, ai_access, description, sort, created_by, created_at) \
                 VALUES (?1, ?2, lower(?2), '#3366AA', ?3, ?4, ?5, 'user', ?6)",
                params![id, name, access, description, i64::try_from(i).unwrap(), T0],
            )
            .unwrap();
            space_ids.insert(id, (*name).to_string());
        }
    }
    let cases = cases();
    let mut expected: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut n = 0i64;
    for case in &cases {
        let family = match case.source.as_str() {
            "pdf" => "files",
            "claude_export" => "anthropic",
            other => other,
        };
        let messages: Vec<NormMessage> = case
            .records
            .iter()
            .map(|(speaker, text, kind)| {
                n += 1;
                expected.insert(text.clone(), (kind.clone(), case.space.clone()));
                NormMessage {
                    external_id: format!("{}-{n}", case.id),
                    speaker: speaker.clone(),
                    author: if matches!(speaker.as_str(), "user" | "other") {
                        "human"
                    } else {
                        "machine"
                    }
                    .to_string(),
                    claimed_at_ms: Some(T0 - 86_400_000 + n * 1_000),
                    text: text.clone(),
                    is_file: case.source == "pdf",
                    ..NormMessage::default()
                }
            })
            .collect();
        let conv = NormConversation {
            external_id: case.id.clone(),
            ..NormConversation::default()
        };
        let mut w = db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &clock).unwrap();
        let src = record::ensure_source(
            &tx,
            &case.source,
            &case.source,
            Some(&case.source),
            clock.now_ms(),
        )
        .unwrap();
        let st = ingest::store_batch(
            &tx,
            &ledger,
            &src,
            &case.source,
            family,
            &conv,
            &messages,
            Capture::Import,
        )
        .unwrap();
        assert_eq!(st.new, case.records.len() as u64, "{}", case.id);
        tx.commit().unwrap();
    }

    // the rules-only path: No AI (the mode nobody chose), no embeddings, no provider
    let tok = Cl100k::new().unwrap();
    let st = classify_pending(&db, &clock, &ClassifyRun::new(&tok, None)).unwrap();
    assert_eq!((st.classified, st.mode.as_str()), (59, "no_ai"));

    let w = db.writer();
    let mut q = w
        .prepare(
            "SELECT r.text, r.kind, r.kind_conf, r.space_id, \
                    EXISTS (SELECT 1 FROM record_annotations a WHERE a.record_id = r.id AND a.field = 'kind') \
               FROM records r ORDER BY r.num",
        )
        .unwrap();
    let rows: Vec<(String, Option<String>, Option<f64>, Option<String>, bool)> = q
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), 59);
    let (mut decided, mut decided_ok, mut matched, mut matched_ok) = (0u32, 0u32, 0u32, 0u32);
    let (mut assigned, mut assigned_ok) = (0u32, 0u32);
    let mut wrong: Vec<String> = Vec::new();
    for (text, kind, conf, space, by_rule) in &rows {
        let (want_kind, want_space) = &expected[text];
        let ok = kind.as_deref() == Some(want_kind.as_str());
        if *by_rule {
            matched += 1;
            matched_ok += u32::from(ok);
            if conf.is_some_and(|c| c >= KIND_SURE) {
                decided += 1;
                decided_ok += u32::from(ok);
                if !ok {
                    let head: String = text.chars().take(40).collect();
                    wrong.push(format!(
                        "{head:?}: {} instead of {want_kind}",
                        kind.clone().unwrap()
                    ));
                }
            }
        }
        if let Some(space) = space {
            assigned += 1;
            assigned_ok += u32::from(&space_ids[space] == want_space);
        }
    }
    let total = 59.0;
    let share = |a: u32, b: u32| f64::from(a) / f64::from(b.max(1));
    println!(
        "classify gold, rules only (59 records, 12 conversations):\n\
         \x20 decided without a model (kind_conf >= 0.8): {decided} = {:.0} %  (spec §4.2: about 40 %)\n\
         \x20 kind correct among those:                   {decided_ok}/{decided} = {:.3}\n\
         \x20 kind correct where any rule matched:        {matched_ok}/{matched} = {:.3}\n\
         \x20 kind correct over all records:              {matched_ok}/59 = {:.3}  (the rest needs a model)\n\
         \x20 space assigned (keyword prior, no vectors): {assigned}/59, correct {assigned_ok}/{assigned} = {:.3}\n\
         \x20 sure but wrong: {wrong:#?}",
        f64::from(decided) / total * 100.0,
        share(decided_ok, decided),
        share(matched_ok, matched),
        f64::from(matched_ok) / total,
        share(assigned_ok, assigned),
    );
    // the value the spec names (§4.2): the rules decide about 40 % without a model
    assert!(f64::from(decided) / total >= 0.40, "{decided} of 59");
    // this test's own floors (the spec names no target for kind or space): the measured values
    assert_eq!(
        (decided, decided_ok),
        (33, 28),
        "sure rule decisions and how many are right"
    );
    assert_eq!(
        (matched, matched_ok),
        (50, 45),
        "all rule decisions and how many are right"
    );
    assert!(
        share(assigned_ok, assigned) >= 0.9,
        "{assigned_ok}/{assigned}"
    );
    assert!(assigned >= 20, "{assigned}");
    // the five the rules are sure of and get wrong are the known ones
    assert_eq!(wrong.len(), 5);
}

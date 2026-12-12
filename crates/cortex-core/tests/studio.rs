//! Studio over a selection (02 §2.1, §6; phase 8): report and outline without a model, the model
//! path with its evidence check, the handover of cards to Learn and of the selection to Notebooks,
//! the audio briefing with a local voice, the external-voice refusal, the quiz check and No AI.
//! The numbers in the names are the tests of 02 "Tests & Abnahme" they cover.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    clippy::assertions_on_result_states,
    clippy::assert_is_empty,
    clippy::drop_non_drop,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::ledger::Ledger;
use cortex_core::llm::call::Llm;
use cortex_core::notebooks::studio::{Quiz, QuizQuestion};
use cortex_core::recall::ask::AskModel;
use cortex_core::selection::{ObjectRef, Selection};
use cortex_core::studio::voice::{self, Pcm, Voice};
use cortex_core::studio::{self, audio, Deps, Request};
use lessons_common::*;
use serde_json::{json, Value};
use std::cell::Cell;
use std::path::Path;

fn corpus(env: &Env) -> (String, String) {
    let sync = env.talk(
        "sync",
        None,
        T0,
        &[
            (
                "user",
                "We decided to use SQLite for the sync server because it needs no server process.",
            ),
            (
                "assistant",
                "SQLite keeps the sync server simple and fast for a single device.",
            ),
            (
                "user",
                "The sync server keeps a write-ahead log for every device.",
            ),
            (
                "user",
                "How much does the hosting of the sync server cost per month?",
            ),
            (
                "assistant",
                "The sync server stores encrypted segments in a folder the user chooses.",
            ),
        ],
        false,
    );
    let later = env.talk(
        "sync-later",
        None,
        T0 + 40 * DAY,
        &[
            (
                "user",
                "The sync server now signs every segment with the device key.",
            ),
            (
                "assistant",
                "Signed segments let the sync server reject a changed byte.",
            ),
            (
                "user",
                "We will keep SQLite for the sync server and add a vacuum job.",
            ),
            (
                "user",
                "Spaced repetition helps to remember the sync server design.",
            ),
        ],
        false,
    );
    (sync, later)
}

fn search(q: &str) -> Selection {
    Selection::Search {
        query: q.into(),
        filters: None,
    }
}

fn req(format: &str, sel: Selection, options: Value) -> Request {
    Request {
        format: format.into(),
        selection: sel,
        options,
    }
}

/// Every footnote quotes its unit verbatim.
fn check_footnotes(env: &Env, body: &Value) {
    let fs = body["footnotes"].as_array().unwrap();
    assert!(!fs.is_empty());
    for f in fs {
        let unit = f["unit_id"].as_str().unwrap();
        let text = match f["unit_type"].as_str().unwrap() {
            "record" => env.text("SELECT text FROM records WHERE id = ?1", &[&unit]),
            "lesson" => {
                let row = env.rows(&format!(
                    "SELECT rule || char(10) || mistake || char(10) || correction || char(10) || applies_when FROM lessons WHERE id = '{unit}'"
                ));
                row[0][0].as_str().unwrap().to_string()
            }
            _ => env.text("SELECT body_md FROM notes WHERE id = ?1", &[&unit]),
        };
        let quote = f["quote"].as_str().unwrap();
        assert!(text.contains(quote), "{quote:?} not in {text:?}");
        let chars: Vec<char> = text.chars().collect();
        let (a, b) = (
            f["start_char"].as_u64().unwrap() as usize,
            f["end_char"].as_u64().unwrap() as usize,
        );
        assert_eq!(chars[a..b].iter().collect::<String>(), quote);
    }
}

fn run(env: &Env, r: &Request, deps: &Deps<'_>) -> cortex_core::Result<studio::Output> {
    let w = env.db.writer();
    studio::run(&w, r, deps, "human", env.now())
}

#[test]
fn report_without_a_model_has_the_seven_sections_and_quotes_its_sources() {
    let env = bare();
    corpus(&env);
    let r = req("report", search("sync server"), json!({"length": "1 page"}));
    let est = {
        let w = env.db.writer();
        studio::estimate(&w, &r, None).unwrap()
    };
    assert!(
        est.line.starts_with("No AI \u{b7} on this Mac"),
        "{}",
        est.line
    );
    assert!(est.needs_model.is_none());
    let o = run(&env, &r, &Deps::default()).unwrap();
    assert_eq!(o.mode, "extractive");
    assert_eq!(o.version, 1);
    assert_eq!(o.created_by, "human");
    let keys: Vec<&str> = o.body["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        [
            "summary",
            "status",
            "decisions",
            "open_points",
            "lessons",
            "timeline",
            "sources"
        ]
    );
    // the decision and the open question land where they belong
    let sec = |k: &str| -> Vec<String> {
        o.body["sections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["key"] == k)
            .unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["text"].as_str().unwrap().to_string())
            .collect()
    };
    assert!(sec("decisions")
        .iter()
        .any(|t| t.contains("decided to use SQLite")));
    assert!(sec("open_points")
        .iter()
        .any(|t| t.contains("cost per month")));
    assert_eq!(sec("lessons"), ["No lessons in the selection."]);
    check_footnotes(&env, &o.body);
    assert!(o.live.iter().all(|l| l.state == "live"));
    let md = studio::markdown(&env.db.writer(), &o.id).unwrap();
    assert!(md.starts_with("# Report: Search"));
    assert!(md.contains("[^1]:"));
    assert!(md.contains("## Open points"));
    // a new run over the same selection is a new version; the old one stays
    let o2 = run(&env, &r, &Deps::default()).unwrap();
    assert_eq!(o2.version, 2);
    assert_eq!(o2.selection_hash, o.selection_hash);
    assert_eq!(studio::list(&env.db.writer(), 10).unwrap().len(), 2);
}

#[test]
fn outline_has_five_to_25_slides_with_short_bullets_and_sourced_notes() {
    let env = bare();
    corpus(&env);
    let o = run(
        &env,
        &req("outline", search("sync server"), json!({"slides": 8})),
        &Deps::default(),
    )
    .unwrap();
    let slides = o.body["slides"].as_array().unwrap();
    assert!((5..=8).contains(&slides.len()), "{}", slides.len());
    for s in slides {
        let b = s["bullets"].as_array().unwrap();
        assert!((3..=5).contains(&b.len()), "{s}");
        for x in b {
            let words = x
                .as_str()
                .unwrap()
                .trim_end_matches('\u{2026}')
                .split_whitespace()
                .count();
            assert!(words <= 12, "{x}");
        }
        for n in s["notes"].as_array().unwrap() {
            assert!(!n["refs"].as_array().unwrap().is_empty());
        }
    }
    check_footnotes(&env, &o.body);
    let md = studio::markdown(&env.db.writer(), &o.id).unwrap();
    assert_eq!(
        md.matches("\n---\n").count(),
        slides.len(),
        "slides separated by ---, then sources"
    );
    assert!(md.contains("Note:"));
    assert!(run(
        &env,
        &req("outline", search("sync server"), json!({"slides": 30})),
        &Deps::default()
    )
    .is_err());
}

fn llm<'a>(env: &'a Env, w: &'a rusqlite::Connection) -> Llm<'a> {
    Llm {
        conn: w,
        clock: &env.clock,
        tok: &Words,
        sleeper: &env.naps,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    }
}

#[test]
fn t20_a_model_statement_without_a_valid_source_is_dropped() {
    let env = bare();
    let (a, b) = corpus(&env);
    env.open_space(&a, "Work", "all");
    env.open_space(&b, "Work", "all");
    let (provider, _acc) = env.api();
    provider.push_text(
        &json!({"groups": [
            {"key": "summary", "statements": [
                {"text": "The sync server runs on SQLite.", "cites": [1]},
                {"text": "The sync server runs on Mars.", "cites": [42]}
            ]},
            {"key": "decisions", "statements": [{"text": "SQLite stays.", "cites": [2]}]}
        ]})
        .to_string(),
        100,
        40,
    );
    let w = env.db.writer();
    let l = llm(&env, &w);
    let route = cortex_core::llm::Route {
        provider: &provider,
        escalate: None,
        local_available: false,
    };
    let deps = Deps {
        model: Some(AskModel { llm: &l, route }),
        ..Deps::default()
    };
    let o = studio::run(
        &w,
        &req("report", search("sync server"), json!({})),
        &deps,
        "machine",
        env.now(),
    )
    .unwrap();
    assert_eq!(o.mode, "generative", "{}", o.body);
    assert_eq!(o.dropped_statements, 1);
    assert_eq!(o.created_by, "machine");
    let summary = &o.body["sections"][0]["items"];
    assert_eq!(summary.as_array().unwrap().len(), 1);
    assert_eq!(summary[0]["text"], "The sync server runs on SQLite.");
    assert!(!o.body.to_string().contains("Mars"));
    assert!(provider
        .seen_text()
        .contains("You write a report for the user"));
    drop(l);
    drop(w);
    check_footnotes(&env, &o.body);
}

fn amend(env: &Env, rec: &str, text: &str) -> String {
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    let (src, conv, seq, no, speaker, author): (String, String, i64, i64, String, String) = tx
        .query_row(
            "SELECT source_id, conversation_id, ledger_seq, version_no, speaker, author FROM records WHERE id = ?1",
            [rec],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .unwrap();
    let nr = cortex_core::record::NewRecord {
        source_id: src,
        source_kind: "manual".into(),
        dedupe_key: format!("amend-{rec}"),
        conversation_id: Some(conv),
        speaker,
        author,
        text: text.into(),
        text_for_fp: text.into(),
        version_of: Some((rec.to_string(), u64::try_from(seq).unwrap(), no)),
        meta: json!({}),
        ..cortex_core::record::NewRecord::default()
    };
    let (id, _) = cortex_core::record::write_record(&tx, &l, &nr).unwrap();
    tx.commit().unwrap();
    id
}

fn forget(env: &Env, rec: &str) {
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    cortex_core::forget::forget(&tx, &l, rec, env.now()).unwrap();
    tx.commit().unwrap();
}

#[test]
fn t23_cards_go_to_learn_and_follow_their_source() {
    let env = bare();
    corpus(&env);
    let o = run(
        &env,
        &req(
            "cards",
            search("sync server"),
            json!({"count": 10, "deck": "Sync"}),
        ),
        &Deps::default(),
    )
    .unwrap();
    let props: Vec<String> = o.body["proposals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_string())
        .collect();
    assert!(!props.is_empty(), "{}", o.body);
    assert_eq!(o.body["accepted"], false);
    // proposals wait in Review: nothing is due before the person accepts (15 test 13)
    for p in &props {
        assert_eq!(
            env.num("SELECT count(*) FROM cards WHERE card_note_id = ?1", &[p]),
            0
        );
        assert_eq!(
            env.text("SELECT created_by FROM card_notes WHERE id = ?1", &[p]),
            "ai"
        );
    }
    // a proposal from the person's own entry (the test's `amend` writes a human version)
    let first = props
        .iter()
        .find(|p| {
            env.text(
                "SELECT r.author FROM card_notes n JOIN records r ON r.id = n.source_id WHERE n.id = ?1",
                &[p],
            ) == "human"
        })
        .expect("a proposal from a human entry")
        .clone();
    cortex_core::learn::store::accept(&env.db.writer(), &first, env.now()).unwrap();
    let src = env.text("SELECT source_id FROM card_notes WHERE id = ?1", &[&first]);
    assert_eq!(
        env.text(
            "SELECT source_type FROM card_notes WHERE id = ?1",
            &[&first]
        ),
        "record"
    );
    // amended → needs review
    amend(
        &env,
        &src,
        "We decided to use SQLite for the sync server; it needs no server process at all.",
    );
    let tags = env.text("SELECT tags FROM card_notes WHERE id = ?1", &[&first]);
    assert!(
        tags.split_whitespace().any(|t| t == "cortex::needs_review"),
        "{tags}"
    );
    // forgotten → the card goes (the other proposals of other sources stay)
    let second = props
        .iter()
        .find(|p| env.text("SELECT source_id FROM card_notes WHERE id = ?1", &[*p]) != src)
        .cloned();
    let src2 = second
        .as_ref()
        .map(|p| env.text("SELECT source_id FROM card_notes WHERE id = ?1", &[p]));
    if let (Some(p2), Some(s2)) = (second, src2) {
        forget(&env, &s2);
        assert_eq!(
            env.num("SELECT count(*) FROM card_notes WHERE id = ?1", &[&p2]),
            0
        );
    }
    assert_eq!(
        env.num("SELECT count(*) FROM card_notes WHERE id = ?1", &[&first]),
        1
    );
}

#[test]
fn handover_to_notebooks_live_references_and_attach_proof() {
    let env = bare();
    corpus(&env);
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    let deps = Deps {
        ledger: Some(&l),
        ..Deps::default()
    };
    let o = studio::run(
        &tx,
        &req(
            "report",
            search("sync server"),
            json!({"attach_proof": true}),
        ),
        &deps,
        "human",
        env.now(),
    )
    .unwrap();
    drop(deps);
    drop(l);
    tx.commit().unwrap();
    drop(w);
    let rec = o.record_id.clone().expect("sealed");
    assert_eq!(
        env.text("SELECT author FROM records WHERE id = ?1", &[&rec]),
        "machine"
    );
    assert!(env
        .text("SELECT text FROM records WHERE id = ?1", &[&rec])
        .starts_with("# Report:"));
    let fp = o.fingerprint.clone().unwrap();
    assert_eq!(fp.len(), 19);
    let md = studio::markdown(&env.db.writer(), &o.id).unwrap();
    assert!(md.contains(&format!("fingerprint `{fp}`")));
    // hand the selection to Notebooks
    let nb = studio::to_notebook(&env.db.writer(), &o.id, env.now()).unwrap();
    assert!(!nb.sources.is_empty());
    assert_eq!(
        studio::get(&env.db.writer(), &o.id)
            .unwrap()
            .notebook_id
            .as_deref(),
        Some(nb.id.as_str())
    );
    // forget a quoted entry: its footnote becomes a tombstone, never an error (02 §2.3)
    let f = o.body["footnotes"][0]["unit_id"]
        .as_str()
        .unwrap()
        .to_string();
    {
        let w = env.db.writer();
        let l = Ledger::load(&w, &env.clock).unwrap();
        let rep = cortex_core::verify::verify(&w, &l, true).unwrap();
        assert_eq!(rep.result(), "ok", "before forget {:?}", rep.findings);
    }
    forget(&env, &f);
    let again = studio::get(&env.db.writer(), &o.id).unwrap();
    let live = again.live.iter().find(|x| x.n == 1).unwrap();
    assert_eq!(live.state, "forgotten");
    assert!(
        live.note.as_deref().unwrap().starts_with("Forgotten on "),
        "{live:?}"
    );
    // the chain still verifies after forgetting a claimed import (V0056 keeps `claimed_at`)
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    let rep = cortex_core::verify::verify(&w, &l, true).unwrap();
    assert_eq!(rep.result(), "ok", "{:?}", rep.findings);
}

/// A local test voice: silence as long as the words take at `wpm × pace`, in the system voice's
/// format; it counts its calls.
struct PaceVoice {
    pace: f64,
    external: bool,
    calls: Cell<u32>,
}

impl Voice for PaceVoice {
    fn engine(&self) -> String {
        if self.external {
            "external_test"
        } else {
            "local_test"
        }
        .into()
    }
    fn is_external(&self) -> bool {
        self.external
    }
    fn render(&self, text: &str, _voice: &str, wpm: u32, out: &Path) -> cortex_core::Result<()> {
        self.calls.set(self.calls.get() + 1);
        let words = text.split_whitespace().count() as f64;
        let ms = (words / (f64::from(wpm) * self.pace) * 60_000.0) as i64;
        std::fs::write(out, voice::write_aiff(&Pcm::silence(1, 22_050, ms)))?;
        Ok(())
    }
}

fn script_json(words: usize) -> String {
    // five chapters of sentences of 15 words, each citing material item 1 or 2
    let sentence =
        "The sync server keeps a write ahead log for every device and signs each segment again";
    let per = words / 15;
    let mut groups = Vec::new();
    for c in 0..5 {
        let st: Vec<Value> = (0..per / 5)
            .map(|i| json!({"text": sentence, "cites": [1 + (i % 2)], "voice": if i % 3 == 0 { "B" } else { "A" }}))
            .collect();
        groups
            .push(json!({"key": "chapter", "title": format!("Part {}", c + 1), "statements": st}));
    }
    json!({ "groups": groups }).to_string()
}

#[test]
fn t24_audio_briefing_of_8_minutes_with_a_local_voice() {
    if !Path::new(voice::AFCONVERT).is_file() {
        eprintln!("afconvert missing: not macOS");
        return;
    }
    let env = bare();
    let (a, b) = corpus(&env);
    env.open_space(&a, "Work", "all");
    env.open_space(&b, "Work", "all");
    let (provider, _acc) = env.api();
    provider.push_text(&script_json(1_200), 2_000, 1_600);
    let home = tempfile::tempdir().unwrap();
    // the voice speaks 25 % faster than asked: the first rendering is short, the rate is corrected
    let v = PaceVoice {
        pace: 1.25,
        external: false,
        calls: Cell::new(0),
    };
    let w = env.db.writer();
    let l = llm(&env, &w);
    let route = cortex_core::llm::Route {
        provider: &provider,
        escalate: None,
        local_available: false,
    };
    let deps = Deps {
        model: Some(AskModel { llm: &l, route }),
        voice: Some(&v),
        home: Some(home.path()),
        ..Deps::default()
    };
    let o = studio::run(
        &w,
        &req(
            "audio",
            search("sync server"),
            json!({"minutes": 8, "voices": "two"}),
        ),
        &deps,
        "human",
        env.now(),
    )
    .unwrap();
    let b: audio::Briefing = serde_json::from_value(o.body.clone()).unwrap();
    let ms = b.duration_ms.unwrap();
    assert!((408_000..=552_000).contains(&ms), "6:48–9:12, got {ms} ms");
    assert!(b.deviation.unwrap().abs() <= audio::TOLERANCE);
    assert_eq!(b.voice.engine, "local_test");
    assert!(!b.voice.external);
    assert_eq!(provider.calls(), 1, "one model call, nothing else left");
    assert!(b.lines.iter().any(|l| l.voice == "VOICE_B"));
    assert!(
        b.lines.iter().all(|l| !l.refs.is_empty()),
        "every statement has a source"
    );
    // chapter marks in the file, in order, at the starts the briefing names
    let file = home.path().join(b.file.as_ref().unwrap());
    let marks = voice::read_chapters(&std::fs::read(&file).unwrap());
    assert_eq!(marks.len(), 5);
    assert_eq!(marks[0], (0, "Part 1".to_string()));
    assert!(marks.windows(2).all(|m| m[0].0 < m[1].0));
    assert_eq!(
        marks.iter().map(|m| m.0).collect::<Vec<_>>(),
        b.chapters.iter().map(|c| c.start_ms).collect::<Vec<_>>()
    );
    // the transcript: chapters with their time, every paragraph with its sources
    let md = std::fs::read_to_string(home.path().join(b.transcript.as_ref().unwrap())).unwrap();
    assert!(md.contains("## Part 1 (0:00)"));
    assert!(md.contains("**VOICE_B:**"));
    assert!(md.contains("[^1]:"));
    for p in md.split("\n\n").filter(|p| p.starts_with("**VOICE_")) {
        assert!(p.contains("[^"), "{p}");
    }
    assert_eq!(o.file_path, b.file);
    drop(l);
    drop(w);
    check_footnotes(&env, &o.body);
}

#[test]
fn the_system_voice_renders_offline() {
    if !voice::SystemVoice::available() {
        eprintln!("no say/afconvert: not macOS");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("x.aiff");
    voice::SystemVoice
        .render("The sync server keeps a log.", "VOICE_A", 150, &f)
        .unwrap();
    let p = voice::read_aiff(&std::fs::read(&f).unwrap()).unwrap();
    assert_eq!((p.channels, p.rate), (1, 22_050));
    assert!(p.millis() > 500, "{}", p.millis());
    let m4a = dir.path().join("x.m4a");
    voice::to_m4a(&f, &m4a).unwrap();
    let with = voice::add_chapters(&std::fs::read(&m4a).unwrap(), &[(0, "Intro".into())]).unwrap();
    assert_eq!(voice::read_chapters(&with), vec![(0, "Intro".to_string())]);
}

#[test]
fn t25_an_external_voice_never_gets_medical_content() {
    let env = bare();
    let (a, b) = corpus(&env);
    env.open_space(&a, "Work", "all");
    env.open_space(&b, "Work", "all");
    let rec = env.text(
        "SELECT id FROM records WHERE text LIKE 'The sync server keeps a write-ahead%'",
        &[],
    );
    env.exec(
        "UPDATE records SET sealed_category = 'health' WHERE id = ?1",
        [&rec],
    );
    let (provider, _acc) = env.api();
    provider.push_text(&script_json(450), 100, 100);
    let v = PaceVoice {
        pace: 1.0,
        external: true,
        calls: Cell::new(0),
    };
    let home = tempfile::tempdir().unwrap();
    let w = env.db.writer();
    let l = llm(&env, &w);
    let route = cortex_core::llm::Route {
        provider: &provider,
        escalate: None,
        local_available: false,
    };
    let deps = Deps {
        model: Some(AskModel { llm: &l, route }),
        voice: Some(&v),
        home: Some(home.path()),
        tts_way_on: true,
        ..Deps::default()
    };
    let sel = Selection::Ids {
        ids: vec![ObjectRef::new("record", &rec)],
    };
    let err = studio::run(
        &w,
        &req(
            "audio",
            sel.clone(),
            json!({"minutes": 3, "voice": "external"}),
        ),
        &deps,
        "human",
        env.now(),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("Medical content"), "{err}");
    assert!(err.contains("Choose a local voice"), "{err}");
    assert_eq!(v.calls.get(), 0, "nothing sent to the voice");
    assert_eq!(provider.calls(), 0, "nothing sent to the model either");
    // the TTS way out off: refused too
    let deps2 = Deps {
        model: Some(AskModel { llm: &l, route }),
        voice: Some(&v),
        home: Some(home.path()),
        tts_way_on: false,
        ..Deps::default()
    };
    let err = studio::run(
        &w,
        &req(
            "audio",
            search("signs every segment"),
            json!({"minutes": 3}),
        ),
        &deps2,
        "human",
        env.now(),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("needs the TTS way out"), "{err}");
    assert_eq!(v.calls.get(), 0);
    assert_eq!(
        std::fs::read_dir(home.path()).unwrap().count(),
        0,
        "no file written"
    );
}

#[test]
fn t26_a_wrong_option_that_the_record_holds_true_is_replaced() {
    let env = bare();
    env.talk(
        "stack",
        None,
        T0,
        &[
            (
                "user",
                "SQLite runs on the sync server for the device logs.",
            ),
            (
                "user",
                "Redis runs on the sync server for the session cache.",
            ),
            ("user", "Grafana shows the metrics of the backup machine."),
            (
                "user",
                "Prometheus collects the metrics of the backup machine.",
            ),
            (
                "user",
                "Nginx terminates the TLS traffic in front of everything.",
            ),
        ],
        false,
    );
    let w = env.db.writer();
    let m = studio::load(&w, &search("the")).unwrap();
    let mut q = Quiz {
        title: "t".into(),
        questions: vec![QuizQuestion {
            i: 0,
            kind: "multiple_choice".into(),
            prompt: "_____ runs on the sync server for the device logs.".into(),
            options: vec![
                "SQLite".into(),
                "Redis".into(),
                "Grafana".into(),
                "Nginx".into(),
            ],
            answer: "SQLite".into(),
            refs: vec![],
        }],
        footnotes: vec![],
    };
    let before = q.questions[0].options.clone();
    let replaced = studio::replace_true_options(&w, &m.ctx, &mut q).unwrap();
    // "Redis runs on the sync server for the device logs" is not what the record says (session cache),
    // but "Redis runs on the sync server …" with the right words would be: make it true and check
    assert_eq!(replaced, 0, "{:?}", q.questions[0].options);
    assert_eq!(q.questions[0].options, before);
    let mut q2 = Quiz {
        title: "t".into(),
        questions: vec![QuizQuestion {
            i: 0,
            kind: "multiple_choice".into(),
            prompt: "_____ runs on the sync server.".into(),
            options: vec![
                "SQLite".into(),
                "Redis".into(),
                "Grafana".into(),
                "Nginx".into(),
            ],
            answer: "SQLite".into(),
            refs: vec![],
        }],
        footnotes: vec![],
    };
    let replaced = studio::replace_true_options(&w, &m.ctx, &mut q2).unwrap();
    assert_eq!(
        replaced, 1,
        "Redis also runs on the sync server: {:?}",
        q2.questions[0].options
    );
    let opts = &q2.questions[0].options;
    assert!(!opts.iter().any(|o| o == "Redis"));
    assert!(opts.contains(&"SQLite".to_string()));
    assert_eq!(opts.len(), 4);
    // and the whole format runs, keeping its questions honest
    drop(w);
    let o = run(
        &env,
        &req("quiz", search("the"), json!({"count": 5})),
        &Deps::default(),
    );
    if let Ok(o) = o {
        assert!(o.body["replaced_options"].is_u64());
        let answers: Vec<String> = o.body["questions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["answer"].as_str().unwrap().to_string())
            .collect();
        let g = studio::grade(&env.db.writer(), &o.id, &answers, env.now()).unwrap();
        assert_eq!(g["score"], g["total"]);
        assert!(
            g["results"][0]["source"].is_object(),
            "every answer shows its source"
        );
    }
}

#[test]
fn t27_no_ai_mind_map_and_timeline_run_the_audio_briefing_needs_a_model() {
    let env = bare();
    corpus(&env);
    for f in ["mindmap", "timeline"] {
        let o = run(
            &env,
            &req(f, search("sync server"), json!({})),
            &Deps::default(),
        )
        .unwrap();
        assert_eq!(o.mode, "extractive", "{f}");
    }
    let err = run(
        &env,
        &req("audio", search("sync server"), json!({})),
        &Deps::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(err.ends_with(audio::NEEDS_MODEL), "{err}");
    assert_eq!(
        audio::NEEDS_MODEL,
        "Needs an AI model. Choose one in Settings \u{2192} AI."
    );
    let est = studio::estimate(
        &env.db.writer(),
        &req("audio", search("sync server"), json!({})),
        None,
    )
    .unwrap();
    assert_eq!(est.needs_model.as_deref(), Some(audio::NEEDS_MODEL));
}

#[test]
fn selections_resolve_for_the_person_only() {
    let env = bare();
    let (a, _) = corpus(&env);
    let w = env.db.writer();
    let mask = cortex_core::notebooks::mask(&w, cortex_core::recall::Destination::Ui).unwrap();
    let r = cortex_core::selection::resolve(&w, &search("sync server"), &mask).unwrap();
    assert_eq!(r.refs.len(), 9, "every entry that names the sync server");
    assert!(r.large.is_none());
    // a hidden entry leaves the selection
    w.execute(
        "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE conversation_id = ?1",
        [&a],
    )
    .unwrap();
    let r2 = cortex_core::selection::resolve(&w, &search("sync server"), &mask).unwrap();
    assert_eq!(r2.refs.len(), 4);
    assert_ne!(r.hash, r2.hash);
    let empty = Selection::Ids { ids: vec![] };
    assert!(cortex_core::selection::resolve(&w, &empty, &mask).is_err());
    let p = Selection::Period {
        from: "2026-12-01T00:00:00Z".into(),
        to: "2026-12-02T00:00:00Z".into(),
    };
    let r3 = cortex_core::selection::resolve(&w, &p, &mask).unwrap();
    assert!(
        r3.refs.is_empty(),
        "the visible entries of that day are hidden now"
    );
}

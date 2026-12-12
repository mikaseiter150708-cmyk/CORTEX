//! Steps 5.5 and 5.9 (05 §10, §11, §13): preferences, decisions, directions, dead ends and outcomes
//! — jobs J7 `extract_prefs_decisions`, J8 `extract_directions`, J9 `detect_outcomes` — on invented
//! conversations. The model path runs against `llm::FakeProvider` only.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::format_push_string,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::directions::{self, store as dstore};
use cortex_core::embed::FakeEmbedder;
use cortex_core::lessons::Deps;
use cortex_core::prefs::{self, store as pstore};
use cortex_core::{jobs, ledger::Ledger};
use lessons_common::*;
use rusqlite::params;
use serde_json::{json, Value};

/// 05 §11.5.
const SQLITE: &[Row] = &[
    (
        "user",
        "wir bleiben bei sqlite + sqlcipher, postgres ist overkill für eine lokale app",
    ),
    (
        "assistant",
        "Okay. Soll ich trotzdem eine Abstraktion für Postgres vorsehen?",
    ),
    (
        "user",
        "nein. und antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe",
    ),
];

/// 05 §13.5.
const CANVAS: &[Row] = &[
    ("user", "was wäre, wenn die notes direkt als obsidian canvas rauskommen?"),
    ("assistant", "Möglich: .canvas ist JSON mit nodes und edges …"),
    ("user", "ich hab gestern versucht die embeddings mit nomic-embed in rust direkt zu laden, ging nicht, ort crasht auf intel macs"),
];

fn example_11_5() -> Value {
    json!({"preferences":[{"statement":"Wants answers in German, even when writing in English.","scope":"global","strength_cue":"absolute","topic":"language","confidence":0.95,"evidence":[{"r":"r3","quote":"antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe"}]}],
     "decisions":[
      {"title":"SQLite + SQLCipher als Datenbank","decision":"Die App nutzt SQLite mit SQLCipher.","reasoning":"Postgres ist für eine lokale App overkill.","alternatives":[{"name":"Postgres","why_not":"overkill für eine lokale app"}],"decided_at":"2026-11-30","scope":"project","reverses_known":null,"confidence":0.95,"evidence":[{"r":"r1","quote":"wir bleiben bei sqlite + sqlcipher"}]},
      {"title":"Keine Postgres-Abstraktion","decision":"Es wird keine Abstraktionsschicht für Postgres vorgesehen.","reasoning":"","alternatives":[],"decided_at":"2026-11-30","scope":"project","reverses_known":null,"confidence":0.85,"evidence":[{"r":"r3","quote":"nein."}]}]})
}

fn example_13_5() -> Value {
    json!({"directions":[{"statement":"Export CORTEX notes directly as Obsidian .canvas files.","kind":"idea","author":"human","known_id":null,"confidence":0.85,"evidence":[{"r":"r1","quote":"was wäre, wenn die notes direkt als obsidian canvas rauskommen?"}]}],
     "dead_ends":[{"statement":"Loading nomic-embed embeddings directly in Rust via ort.","reason":"ort crashes on Intel Macs.","kind":"failed_attempt","direction_ref":null,"confidence":0.9,"evidence":[{"r":"r3","quote":"ging nicht, ort crasht auf intel macs"}]}],
     "outcomes":[]})
}

fn run(env: &Env, step: &str, deps: &Deps<'_>, payload: &Value) -> Value {
    let job = env.queue(step, payload);
    match step {
        prefs::STEP => prefs::run_job(&env.db, &env.clock, &job, deps),
        directions::STEP_DIRECTIONS => {
            directions::run_directions_job(&env.db, &env.clock, &job, deps)
        }
        _ => directions::run_outcomes_job(&env.db, &env.clock, &job, deps),
    }
    .unwrap()
}

fn j7(env: &Env, deps: &Deps<'_>) -> Value {
    run(env, prefs::STEP, deps, &json!({}))
}

fn j8(env: &Env, deps: &Deps<'_>) -> Value {
    run(env, directions::STEP_DIRECTIONS, deps, &json!({}))
}

fn j9(env: &Env, deps: &Deps<'_>) -> Value {
    run(env, directions::STEP_OUTCOMES, deps, &json!({}))
}

fn no_ai() -> Deps<'static> {
    Deps::no_ai(&Words)
}

fn records(env: &Env, conv: &str) -> Vec<String> {
    env.rows(&format!(
        "SELECT id FROM records WHERE conversation_id = '{conv}' ORDER BY position, num"
    ))
    .iter()
    .map(|r| r[0].as_str().unwrap().to_string())
    .collect()
}

/// The evidence of an object, read back from the records: (speaker, the quoted words).
fn quotes(env: &Env, object_type: &str, id: &str) -> Vec<(String, String)> {
    env.rows(&format!(
        "SELECT r.speaker, substr(r.text, p.quote_start + 1, p.quote_end - p.quote_start) \
           FROM provenance p JOIN records r ON r.id = p.record_id \
          WHERE p.object_type = '{object_type}' AND p.object_id = '{id}' ORDER BY r.num, p.quote_start"
    ))
    .iter()
    .map(|r| {
        (
            r[0].as_str().unwrap().to_string(),
            r[1].as_str().unwrap().to_string(),
        )
    })
    .collect()
}

fn candidate_quotes(env: &Env, id: &str) -> Vec<(String, String)> {
    env.rows(&format!(
        "SELECT e.role, substr(r.text, e.quote_start + 1, e.quote_end - e.quote_start) \
           FROM memory_candidate_evidence e JOIN records r ON r.id = e.record_id \
          WHERE e.candidate_id = '{id}' ORDER BY e.role DESC, r.num"
    ))
    .iter()
    .map(|r| {
        (
            r[0].as_str().unwrap().to_string(),
            r[1].as_str().unwrap().to_string(),
        )
    })
    .collect()
}

fn mark(env: &Env, object_type: &str, id: &str, field: &str) {
    env.exec(
        "INSERT INTO human_overrides(object_type, object_id, field, value, created_at) VALUES (?1, ?2, ?3, NULL, ?4)",
        params![object_type, id, field, T0],
    );
}

// ------------------------------------------------------------------------------------- J7, No AI

#[test]
fn without_a_model_the_lexicon_proposes_and_nothing_becomes_active() {
    let env = bare();
    let conv = env.talk(
        "sqlite",
        Some("/Users/lena/code/cortex"),
        T0 - HOUR,
        SQLITE,
        false,
    );
    // G03: a short "no" to a question
    let g03 = env.talk(
        "g03",
        None,
        T0,
        &[
            ("assistant", "Soll ich die alte Version löschen?"),
            ("user", "nein"),
        ],
        false,
    );
    let before = env.originals();
    let d = j7(&env, &no_ai());
    assert_eq!(
        json!([
            d["conversations"],
            d["selected"],
            d["candidates"],
            d["preferences"],
            d["decisions"]
        ]),
        json!([2, 2, 3, 0, 0]),
        "{d}"
    );
    assert_eq!(env.num("SELECT count(*) FROM preferences", &[]), 0);
    assert_eq!(env.num("SELECT count(*) FROM decisions", &[]), 0);
    let cands = env.objects(
        "SELECT * FROM memory_candidates ORDER BY kind DESC, created_at, id",
        &[],
    );
    assert_eq!(cands.len(), 3);
    let (p, bleiben, nein) = (&cands[0], &cands[1], &cands[2]);
    assert_eq!(
        json!([p["kind"], p["signal"], p["status"], p["conversation_id"]]),
        json!(["preference", "bitte immer", "open", conv])
    );
    assert_eq!(
        p["statement"],
        "und antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe"
    );
    assert_eq!(p["detail_json"], json!({"base": 0.9}).to_string());
    assert_eq!(
        candidate_quotes(&env, p["id"].as_str().unwrap()),
        [(
            "statement".to_string(),
            "und antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe".to_string()
        )]
    );
    assert_eq!(
        json!([bleiben["kind"], bleiben["signal"]]),
        json!(["decision", "bleiben bei"])
    );
    assert_eq!(
        json!([nein["kind"], nein["signal"], nein["conversation_id"]]),
        json!(["decision", "yes_no", g03])
    );
    assert_eq!(
        nein["statement"],
        "Soll ich die alte Version löschen? \u{2013} nein"
    );
    assert_eq!(
        candidate_quotes(&env, nein["id"].as_str().unwrap()),
        [
            ("statement".to_string(), "nein".to_string()),
            (
                "question".to_string(),
                "Soll ich die alte Version löschen?".to_string()
            )
        ]
    );
    // each has its card, and the run says that no model was involved
    let cards = env.rows(
        "SELECT i.kind, i.object_type, i.status, c.id = i.object_id AND c.inbox_id = i.id \
           FROM inbox_items i JOIN memory_candidates c ON c.inbox_id = i.id ORDER BY i.kind",
    );
    assert_eq!(
        cards,
        [
            json!(["decision_candidate", "memory_candidate", "open", 1]),
            json!(["decision_candidate", "memory_candidate", "open", 1]),
            json!(["preference_candidate", "memory_candidate", "open", 1]),
        ]
    );
    let run = env.run(d["run_id"].as_str().unwrap());
    assert_eq!(
        json!([
            run["step"],
            run["mode"],
            run["model"],
            run["prompt_version"],
            run["status"],
            run["input_count"],
            run["output_count"]
        ]),
        json!([
            "extract_prefs_decisions",
            "no_ai",
            null,
            "prefs_lexicon.v1",
            "ok",
            2,
            3
        ])
    );
    assert!(run["agent"].as_str().unwrap().starts_with("cortex.prefs@"));
    assert_eq!(
        env.num(
            "SELECT count(*) FROM memory_candidates WHERE run_id = ?1",
            &[&d["run_id"].as_str().unwrap()]
        ),
        3
    );
    // nothing is due a second time, and the records are as they were
    let again = j7(&env, &no_ai());
    assert_eq!(
        json!([again["conversations"], again["candidates"]]),
        json!([0, 0])
    );
    assert_eq!(env.originals(), before);
    env.verify_ok();
}

#[test]
fn a_person_accepts_or_dismisses_a_candidate_and_that_stays() {
    let env = bare();
    env.talk("sqlite", None, T0 - HOUR, SQLITE, false);
    j7(&env, &no_ai());
    let id = |kind: &str| env.text("SELECT id FROM memory_candidates WHERE kind = ?1", &[&kind]);
    let (pref_c, dec_c) = (id("preference"), id("decision"));
    let w = env.db.writer();
    let listed = pstore::open_candidates(&w).unwrap();
    assert_eq!(listed.len(), 2);
    let pref = pstore::accept(&w, &pref_c, Some("Wants answers in German."), T0)
        .unwrap()
        .unwrap();
    assert!(pstore::dismiss(&w, &dec_c, T0).unwrap());
    // decided once
    assert!(pstore::accept(&w, &pref_c, None, T0).unwrap().is_none());
    assert!(!pstore::dismiss(&w, &dec_c, T0).unwrap());
    drop(w);
    let row = env
        .objects("SELECT * FROM preferences WHERE id = ?1", &[&pref])
        .pop()
        .unwrap();
    assert_eq!(
        json!([
            row["statement"],
            row["status"],
            row["created_by"],
            row["scope"],
            row["strength"],
            row["confidence"]
        ]),
        json!([
            "Wants answers in German.",
            "active",
            "user",
            "global",
            0.9,
            1.0
        ])
    );
    assert_eq!(
        row["statement_src"],
        "und antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe"
    );
    assert_eq!(
        quotes(&env, "preference", &pref),
        [(
            "user".to_string(),
            "und antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe".to_string()
        )]
    );
    assert_eq!(
        env.rows("SELECT c.status, c.object_id IS NOT NULL, i.status FROM memory_candidates c JOIN inbox_items i ON i.id = c.inbox_id ORDER BY c.kind"),
        [json!(["dismissed", 0, "dismissed"]), json!(["accepted", 1, "resolved"])]
    );
    // the same words in a later conversation are not proposed again
    env.talk("later", None, T0 + DAY, SQLITE, false);
    let d = j7(&env, &no_ai());
    assert_eq!(
        json!([d["selected"], d["candidates"]]),
        json!([1, 0]),
        "{d}"
    );
    assert_eq!(env.num("SELECT count(*) FROM memory_candidates", &[]), 2);
    assert_eq!(
        env.num(
            "SELECT count(*) FROM inbox_items WHERE status = 'open'",
            &[]
        ),
        0
    );
}

// ---------------------------------------------------------------------------------- J7, a model

#[test]
fn example_11_5_through_a_model_one_preference_two_decisions_one_dead_end() {
    let env = bare();
    let (fake, _account) = env.api();
    let conv = env.talk(
        "sqlite",
        Some("/Users/lena/code/cortex"),
        T0 - HOUR,
        SQLITE,
        false,
    );
    env.open_space(&conv, "Building", "all");
    let recs = records(&env, &conv);
    let before = env.originals();
    fake.push_text(&example_11_5().to_string(), 900, 300);
    let ai = env.ai(&fake);
    let d = j7(&env, &env.deps(Some(&ai), None));
    assert_eq!(
        json!([
            d["selected"],
            d["preferences"],
            d["decisions"],
            d["dead_ends"],
            d["candidates"],
            d["dropped"]
        ]),
        json!([1, 1, 2, 1, 0, 0]),
        "{d}"
    );
    assert_eq!(fake.calls(), 1);
    // what was sent: the records under handles, the context, the delivered prompt
    let seen = fake.seen_text();
    assert!(seen.contains("<r id=\"r3\" speaker=\"user\""), "{seen}");
    assert!(seen.contains("known_preferences: (none)") && seen.contains("known_decisions: (none)"));
    assert!(seen.contains("one short third-person sentence in English"));
    assert!(!seen.contains(&recs[0]));
    // test case 33: the preference is English, the original words stay next to it
    let p = env.objects("SELECT * FROM preferences", &[]).pop().unwrap();
    assert_eq!(
        json!([
            p["statement"],
            p["scope"],
            p["scope_id"],
            p["topic"],
            p["status"],
            p["strength"],
            p["confidence"]
        ]),
        json!([
            "Wants answers in German, even when writing in English.",
            "global",
            null,
            "language",
            "active",
            0.9,
            0.95
        ])
    );
    assert_eq!(
        p["statement_src"],
        "antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe"
    );
    assert!(p["created_by"]
        .as_str()
        .unwrap()
        .starts_with("cortex.prefs@"));
    assert_eq!(
        quotes(&env, "preference", p["id"].as_str().unwrap()),
        [(
            "user".to_string(),
            "antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe".to_string()
        )]
    );
    let decs = env.objects("SELECT * FROM decisions ORDER BY title DESC", &[]);
    assert_eq!(decs.len(), 2);
    let (sqlite, none) = (&decs[0], &decs[1]);
    assert_eq!(
        json!([
            sqlite["title"],
            sqlite["decision"],
            sqlite["reasoning"],
            sqlite["scope"],
            sqlite["status"]
        ]),
        json!([
            "SQLite + SQLCipher als Datenbank",
            "Die App nutzt SQLite mit SQLCipher.",
            "Postgres ist für eine lokale App overkill.",
            "project",
            "active"
        ])
    );
    assert!(sqlite["scope_id"].as_str().unwrap().starts_with("prj_"));
    assert_eq!(
        serde_json::from_str::<Value>(sqlite["alternatives"].as_str().unwrap()).unwrap(),
        json!([{"name": "Postgres", "option": "Postgres", "why_not": "overkill für eine lokale app"}])
    );
    // decided when the record was written
    assert_eq!(
        sqlite["decided_at"],
        json!(env.num("SELECT created_at FROM records WHERE id = ?1", &[&recs[0]]))
    );
    assert_eq!(
        quotes(&env, "decision", sqlite["id"].as_str().unwrap()),
        [(
            "user".to_string(),
            "wir bleiben bei sqlite + sqlcipher".to_string()
        )]
    );
    assert_eq!(
        quotes(&env, "decision", none["id"].as_str().unwrap()),
        [("user".to_string(), "nein.".to_string())]
    );
    // the rejected alternative is a dead end with its reason (§13.1)
    let dead = env.objects("SELECT * FROM dead_ends", &[]).pop().unwrap();
    assert_eq!(
        json!([
            dead["statement"],
            dead["reason"],
            dead["kind"],
            dead["project_id"]
        ]),
        json!([
            "Postgres",
            "overkill für eine lokale app",
            "rejected_option",
            sqlite["scope_id"]
        ])
    );
    assert_eq!(
        dead["first_seq"],
        json!(env.num("SELECT ledger_seq FROM records WHERE id = ?1", &[&recs[0]]))
    );
    assert_eq!(
        env.rows("SELECT from_type, to_type, rel FROM links"),
        [json!(["dead_end", "decision", "derived_from"])]
    );
    // every object names the run; the run names the model; evidence names records, never handles
    let run_id = d["run_id"].as_str().unwrap();
    let run = env.run(run_id);
    assert_eq!(
        json!([
            run["mode"],
            run["provider"],
            run["model"],
            run["prompt_version"],
            run["schema_version"],
            run["status"],
            run["tokens_in"],
            run["tokens_out"],
            run["output_count"]
        ]),
        json!([
            "api",
            "anthropic",
            "test-model",
            "prefs_decisions.v2",
            "prefs_decisions.v2",
            "ok",
            900,
            300,
            4
        ])
    );
    for table in ["preferences", "decisions", "dead_ends"] {
        assert_eq!(
            env.num(
                &format!("SELECT count(*) FROM {table} WHERE run_id IS NOT ?1"),
                &[&run_id]
            ),
            0,
            "{table}"
        );
    }
    assert_eq!(
        env.num("SELECT count(*) FROM provenance WHERE record_id NOT LIKE 'rec_%' OR quote_start IS NULL", &[]),
        0
    );
    assert_eq!(env.num("SELECT count(*) FROM provenance", &[]), 4);
    assert_eq!(env.originals(), before);
    env.verify_ok();
    // a second look at the same conversation (it grew) joins what is there
    env.more(
        "sqlite",
        Some("/Users/lena/code/cortex"),
        3,
        &[("assistant", "In Ordnung.")],
    );
    env.open_space(&conv, "Building", "all");
    fake.push_text(&example_11_5().to_string(), 900, 300);
    let d = j7(&env, &env.deps(Some(&ai), None));
    assert_eq!(
        json!([
            d["preferences"],
            d["decisions"],
            d["joined"],
            d["dead_ends"]
        ]),
        json!([0, 0, 3, 0]),
        "{d}"
    );
    let seen = fake.seen_text();
    assert!(seen.contains("P1: Wants answers in German, even when writing in English."));
    assert!(seen.contains("D1: ") && seen.contains("D2: "));
    assert_eq!(env.num("SELECT count(*) FROM preferences", &[]), 1);
    assert_eq!(env.num("SELECT count(*) FROM decisions", &[]), 2);
    assert_eq!(env.num("SELECT count(*) FROM dead_ends", &[]), 1);
}

fn pref_answer(statement: &str, cue: &str, quote: &str) -> Value {
    json!({"preferences":[{"statement":statement,"scope":"global","strength_cue":cue,"topic":"language","confidence":0.8,
            "evidence":[{"r":"r1","quote":quote}]}],"decisions":[]})
}

#[test]
fn strength_grows_with_conversations_and_a_new_wish_replaces_the_old_one() {
    let env = bare();
    let (fake, _account) = env.api();
    let embedder = FakeEmbedder::new("fake-e5", 384);
    let ai = env.ai(&fake);
    let deps = env.deps(Some(&ai), Some(&embedder));
    let talk = |name: &str, at: i64, text: &'static str| {
        let conv = env.talk(
            name,
            None,
            at,
            &[("user", text), ("assistant", "Ok.")],
            false,
        );
        env.open_space(&conv, "Building", "all");
        conv
    };
    talk("a", T0 - 5 * DAY, "ich bevorzuge antworten auf deutsch");
    fake.push_text(
        &pref_answer(
            "Prefers answers in German.",
            "clear",
            "ich bevorzuge antworten auf deutsch",
        )
        .to_string(),
        500,
        100,
    );
    let d = j7(&env, &deps);
    assert_eq!(d["preferences"], 1, "{d}");
    let first = env.text("SELECT id FROM preferences", &[]);
    assert_eq!(env.rows("SELECT strength FROM preferences"), [json!([0.7])]);
    // said again elsewhere, in nearly the same words: one row, more strength (0.7 + 0.15)
    talk("b", T0 - 4 * DAY, "ich bevorzuge deutsch für antworten");
    fake.push_text(
        &pref_answer(
            "Prefers answers in German!",
            "clear",
            "ich bevorzuge deutsch für antworten",
        )
        .to_string(),
        500,
        100,
    );
    let d = j7(&env, &deps);
    assert_eq!(json!([d["preferences"], d["joined"]]), json!([0, 1]), "{d}");
    assert_eq!(
        env.rows("SELECT id, strength, status FROM preferences"),
        [json!([first, 0.85, "active"])]
    );
    assert_eq!(quotes(&env, "preference", &first).len(), 2);
    // §10.4: "lieber doch" takes it back — the old one is superseded, the new one is active
    talk(
        "c",
        T0 - 3 * DAY,
        "ab jetzt doch lieber englisch als antwortsprache",
    );
    fake.push_text(
        &pref_answer(
            "Wants English as the answer language.",
            "absolute",
            "ab jetzt doch lieber englisch als antwortsprache",
        )
        .to_string(),
        500,
        100,
    );
    let d = j7(&env, &deps);
    assert_eq!(
        json!([d["preferences"], d["superseded"], d["conflicts"]]),
        json!([1, 1, 0]),
        "{d}"
    );
    let second = env.text("SELECT id FROM preferences WHERE status = 'active'", &[]);
    assert_eq!(
        env.rows("SELECT status, superseded_by FROM preferences WHERE id <> (SELECT id FROM preferences WHERE status = 'active')"),
        [json!(["archived", second])]
    );
    assert_eq!(
        env.rows("SELECT from_id, to_id, rel FROM links"),
        [json!([second, first, "supersedes"])]
    );
    // the person confirmed the new one: the next contradiction does not replace it, it asks
    mark(&env, "preference", &second, "confirmed");
    talk(
        "d",
        T0 - 2 * DAY,
        "ab jetzt nicht mehr englisch, antworte französisch",
    );
    fake.push_text(
        &pref_answer(
            "Wants answers in French.",
            "clear",
            "ab jetzt nicht mehr englisch, antworte französisch",
        )
        .to_string(),
        500,
        100,
    );
    let d = j7(&env, &deps);
    assert_eq!(
        json!([d["preferences"], d["superseded"], d["conflicts"]]),
        json!([1, 0, 1]),
        "{d}"
    );
    assert_eq!(
        env.rows(&format!(
            "SELECT status, superseded_by FROM preferences WHERE id = '{second}'"
        )),
        [json!(["active", null])]
    );
    assert_eq!(
        env.rows("SELECT kind, object_id, status FROM inbox_items"),
        [json!(["preference_conflict", second, "open"])]
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM preferences WHERE status = 'active'",
            &[]
        ),
        2
    );
}

fn decision_answer(
    title: &str,
    decision: &str,
    alternatives: Value,
    reverses: Value,
    quote: &str,
) -> Value {
    json!({"preferences":[],"decisions":[{"title":title,"decision":decision,"reasoning":"","alternatives":alternatives,
            "decided_at":"2026-11-20","scope":"global","reverses_known":reverses,"confidence":0.9,
            "evidence":[{"r":"r1","quote":quote}]}]})
}

#[test]
fn a_decision_is_revisited_reversed_or_replaced_and_the_persons_own_stays() {
    let env = bare();
    let (fake, _account) = env.api();
    let ai = env.ai(&fake);
    let deps = env.deps(Some(&ai), None);
    let talk = |name: &str, at: i64, text: &'static str| {
        let conv = env.talk(
            name,
            None,
            at,
            &[("user", text), ("assistant", "Ok.")],
            false,
        );
        env.open_space(&conv, "Building", "all");
        conv
    };
    talk(
        "a",
        T0 - 9 * DAY,
        "wir nehmen tauri, electron ist zu schwer",
    );
    fake.push_text(
        &decision_answer(
            "Desktop framework",
            "Use Tauri, not Electron.",
            json!([{"name": "Electron", "why_not": "zu schwer"}]),
            Value::Null,
            "wir nehmen tauri",
        )
        .to_string(),
        500,
        100,
    );
    let d = j7(&env, &deps);
    assert_eq!(
        json!([d["decisions"], d["dead_ends"]]),
        json!([1, 1]),
        "{d}"
    );
    let tauri = env.text("SELECT id FROM decisions", &[]);
    // §11.2 revisited: a later conversation names the alternative, nothing is decided anew. It is
    // not selected by any signal, so no model is asked — the mark needs none.
    let later = talk(
        "b",
        T0 - 8 * DAY,
        "sollten wir nicht electron noch einmal anschauen",
    );
    let asked = fake.calls();
    let d = j7(&env, &deps);
    assert_eq!(json!([d["selected"], d["revisited"]]), json!([0, 1]), "{d}");
    assert_eq!(fake.calls(), asked);
    let said_at = env.num(
        "SELECT created_at FROM records WHERE conversation_id = ?1 AND speaker = 'user'",
        &[&later],
    );
    assert_eq!(
        env.rows("SELECT status, revisited_at FROM decisions"),
        [json!(["revisited", said_at])]
    );
    // reversed: the model names the known decision it overturns
    talk(
        "c",
        T0 - 7 * DAY,
        "entschieden: wir gehen mit electron, tauri fehlt das plugin",
    );
    fake.push_text(
        &decision_answer(
            "Desktop framework again",
            "Use Electron after all.",
            json!([]),
            json!("D1"),
            "wir gehen mit electron",
        )
        .to_string(),
        500,
        100,
    );
    let d = j7(&env, &deps);
    assert_eq!(
        json!([d["decisions"], d["superseded"]]),
        json!([1, 1]),
        "{d}"
    );
    assert!(fake
        .seen_text()
        .contains("D1: Desktop framework: Use Tauri, not Electron."));
    let electron = env.text("SELECT id FROM decisions WHERE status = 'active'", &[]);
    assert_eq!(
        env.rows(&format!(
            "SELECT status, superseded_by FROM decisions WHERE id = '{tauri}'"
        )),
        [json!(["reversed", electron])]
    );
    assert_eq!(
        env.text("SELECT reverses FROM decisions WHERE id = ?1", &[&electron]),
        tauri
    );
    // replaced: the same question (same title), another answer that is not the opposite
    talk("d", T0 - 6 * DAY, "final: electron 33 statt 31");
    fake.push_text(
        &decision_answer(
            "Desktop framework again",
            "Use Electron 33.",
            json!([]),
            Value::Null,
            "final: electron 33 statt 31",
        )
        .to_string(),
        500,
        100,
    );
    let d = j7(&env, &deps);
    assert_eq!(
        json!([d["decisions"], d["superseded"]]),
        json!([1, 1]),
        "{d}"
    );
    let v33 = env.text("SELECT id FROM decisions WHERE status = 'active'", &[]);
    assert_eq!(
        env.rows(&format!(
            "SELECT status, superseded_by FROM decisions WHERE id = '{electron}'"
        )),
        [json!(["archived", v33])]
    );
    // the person's own decision is never reversed by a run: a card instead
    env.exec(
        "UPDATE decisions SET created_by = 'user' WHERE id = ?1",
        params![v33],
    );
    talk("e", T0 - 5 * DAY, "decided: back to tauri");
    fake.push_text(
        &decision_answer(
            "Framework",
            "Go back to Tauri.",
            json!([]),
            json!("D1"),
            "decided: back to tauri",
        )
        .to_string(),
        500,
        100,
    );
    let d = j7(&env, &deps);
    assert_eq!(
        json!([d["decisions"], d["superseded"], d["conflicts"]]),
        json!([1, 0, 1]),
        "{d}"
    );
    assert_eq!(
        env.rows(&format!(
            "SELECT status, superseded_by FROM decisions WHERE id = '{v33}'"
        )),
        [json!(["active", null])]
    );
    assert_eq!(
        env.rows("SELECT kind, object_id FROM inbox_items"),
        [json!(["decision_conflict", v33])]
    );
}

#[test]
fn where_no_model_may_read_the_lexicon_takes_over_and_a_pause_holds() {
    let env = bare();
    let (fake, _account) = env.api();
    // a space no AI may read: the gate refuses, the conversation goes the lexicon's way
    let conv = env.talk("sqlite", None, T0 - HOUR, SQLITE, false);
    env.open_space(&conv, "Diary", "none");
    env.talk(
        "g03",
        None,
        T0,
        &[
            ("assistant", "Soll ich die alte Version löschen?"),
            ("user", "nein"),
        ],
        false,
    );
    let ai = env.ai(&fake);
    let deps = env.deps(Some(&ai), None);
    let job = env.queue(prefs::STEP, &json!({"conversations": [conv]}));
    env.exec(
        "UPDATE jobs SET status = 'paused' WHERE id = ?1",
        params![job],
    );
    let d = prefs::run_job(&env.db, &env.clock, &job, &deps).unwrap();
    assert_eq!(json!([d["stopped"], d["conversations"]]), json!([true, 0]));
    assert_eq!(
        env.text("SELECT status FROM jobs WHERE id = ?1", &[&job]),
        "paused"
    );
    assert_eq!(
        env.text(
            "SELECT status FROM derivation_runs WHERE job_id = ?1",
            &[&job]
        ),
        "partial"
    );
    {
        let w = env.db.writer();
        jobs::set_state(&w, &job, "resume").unwrap();
        jobs::claim(&w, "test", env.now()).unwrap().unwrap();
    }
    let d = prefs::run_job(&env.db, &env.clock, &job, &deps).unwrap();
    assert_eq!(
        json!([
            d["conversations"],
            d["fallbacks"],
            d["candidates"],
            d["preferences"]
        ]),
        json!([1, 1, 2, 0]),
        "{d}"
    );
    assert_eq!(fake.calls(), 0, "nothing left the Mac");
    let no_ai_run = env.run(d["no_ai_run_id"].as_str().unwrap());
    assert_eq!(
        json!([
            no_ai_run["mode"],
            no_ai_run["model"],
            no_ai_run["output_count"]
        ]),
        json!(["no_ai", null, 2])
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM memory_candidates WHERE run_id = ?1",
            &[&d["no_ai_run_id"].as_str().unwrap()]
        ),
        2
    );
    let j = jobs::get(&env.db.writer(), &job).unwrap();
    assert_eq!(j.status, "done");
    assert_eq!(j.checkpoint["done"], 1);
}

// ------------------------------------------------------------------------------------ J8 and J9

#[test]
fn without_a_model_ideas_and_dead_ends_are_kept_as_the_person_said_them() {
    let env = bare();
    let conv = env.talk(
        "canvas",
        Some("/Users/lena/code/cortex"),
        T0 - 3 * DAY,
        CANVAS,
        false,
    );
    let recs = records(&env, &conv);
    let before = env.originals();
    let d = j8(&env, &no_ai());
    assert_eq!(
        json!([
            d["conversations"],
            d["selected"],
            d["directions"],
            d["dead_ends"],
            d["outcomes"]
        ]),
        json!([1, 1, 1, 1, 0]),
        "{d}"
    );
    let dir = env.objects("SELECT * FROM directions", &[]).pop().unwrap();
    assert_eq!(
        json!([
            dir["statement"],
            dir["kind"],
            dir["author"],
            dir["confidence"],
            dir["status"],
            dir["outcome_seq"]
        ]),
        json!([
            "was wäre, wenn die notes direkt als obsidian canvas rauskommen?",
            "idea",
            "human",
            0.35,
            "open",
            null
        ])
    );
    // test case 35: first_seq is the ledger entry of the record
    let seq0 = env.num("SELECT ledger_seq FROM records WHERE id = ?1", &[&recs[0]]);
    assert_eq!(
        json!([dir["first_seq"], dir["first_record_id"]]),
        json!([seq0, recs[0]])
    );
    assert!(dir["project_id"].as_str().unwrap().starts_with("prj_"));
    let dead = env.objects("SELECT * FROM dead_ends", &[]).pop().unwrap();
    assert_eq!(
        json!([
            dead["statement"],
            dead["reason"],
            dead["kind"],
            dead["confidence"],
            dead["direction_id"]
        ]),
        json!([
            "ich hab gestern versucht die embeddings mit nomic-embed in rust direkt zu laden",
            "ort crasht auf intel macs",
            "failed_attempt",
            0.35,
            null
        ])
    );
    assert_eq!(
        quotes(&env, "dead_end", dead["id"].as_str().unwrap()),
        [("user".to_string(), CANVAS[2].1.to_string())]
    );
    let run = env.run(d["run_id"].as_str().unwrap());
    assert_eq!(
        json!([
            run["step"],
            run["mode"],
            run["prompt_version"],
            run["output_count"]
        ]),
        json!(["extract_directions", "no_ai", "directions_lexicon.v1", 2])
    );
    assert!(run["agent"]
        .as_str()
        .unwrap()
        .starts_with("cortex.directions@"));
    // the same thought, weeks later, in the same project: no second row, the first date stays
    let dir_id = dir["id"].as_str().unwrap().to_string();
    env.talk(
        "canvas-again",
        Some("/Users/lena/code/cortex"),
        T0,
        &[
            (
                "user",
                "Was wäre, wenn die Notes direkt als Obsidian Canvas rauskommen?",
            ),
            ("assistant", "Das hatten wir schon einmal überlegt."),
        ],
        false,
    );
    let d = j8(&env, &no_ai());
    assert_eq!(json!([d["directions"], d["joined"]]), json!([0, 1]), "{d}");
    assert_eq!(
        env.rows("SELECT id, first_seq, first_record_id, statement FROM directions"),
        [json!([dir_id, seq0, recs[0], dir["statement"]])]
    );
    assert_eq!(quotes(&env, "direction", &dir_id).len(), 2);
    assert_eq!(
        env.rows("SELECT from_type, to_type, rel FROM links"),
        [json!(["direction", "record", "relates_to"])]
    );
    let life = dstore::lifeline(&env.db.writer(), &dir_id)
        .unwrap()
        .unwrap();
    assert_eq!(life.first_seq, seq0);
    assert_eq!(
        life.events
            .iter()
            .map(|e| e.what.as_str())
            .collect::<Vec<_>>(),
        ["raised", "mentioned"]
    );
    assert_eq!(life.first_claimed_at, Some(life.events[0].at));
    // the three records of the first conversation are as they were
    assert_eq!(env.originals()[..3], before[..3]);
    env.verify_ok();
}

#[test]
fn the_same_thought_in_other_words_is_one_direction_when_vectors_say_so() {
    let env = bare();
    let embedder = FakeEmbedder::new("fake-e5", 384);
    let deps = env.deps(None, Some(&embedder));
    env.talk(
        "a",
        None,
        T0 - 3 * DAY,
        &[(
            "user",
            "idee: die notes direkt als obsidian canvas exportieren",
        )],
        false,
    );
    j8(&env, &deps);
    let seq = env.num("SELECT first_seq FROM directions", &[]);
    // nine of ten words the same: cosine ≥ 0.88
    env.talk(
        "b",
        None,
        T0 - 2 * DAY,
        &[(
            "user",
            "idee: die notes direkt als obsidian canvas exportieren bitte",
        )],
        false,
    );
    // something else entirely
    env.talk(
        "c",
        None,
        T0 - DAY,
        &[(
            "user",
            "idee: rechnungen automatisch aus dem kalender erzeugen",
        )],
        false,
    );
    let d = j8(&env, &deps);
    assert_eq!(json!([d["directions"], d["joined"]]), json!([1, 1]), "{d}");
    assert_eq!(env.num("SELECT count(*) FROM directions", &[]), 2);
    assert_eq!(env.num("SELECT min(first_seq) FROM directions", &[]), seq);
}

fn outcome_answer(y: &str, result: &str, confidence: f64, quote: &str) -> Value {
    let r = "r1";
    json!({"directions":[],"dead_ends":[],"outcomes":[{"direction_ref":y,"result":result,
            "summary":"HDBSCAN gives the right folders.","confidence":confidence,"evidence":[{"r":r,"quote":quote}]}]})
}

#[test]
fn example_13_5_through_a_model_and_an_outcome_is_a_sealed_ledger_entry() {
    let env = bare();
    let (fake, _account) = env.api();
    let ai = env.ai(&fake);
    let deps = env.deps(Some(&ai), None);
    let canvas = env.talk("canvas", None, T0 - 9 * DAY, CANVAS, false);
    env.open_space(&canvas, "Building", "all");
    let before = env.originals();
    fake.push_text(&example_13_5().to_string(), 800, 250);
    let d = j8(&env, &deps);
    assert_eq!(
        json!([d["directions"], d["dead_ends"], d["dropped"]]),
        json!([1, 1, 0]),
        "{d}"
    );
    let recs = records(&env, &canvas);
    let dir = env.objects("SELECT * FROM directions", &[]).pop().unwrap();
    assert_eq!(
        json!([
            dir["statement"],
            dir["kind"],
            dir["author"],
            dir["confidence"],
            dir["status"]
        ]),
        json!([
            "Export CORTEX notes directly as Obsidian .canvas files.",
            "idea",
            "human",
            0.85,
            "open"
        ])
    );
    assert_eq!(dir["first_record_id"], recs[0]);
    assert_eq!(
        quotes(&env, "direction", dir["id"].as_str().unwrap()),
        [("user".to_string(), CANVAS[0].1.to_string())]
    );
    let dead = env.objects("SELECT * FROM dead_ends", &[]).pop().unwrap();
    assert_eq!(
        json!([
            dead["statement"],
            dead["reason"],
            dead["kind"],
            dead["confidence"]
        ]),
        json!([
            "Loading nomic-embed embeddings directly in Rust via ort.",
            "ort crashes on Intel Macs.",
            "failed_attempt",
            0.9
        ])
    );
    assert_eq!(
        quotes(&env, "dead_end", dead["id"].as_str().unwrap()),
        [(
            "user".to_string(),
            "ging nicht, ort crasht auf intel macs".to_string()
        )]
    );
    let run = env.run(d["run_id"].as_str().unwrap());
    assert_eq!(
        json!([
            run["mode"],
            run["model"],
            run["prompt_version"],
            run["schema_version"],
            run["output_count"]
        ]),
        json!(["api", "test-model", "directions.v2", "directions.v2", 2])
    );
    assert_eq!(env.originals(), before);

    // G09: an earlier direction, then a conversation that shows what became of it (test case 36)
    let early = env.talk(
        "hdbscan",
        None,
        T0 - 6 * DAY,
        &[
            ("user", "idea: try HDBSCAN for folder clustering"),
            ("assistant", "Noted."),
        ],
        false,
    );
    env.open_space(&early, "Building", "all");
    fake.push_text(
        &json!({"directions":[{"statement":"Try HDBSCAN for folder clustering.","kind":"idea","author":"human","known_id":null,
                 "confidence":0.85,"evidence":[{"r":"r1","quote":"try HDBSCAN for folder clustering"}]}],"dead_ends":[],"outcomes":[]}).to_string(),
        600, 150,
    );
    j8(&env, &deps);
    let hd = env
        .objects(
            "SELECT * FROM directions WHERE statement LIKE 'Try HDBSCAN%'",
            &[],
        )
        .pop()
        .unwrap();
    let hd_id = hd["id"].as_str().unwrap().to_string();
    let later = env.talk(
        "hdbscan-later",
        None,
        T0 - 2 * DAY,
        &[
            ("user", "hdbscan works now, folders look right"),
            ("assistant", "Good."),
        ],
        false,
    );
    env.open_space(&later, "Building", "all");
    let before = env.originals();
    let entries = env.num("SELECT count(*) FROM ledger_entries", &[]);
    // first only 0.7 sure: the person is asked, nothing is sealed
    fake.push_text(
        &outcome_answer(
            "Y2",
            "confirmed",
            0.7,
            "hdbscan works now, folders look right",
        )
        .to_string(),
        500,
        100,
    );
    let d = j8(&env, &deps);
    assert_eq!(
        json!([d["selected"], d["outcomes"], d["asked"]]),
        json!([1, 0, 1]),
        "{d}"
    );
    assert!(fake
        .seen_text()
        .contains("\nY2: Try HDBSCAN for folder clustering."));
    assert_eq!(env.num("SELECT count(*) FROM ledger_entries", &[]), entries);
    let card = env
        .objects(
            "SELECT * FROM inbox_items WHERE kind = 'outcome_check'",
            &[],
        )
        .pop()
        .unwrap();
    assert_eq!(
        json!([card["object_type"], card["object_id"]]),
        json!(["direction", hd_id])
    );
    let payload: Value = serde_json::from_str(card["payload_json"].as_str().unwrap()).unwrap();
    assert_eq!(
        json!([payload["title"], payload["suggested"], payload["options"]]),
        json!([
            "Did this idea work out?",
            "confirmed",
            [
                "implemented",
                "confirmed",
                "disproved",
                "dropped",
                "not_yet"
            ]
        ])
    );
    // J9 reads the new record against the open directions; now the model is sure
    fake.push_text(
        &outcome_answer(
            "Y1",
            "confirmed",
            0.9,
            "hdbscan works now, folders look right",
        )
        .to_string(),
        500,
        100,
    );
    let d = j9(&env, &deps);
    assert_eq!(
        json!([d["records"], d["matched"], d["outcomes"], d["asked"]]),
        json!([1, 1, 1, 0]),
        "{d}"
    );
    let out = env.objects("SELECT * FROM outcomes", &[]).pop().unwrap();
    let later_recs = records(&env, &later);
    assert_eq!(
        json!([
            out["direction_id"],
            out["result"],
            out["detected_by"],
            out["confidence"],
            out["note"],
            out["evidence"]
        ]),
        json!([
            hd_id,
            "confirmed",
            "ai",
            0.9,
            "HDBSCAN gives the right folders.",
            json!([later_recs[0]]).to_string()
        ])
    );
    assert_eq!(out["run_id"], d["run_id"]);
    let entry = env
        .objects(
            "SELECT * FROM ledger_entries WHERE seq = ?1",
            &[&out["ledger_seq"].as_i64().unwrap()],
        )
        .pop()
        .unwrap();
    assert_eq!(
        json!([
            entry["op"],
            entry["object_type"],
            entry["object_id"],
            entry["refers_to_seq"],
            entry["author"]
        ]),
        json!(["outcome", "outcome", hd_id, hd["first_seq"], "machine"])
    );
    assert!(entry["actor"]
        .as_str()
        .unwrap()
        .starts_with("cortex.directions@"));
    let now = env
        .objects("SELECT * FROM directions WHERE id = ?1", &[&hd_id])
        .pop()
        .unwrap();
    assert_eq!(
        json!([
            now["status"],
            now["outcome_seq"],
            now["statement"],
            now["first_seq"]
        ]),
        json!(["held", out["ledger_seq"], hd["statement"], hd["first_seq"]])
    );
    assert_eq!(
        quotes(&env, "outcome", out["id"].as_str().unwrap()),
        [(
            "user".to_string(),
            "hdbscan works now, folders look right".to_string()
        )]
    );
    let life = dstore::lifeline(&env.db.writer(), &hd_id).unwrap().unwrap();
    assert_eq!(
        life.events
            .iter()
            .map(|e| e.what.as_str())
            .collect::<Vec<_>>(),
        ["raised", "held"]
    );
    assert_eq!(life.status, "held");
    // the records are untouched; the ledger has exactly one more entry and still verifies
    let after = env.originals();
    assert_eq!(after[..after.len() - 1], before[..before.len() - 1]);
    assert_eq!(
        env.num("SELECT count(*) FROM ledger_entries", &[]),
        entries + 1
    );
    env.verify_ok();
    // a second look seals nothing twice
    let run = env.run(d["run_id"].as_str().unwrap());
    assert_eq!(
        json!([run["step"], run["output_count"]]),
        json!(["detect_outcomes", 1])
    );
    let d = run_again(&env, &deps, &later);
    assert_eq!(json!([d["matched"], d["outcomes"]]), json!([0, 0]), "{d}");
}

fn run_again(env: &Env, deps: &Deps<'_>, conv: &str) -> Value {
    run(
        env,
        directions::STEP_OUTCOMES,
        deps,
        &json!({"conversation": conv}),
    )
}

#[test]
fn without_a_model_an_outcome_is_only_ever_a_question_to_the_person() {
    let env = bare();
    env.talk(
        "a",
        None,
        T0 - 9 * DAY,
        &[
            (
                "user",
                "what if we precompute the folder clusters every night?",
            ),
            ("assistant", "That fits the nightly job."),
        ],
        false,
    );
    let b = env.talk(
        "b",
        None,
        T0 - 2 * DAY,
        &[
            ("user", "the nightly folder clusters shipped, works now"),
            ("assistant", "Good."),
        ],
        false,
    );
    // unrelated good news does not match
    env.talk(
        "c",
        None,
        T0 - DAY,
        &[("user", "the invoice template is done")],
        false,
    );
    let d = j8(&env, &no_ai());
    assert_eq!(
        json!([d["directions"], d["outcomes"]]),
        json!([1, 0]),
        "{d}"
    );
    let dir = env.text("SELECT id FROM directions", &[]);
    let entries = env.num("SELECT count(*) FROM ledger_entries", &[]);
    let d = j9(&env, &no_ai());
    assert_eq!(
        json!([
            d["conversations"],
            d["records"],
            d["matched"],
            d["outcomes"],
            d["asked"]
        ]),
        json!([3, 2, 1, 0, 1]),
        "{d}"
    );
    assert_eq!(env.num("SELECT count(*) FROM outcomes", &[]), 0);
    assert_eq!(env.num("SELECT count(*) FROM ledger_entries", &[]), entries);
    assert_eq!(env.text("SELECT status FROM directions", &[]), "open");
    let card = env.objects("SELECT * FROM inbox_items", &[]).pop().unwrap();
    let payload: Value = serde_json::from_str(card["payload_json"].as_str().unwrap()).unwrap();
    assert_eq!(
        json!([card["kind"], card["object_id"]]),
        json!(["outcome_check", dir])
    );
    assert_eq!(payload["record"], records(&env, &b)[0]);
    assert_eq!(payload["suggested"], "implemented");
    // the person answers: that is an outcome like any other, sealed, by a human
    {
        let w = env.db.writer();
        let tx = rusqlite::Transaction::new_unchecked(&w, rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &env.clock).unwrap();
        let rec = dstore::record_outcome(
            &tx,
            &ledger,
            &dstore::OutcomeDraft {
                direction_id: dir.clone(),
                result: "partially".into(),
                summary: "Runs nightly for the two big spaces.".into(),
                confidence: 1.0,
                evidence: Vec::new(),
            },
            "user",
            "user",
            None,
            env.now(),
        )
        .unwrap();
        assert!(
            matches!(
                rec,
                dstore::Recorded::Sealed {
                    status: "tested",
                    ..
                }
            ),
            "{rec:?}"
        );
        tx.commit().unwrap();
    }
    assert_eq!(
        env.rows("SELECT o.result, o.detail, o.detected_by, l.author, l.op FROM outcomes o JOIN ledger_entries l ON l.seq = o.ledger_seq"),
        [json!(["implemented", "partially", "user", "human", "outcome"])]
    );
    assert_eq!(env.text("SELECT status FROM directions", &[]), "tested");
    env.verify_ok();
    // asked once: a second look writes no second card
    let d = run_again(&env, &no_ai(), &b);
    assert_eq!(d["asked"], 0, "{d}");
}

#[test]
fn what_a_person_wrote_or_deleted_is_not_touched_by_a_run() {
    let env = bare();
    let (fake, _account) = env.api();
    let ai = env.ai(&fake);
    let deps = env.deps(Some(&ai), None);
    let early = env.talk(
        "hdbscan",
        None,
        T0 - 6 * DAY,
        &[
            ("user", "idea: try HDBSCAN for folder clustering"),
            ("assistant", "Noted."),
        ],
        false,
    );
    env.open_space(&early, "Building", "all");
    j8(&env, &no_ai());
    let dir = env.text("SELECT id FROM directions", &[]);
    // the person made the direction theirs (edited it): an outcome a model is sure of is asked, not sealed
    env.exec(
        "UPDATE directions SET created_by = 'user' WHERE id = ?1",
        params![dir],
    );
    let later = env.talk(
        "later",
        None,
        T0 - 2 * DAY,
        &[
            ("user", "hdbscan works now, folders look right"),
            ("assistant", "Good."),
        ],
        false,
    );
    env.open_space(&later, "Building", "all");
    fake.push_text(
        &outcome_answer("Y1", "implemented", 0.95, "hdbscan works now").to_string(),
        500,
        100,
    );
    let d = j8(&env, &deps);
    assert_eq!(json!([d["outcomes"], d["asked"]]), json!([0, 1]), "{d}");
    assert_eq!(env.text("SELECT status FROM directions", &[]), "open");
    // a dead end the person deleted (the mark and its evidence stay) is not found again
    let canvas = env.talk("canvas", None, T0 - DAY, CANVAS, false);
    j8(&env, &no_ai());
    let dead = env.text("SELECT id FROM dead_ends", &[]);
    mark(&env, "dead_end", &dead, "deleted");
    env.exec("DELETE FROM dead_ends WHERE id = ?1", params![dead]);
    let d = run(
        &env,
        directions::STEP_DIRECTIONS,
        &no_ai(),
        &json!({"conversation": canvas}),
    );
    assert_eq!(json!([d["dead_ends"], d["dropped"]]), json!([0, 1]), "{d}");
    assert_eq!(env.num("SELECT count(*) FROM dead_ends", &[]), 0);
}

// ------------------------------------------------------------------------- gold cases (05 §20.4)

/// The gold cases of steps 5.5 and 5.9: `demo/gold/decisions/cases.jsonl` (D01–D10) and the spec's
/// G03, G04, G08, G09, G10 (records and expectations in `demo/gold/G*.jsonl`, evidence handles and
/// scripted answers in `spec_overlay.jsonl`). Every expected object names its record (`r`).
fn gold() -> Vec<Value> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo/gold");
    let lines = |p: std::path::PathBuf| -> Vec<Value> {
        std::fs::read_to_string(&p)
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    };
    let mut out = Vec::new();
    for overlay in lines(dir.join("decisions/spec_overlay.jsonl")) {
        let id = overlay["id"].as_str().unwrap();
        let mut case = lines(dir.join(format!("{id}.jsonl"))).remove(0);
        for (kind, handles) in overlay["evidence"].as_object().unwrap() {
            for (i, h) in handles.as_array().unwrap().iter().enumerate() {
                case["expected"][kind][i]["r"] = h.clone();
            }
        }
        for key in ["fake_llm", "seed", "kinds"] {
            case[key] = overlay[key].clone();
        }
        out.push(case);
    }
    out.extend(lines(dir.join("decisions/cases.jsonl")));
    out
}

const KINDS: [&str; 5] = [
    "preferences",
    "decisions",
    "directions",
    "dead_ends",
    "outcomes",
];

fn ms(t: &str) -> i64 {
    t.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

/// Store the conversations of a case as imports (the seed first); returns handle → record id.
fn import(
    env: &Env,
    case: &Value,
    space: Option<&str>,
) -> std::collections::BTreeMap<String, String> {
    let id = case["id"].as_str().unwrap();
    let cwd = case["project"]
        .as_str()
        .map(|p| format!("/Users/lena/code/{p}"));
    let store = |name: &str, rows: &[&Value]| -> Vec<String> {
        let texts: Vec<(String, String)> = rows
            .iter()
            .map(|r| {
                (
                    r["speaker"].as_str().unwrap().to_string(),
                    r["text"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        let times: Vec<i64> = rows.iter().map(|r| ms(r["t"].as_str().unwrap())).collect();
        env.clock
            .set(env.now().max(times.iter().max().unwrap() + 15 * 60_000));
        let conv = env.talk_at(name, cwd.as_deref(), &texts, &|i| times[i], false);
        if let Some(space) = space {
            env.open_space(&conv, case["space"].as_str().unwrap_or(space), "all");
        }
        records(env, &conv)
    };
    if let Some(seed) = case["seed"].as_array() {
        store(&format!("{id}-seed"), &seed.iter().collect::<Vec<_>>());
    }
    let mut order: Vec<String> = Vec::new();
    let mut by_conv: std::collections::BTreeMap<String, Vec<&Value>> =
        std::collections::BTreeMap::new();
    for r in case["records"].as_array().unwrap() {
        let conv = r["conv"].as_str().unwrap_or("a").to_string();
        if !order.contains(&conv) {
            order.push(conv.clone());
        }
        by_conv.entry(conv).or_default().push(r);
    }
    let mut handles = std::collections::BTreeMap::new();
    for conv in order {
        let rows = &by_conv[&conv];
        let ids = store(&format!("{id}-{conv}"), rows);
        for (r, rec) in rows.iter().zip(ids) {
            handles.insert(r["h"].as_str().unwrap().to_string(), rec);
        }
    }
    handles
}

/// What a run produced for one kind of object: (record id of its evidence, text, fields).
type Produced = Vec<(String, String, Value)>;

fn produced(env: &Env, kind: &str, with_model: bool) -> Produced {
    let sql = match (kind, with_model) {
        ("preferences", true) => "SELECT p.record_id, o.statement, json_object('scope', o.scope, 'strength', o.strength) \
            FROM preferences o JOIN provenance p ON p.object_type = 'preference' AND p.object_id = o.id".to_string(),
        ("decisions", true) => "SELECT p.record_id, o.decision, json_object('scope', o.scope) \
            FROM decisions o JOIN provenance p ON p.object_type = 'decision' AND p.object_id = o.id".to_string(),
        ("preferences" | "decisions", false) => format!(
            "SELECT e.record_id, c.statement, json_object('signal', c.signal) FROM memory_candidates c \
               JOIN memory_candidate_evidence e ON e.candidate_id = c.id AND e.role = 'statement' WHERE c.kind = '{}'",
            kind.trim_end_matches('s')
        ),
        ("directions", _) => "SELECT p.record_id, o.statement, json_object('kind', o.kind, 'author', o.author) \
            FROM directions o JOIN provenance p ON p.object_type = 'direction' AND p.object_id = o.id".to_string(),
        ("dead_ends", _) => "SELECT p.record_id, o.statement || ' ' || o.reason, json_object('kind', o.kind, 'reason', o.reason) \
            FROM dead_ends o JOIN provenance p ON p.object_type = 'dead_end' AND p.object_id = o.id".to_string(),
        (_, true) => "SELECT p.record_id, d.statement, json_object('result', o.result, 'status', d.status) \
            FROM outcomes o JOIN directions d ON d.id = o.direction_id \
            JOIN provenance p ON p.object_type = 'outcome' AND p.object_id = o.id".to_string(),
        (_, false) => "SELECT json_extract(i.payload_json, '$.record'), d.statement, \
              json_object('result', json_extract(i.payload_json, '$.suggested'), 'status', 'asked') \
            FROM inbox_items i JOIN directions d ON d.id = i.object_id WHERE i.kind = 'outcome_check'".to_string(),
    };
    env.rows(&sql)
        .into_iter()
        .map(|r| {
            (
                r[0].as_str().unwrap().to_string(),
                r[1].as_str().unwrap().to_string(),
                serde_json::from_str(r[2].as_str().unwrap()).unwrap(),
            )
        })
        .collect()
}

#[derive(Default, Debug, Clone, Copy)]
struct Tally {
    expected: usize,
    produced: usize,
    paired: usize,
    fields_ok: usize,
}

impl Tally {
    fn line(&self) -> String {
        let share = |a: usize, b: usize| {
            if b == 0 {
                "  n/a".to_string()
            } else {
                #[allow(clippy::cast_precision_loss, reason = "a handful of cases")]
                let v = a as f64 / b as f64;
                format!("{v:5.2}")
            }
        };
        format!(
            "expected {:2}  produced {:2}  paired {:2}  precision {}  recall {}  fields {}",
            self.expected,
            self.produced,
            self.paired,
            share(self.paired, self.produced),
            share(self.paired, self.expected),
            share(self.fields_ok, self.paired)
        )
    }
}

/// Are the fields an expectation names right? `result` accepts what the spec allows for G9.
fn fields_ok(kind: &str, expected: &Value, got: &Value, with_model: bool) -> bool {
    let same = |key: &str| expected.get(key).is_none_or(|v| got.get(key) == Some(v));
    match kind {
        "preferences" if with_model => {
            same("scope")
                && expected["strength_min"]
                    .as_f64()
                    .is_none_or(|min| got["strength"].as_f64().unwrap_or(0.0) >= min)
        }
        "decisions" if with_model => same("scope"),
        "directions" => same("kind") && same("author"),
        "dead_ends" => same("kind"),
        "outcomes" if with_model => {
            let ok = match expected["result"].as_str() {
                Some("confirmed" | "implemented") if expected.get("status").is_none() => {
                    matches!(got["result"].as_str(), Some("confirmed" | "implemented"))
                }
                _ => same("result"),
            };
            ok && same("status")
        }
        "outcomes" => expected["result"] == got["result"] || got["result"].is_null(),
        _ => true,
    }
}

/// Pair expected and produced objects of one case: same evidence record, and — where a model wrote
/// the text — cosine ≥ 0.80 between the expected and the produced wording (05 §20.4).
fn pair(
    kind: &str,
    case: &Value,
    handles: &std::collections::BTreeMap<String, String>,
    got: &Produced,
    with_model: bool,
    embedder: &FakeEmbedder,
    tally: &mut Tally,
    misses: &mut Vec<String>,
) {
    let id = case["id"].as_str().unwrap();
    let own: Vec<&(String, String, Value)> = got
        .iter()
        .filter(|g| handles.values().any(|rec| *rec == g.0))
        .collect();
    let expected = case["expected"][kind]
        .as_array()
        .cloned()
        .unwrap_or_default();
    tally.expected += expected.len();
    tally.produced += own.len();
    let mut used = vec![false; own.len()];
    for e in &expected {
        let rec = &handles[e["r"]
            .as_str()
            .unwrap_or_else(|| panic!("{id}: {kind} without r"))];
        let wording = ["statement", "decision", "reason", "direction"]
            .iter()
            .find_map(|k| e[*k].as_str());
        let hit = own.iter().enumerate().position(|(i, g)| {
            !used[i]
                && g.0 == *rec
                && (!with_model
                    || wording.is_none_or(|w| {
                        cortex_core::embed::cosine(&embedder.vector(w), &embedder.vector(&g.1))
                            >= 0.80
                            || g.1.contains(w)
                    }))
        });
        match hit {
            Some(i) => {
                used[i] = true;
                tally.paired += 1;
                if fields_ok(kind, e, &own[i].2, with_model) {
                    tally.fields_ok += 1;
                } else {
                    misses.push(format!("{id} {kind}: fields {} vs {e}", own[i].2));
                }
            }
            None => misses.push(format!("{id} {kind}: not found: {e}")),
        }
    }
    for (i, g) in own.iter().enumerate() {
        if !used[i] {
            misses.push(format!("{id} {kind}: unexpected: {}", g.1));
        }
    }
}

#[test]
fn gold_without_a_model_measured() {
    let embedder = FakeEmbedder::new("fake-e5", 384);
    let mut tallies = [Tally::default(); 5];
    let mut misses = Vec::new();
    for case in gold() {
        let env = bare();
        let handles = import(&env, &case, None);
        let before = env.originals();
        j7(&env, &no_ai());
        j8(&env, &no_ai());
        j9(&env, &no_ai());
        // without a model nothing is ever active or sealed by itself
        assert_eq!(env.num("SELECT count(*) FROM preferences", &[]), 0);
        assert_eq!(env.num("SELECT count(*) FROM decisions", &[]), 0);
        assert_eq!(env.num("SELECT count(*) FROM outcomes", &[]), 0);
        assert_eq!(
            env.num(
                "SELECT count(*) FROM directions WHERE confidence <> 0.35",
                &[]
            ),
            0
        );
        assert_eq!(env.originals(), before);
        for (i, kind) in KINDS.iter().enumerate() {
            let got = produced(&env, kind, false);
            pair(
                kind,
                &case,
                &handles,
                &got,
                false,
                &embedder,
                &mut tallies[i],
                &mut misses,
            );
        }
    }
    let mut report = String::from("gold, No AI (15 cases; preferences and decisions are Inbox candidates, outcomes are questions to the person):\n");
    for (kind, t) in KINDS.iter().zip(&tallies) {
        report.push_str(&format!("  {kind:<12} {}\n", t.line()));
    }
    for m in &misses {
        report.push_str(&format!("  miss: {m}\n"));
    }
    println!("{report}");
    // measured on this set, pinned so a change of the word lists shows: (expected, produced, paired)
    let got: Vec<(usize, usize, usize)> = tallies
        .iter()
        .map(|t| (t.expected, t.produced, t.paired))
        .collect();
    assert_eq!(got, GOLD_NO_AI, "{report}");
}

/// (expected, produced, paired) per kind, as measured: preferences, decisions, directions, dead
/// ends, outcomes. Not reached without a model: the rejected option inside a decision (D03) and
/// the outcome of G09, whose sentence has no outcome phrase of 05 §13.1. The set was written next
/// to the word lists it tests — it is a regression set, not an independent measurement.
const GOLD_NO_AI: [(usize, usize, usize); 5] =
    [(4, 4, 4), (3, 3, 3), (5, 5, 5), (3, 2, 2), (2, 1, 1)];

#[test]
fn gold_with_scripted_answers_reaches_the_targets_of_20_4() {
    let embedder = FakeEmbedder::new("fake-e5", 384);
    let mut tallies = [Tally::default(); 5];
    let mut misses = Vec::new();
    for case in gold() {
        let id = case["id"].as_str().unwrap();
        let env = bare();
        let (fake, _account) = env.api();
        let handles = import(&env, &case, Some("Building"));
        let ai = env.ai(&fake);
        let deps = env.deps(Some(&ai), None);
        let before = env.originals();
        let records_before = before.len() - 1;
        let mut asked = 0;
        for (script, step) in [
            ("prefs", prefs::STEP),
            ("directions", directions::STEP_DIRECTIONS),
            ("outcomes", directions::STEP_OUTCOMES),
        ] {
            if step == directions::STEP_OUTCOMES {
                // what step 5.1 would have said about a record (J9 reads `kind`, 05 §13.4)
                for (h, kind) in case["kinds"].as_object().into_iter().flatten() {
                    env.exec(
                        "UPDATE records SET kind = ?2 WHERE id = ?1",
                        params![handles[h], kind.as_str().unwrap()],
                    );
                }
            }
            let answers = case["fake_llm"][script].as_array().unwrap();
            for a in answers {
                fake.push_text(&a.to_string(), 900, 250);
            }
            let d = run(&env, step, &deps, &json!({}));
            asked += answers.len();
            assert_eq!(
                fake.calls(),
                asked,
                "{id} {step}: every scripted answer is asked for, and no more: {d}"
            );
            assert_eq!(
                json!([d["fallbacks"], d["waiting_budget"]]),
                json!([0, null]),
                "{id} {step}: {d}"
            );
        }
        assert_eq!(
            env.num("SELECT count(*) FROM memory_candidates", &[]),
            0,
            "{id}"
        );
        assert_eq!(
            env.num("SELECT count(*) FROM provenance WHERE record_id NOT LIKE 'rec_%' OR quote_start IS NULL", &[]),
            0
        );
        let after = env.originals();
        assert_eq!(
            after[..records_before],
            before[..records_before],
            "{id}: records are untouched"
        );
        env.verify_ok();
        for (i, kind) in KINDS.iter().enumerate() {
            let got = produced(&env, kind, true);
            pair(
                kind,
                &case,
                &handles,
                &got,
                true,
                &embedder,
                &mut tallies[i],
                &mut misses,
            );
        }
        match id {
            // test case 33
            "G10" => assert_eq!(env.rows("SELECT strength >= 0.9, scope, statement_src FROM preferences"),
                [json!([1, "global", "antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe"])]),
            // test case 36
            "G09" => assert_eq!(
                env.rows("SELECT d.status, l.op, l.refers_to_seq = d.first_seq FROM directions d JOIN ledger_entries l ON l.seq = d.outcome_seq"),
                [json!(["held", "outcome", 1])]
            ),
            _ => {}
        }
    }
    let mut report = String::from("gold, scripted answers (15 cases):\n");
    for (kind, t) in KINDS.iter().zip(&tallies) {
        report.push_str(&format!("  {kind:<12} {}\n", t.line()));
    }
    for m in &misses {
        report.push_str(&format!("  miss: {m}\n"));
    }
    println!("{report}");
    assert!(misses.is_empty(), "{report}");
    for (kind, t) in KINDS.iter().zip(&tallies) {
        assert_eq!(
            (t.paired, t.fields_ok),
            (t.expected, t.expected),
            "{kind}\n{report}"
        );
        // 05 §20.4 names a target for directions and dead ends: precision ≥ 0.75
        assert!(t.paired * 4 >= t.produced * 3, "{kind}\n{report}");
    }
}

#[test]
fn without_a_monthly_limit_the_jobs_wait_and_nothing_is_decided() {
    use cortex_core::llm::budget::{Account, Billing};
    let env = bare();
    let fake = remote();
    env.set("memory.mode", &json!("api"));
    {
        let w = env.db.writer();
        Account::create(&w, "anthropic", Billing::Metered, None, T0).unwrap();
    }
    let a = env.talk("sqlite", None, T0 - 2 * HOUR, SQLITE, false);
    let b = env.talk("canvas", None, T0 - HOUR, CANVAS, false);
    for c in [&a, &b] {
        env.open_space(c, "Building", "all");
    }
    let ai = env.ai(&fake);
    let deps = env.deps(Some(&ai), None);
    for step in [prefs::STEP, directions::STEP_DIRECTIONS] {
        let d = run(&env, step, &deps, &json!({}));
        assert_eq!(fake.calls(), 0);
        assert!(d["waiting_budget"].as_str().is_some(), "{d}");
        assert_eq!(
            env.rows(&format!(
                "SELECT status, error_code FROM jobs WHERE type = '{step}'"
            )),
            [json!(["waiting_budget", "E_BUDGET"])]
        );
        assert_eq!(
            env.num("SELECT count(*) FROM memory_scans", &[]),
            // the conversation without a signal for this step is done; the other is looked at again
            i64::from(step == directions::STEP_DIRECTIONS),
            "{step}"
        );
        assert_eq!(
            env.num("SELECT count(*) FROM memory_candidates", &[]),
            0,
            "waiting is not falling back"
        );
        env.exec(
            "UPDATE jobs SET status = 'cancelled' WHERE type = ?1",
            params![step],
        );
    }
    assert_eq!(
        env.num(
            "SELECT (SELECT count(*) FROM preferences) + (SELECT count(*) FROM decisions) + \
                    (SELECT count(*) FROM directions) + (SELECT count(*) FROM dead_ends)",
            &[]
        ),
        0
    );
    // with a limit set the same conversations are read
    env.exec("UPDATE ai_accounts SET monthly_cap = 50", params![]);
    fake.push_text(&example_11_5().to_string(), 900, 300);
    let d = j7(&env, &deps);
    assert_eq!(
        json!([d["preferences"], d["decisions"]]),
        json!([1, 2]),
        "{d}"
    );
    fake.push_text(&example_13_5().to_string(), 900, 300);
    let d = j8(&env, &deps);
    assert_eq!(
        json!([d["directions"], d["dead_ends"]]),
        json!([1, 1]),
        "{d}"
    );
    assert_eq!(fake.calls(), 2);
}

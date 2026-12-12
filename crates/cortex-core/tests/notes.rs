//! 05 §12 through the job `write_notes`, on a temporary record: the No-AI note with its evidence,
//! the incremental update, the vault round trip (write → edit the file → sync back → a sealed human
//! version), the way through `llm::call` with a scripted provider, pause and resume.
//! All conversations are invented.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::facts;
use cortex_core::ids::new_id;
use cortex_core::jobs;
use cortex_core::lessons;
use cortex_core::notes::store::{self, NoteView};
use cortex_core::notes::text::long_date;
use cortex_core::notes::{self, material, vault, Deps, Kind, Target, NOTICE};
use lessons_common::*;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const CWD: &str = "/Users/lena/code/drift-film";

const A: &[Row] = &[
    (
        "user",
        "Ich baue einen kurzen Drift-Film in Blender, zwanzig Sekunden lang.",
    ),
    (
        "assistant",
        "Verstanden. Ich lege die Szene in Blender an und schlage Cycles als Renderer vor.",
    ),
    (
        "user",
        "Wir nehmen Cycles für den Drift-Film, Eevee flackert bei den Reifenspuren.",
    ),
    (
        "assistant",
        "Cycles ist gesetzt. Ich stelle 256 Samples für die Vorschau in Blender ein.",
    ),
    (
        "user",
        "Der Drift-Film soll nachts auf einer nassen Kreuzung spielen.",
    ),
    (
        "assistant",
        "Ich baue die nasse Kreuzung in Blender mit einem Regen-Shader.",
    ),
    (
        "user",
        "Die Kamera im Drift-Film bleibt immer von oben, kein Schnitt.",
    ),
    ("assistant", "Top-down ohne Schnitt, notiert."),
];

const B: &[Row] = &[
    (
        "user",
        "Heute rendern wir den Drift-Film in Blender zum ersten Mal komplett.",
    ),
    (
        "assistant",
        "Der Render in Blender braucht mit 256 Samples etwa vierzig Minuten.",
    ),
    (
        "user",
        "Eevee haben wir probiert, die Reifenspuren flackern, das lassen wir.",
    ),
    ("assistant", "Eevee ist damit raus."),
    (
        "user",
        "Offen ist noch, ob wir Motion Blur in Blender oder im Schnitt machen.",
    ),
    (
        "assistant",
        "Beides geht; im Schnitt ist es schneller zu ändern.",
    ),
    (
        "user",
        "Der Drift-Film bekommt eigene Musik, kein gekauftes Stück.",
    ),
    ("assistant", "Eigene Musik, notiert."),
];

const RENDER: &[Row] = &[
    ("user", "render mal die szene in 4k"),
    (
        "assistant",
        "Starte jetzt: blender -b drift.blend -a (4096 samples, ca. 3 h 40 min).",
    ),
    ("out", "Fra:1 Mem:9812M | Time:00:04:12 | Remaining:03:38:02"),
    (
        "user",
        "STOPP. frag bitte IMMER bevor du einen langen render startest, das blockiert mir den mac. ich hab das schon mal gesagt",
    ),
    (
        "assistant",
        "Verstanden, abgebrochen. Ab jetzt frage ich vor jedem Render, der länger als ein paar Minuten dauert.",
    ),
    ("user", "ja"),
];

struct World {
    env: Env,
    project: Target,
    blender: Target,
    fact: String,
    convs: Vec<String>,
}

/// Where words stand: the record and the character range.
fn place(env: &Env, needle: &str) -> (String, i64, i64) {
    let (id, text): (String, String) = env
        .db
        .writer()
        .query_row(
            "SELECT id, text FROM records WHERE instr(text, ?1) > 0 AND is_current = 1 ORDER BY num LIMIT 1",
            [needle],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let start = i64::try_from(text[..text.find(needle).unwrap()].chars().count()).unwrap();
    (
        id,
        start,
        start + i64::try_from(needle.chars().count()).unwrap(),
    )
}

fn cite(env: &Env, object_type: &str, object_id: &str, needle: &str) {
    let (record, start, end) = place(env, needle);
    env.exec(
        "INSERT INTO provenance(object_type, object_id, record_id, quote_start, quote_end, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![object_type, object_id, record, start, end, env.now()],
    );
}

fn decision(
    env: &Env,
    project: &str,
    title: &str,
    text: &str,
    decided_at: i64,
    needle: &str,
) -> String {
    let id = new_id("dec");
    env.exec(
        "INSERT INTO decisions(id, title, decision, decided_at, scope, scope_id, created_at, updated_at, created_by) \
         VALUES (?1, ?2, ?3, ?4, 'project', ?5, ?6, ?6, 'ai')",
        params![id, title, text, decided_at, project, env.now()],
    );
    cite(env, "decision", &id, needle);
    id
}

fn fact(env: &Env, subject: &str, predicate: &str, object: &str, needle: &str) -> String {
    let id = new_id("fact");
    env.exec(
        "INSERT INTO facts(id, subject_entity_id, predicate, object_text, recorded_at, confidence, created_by, \
           created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, 0.8, 'ai', ?5, ?5)",
        params![id, subject, predicate, object, env.now()],
    );
    cite(env, "fact", &id, needle);
    id
}

/// A fictional person's film project: three conversations, a lesson found by the lessons jobs, a
/// decision, a dead end, an open direction, the tool Blender with its mentions and one fact.
fn world() -> World {
    let env = bare();
    let convs = vec![
        env.talk("s-a", Some(CWD), T0 - 30 * DAY, A, false),
        env.talk("s-b", Some(CWD), T0 - 12 * DAY, B, false),
        env.talk("s-render", Some(CWD), T0 - 5 * DAY, RENDER, true),
    ];
    let (_, merged) = env.both(&lessons::Deps::no_ai(&Words));
    assert_eq!(merged["created"], 1, "the correction became a lesson");
    let project = env.text("SELECT id FROM projects WHERE path = ?1", &[&CWD]);
    decision(
        &env,
        &project,
        "Renderer",
        "Cycles is the renderer of the drift film, not Eevee.",
        T0 - 30 * DAY + HOUR,
        "Wir nehmen Cycles für den Drift-Film",
    );
    let dead = new_id("dead");
    env.exec(
        "INSERT INTO dead_ends(id, statement, reason, project_id, first_seq, created_at, updated_at, created_by) \
         VALUES (?1, 'Eevee for the drift film', 'the tyre marks flicker', ?2, 1, ?3, ?3, 'ai')",
        params![dead, project, env.now()],
    );
    cite(
        &env,
        "dead_end",
        &dead,
        "Eevee haben wir probiert, die Reifenspuren flackern",
    );
    let dir = new_id("dir");
    env.exec(
        "INSERT INTO directions(id, statement, kind, project_id, first_seq, created_at, updated_at, created_by) \
         VALUES (?1, 'Motion blur in Blender or in the edit?', 'question', ?2, 1, ?3, ?3, 'ai')",
        params![dir, project, env.now()],
    );
    cite(
        &env,
        "direction",
        &dir,
        "ob wir Motion Blur in Blender oder im Schnitt machen",
    );
    // the tool, named in eight records of three conversations
    let blender = {
        let w = env.db.writer();
        let id = facts::store::create_entity(&w, "Blender", "tool", None, "ai", None, env.now())
            .unwrap();
        let rows: Vec<(String, String)> = {
            let mut st = w
                .prepare("SELECT id, text FROM records WHERE is_current = 1 ORDER BY num")
                .unwrap();
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
            rows.map(Result::unwrap).collect()
        };
        let evidence: Vec<facts::Evidence> = rows
            .iter()
            .filter_map(|(record, text)| {
                let at = text.to_lowercase().find("blender")?;
                let start = i64::try_from(text[..at].chars().count()).unwrap();
                Some(facts::Evidence {
                    record_id: record.clone(),
                    quote_start: Some(start),
                    quote_end: Some(start + 7),
                })
            })
            .collect();
        assert_eq!(
            facts::store::add_entity_evidence(&w, &id, &evidence, env.now()).unwrap(),
            8
        );
        id
    };
    let fact = fact(
        &env,
        &blender,
        "used_for",
        "the drift film",
        "Ich baue einen kurzen Drift-Film in Blender",
    );
    World {
        project: Target {
            kind: Kind::Project,
            id: project,
        },
        blender: Target {
            kind: Kind::Entity,
            id: blender,
        },
        fact,
        convs,
        env,
    }
}

fn run(env: &Env, deps: &Deps<'_>, payload: &Value) -> Value {
    let job = env.queue("write_notes", payload);
    notes::run_job(&env.db, &env.clock, &job, deps).unwrap()
}

fn view(env: &Env, t: &Target) -> NoteView {
    let w = env.db.writer();
    let note = store::find(&w, t).unwrap().expect("the note exists");
    store::read(&w, &note.id).unwrap().unwrap()
}

fn section<'a>(v: &'a NoteView, name: &str) -> &'a [store::StatementView] {
    v.sections
        .iter()
        .find(|s| s.name == name)
        .map_or(&[], |s| s.statements.as_slice())
}

/// The records as they are sealed, without the count of ledger entries.
fn records(env: &Env) -> Vec<Value> {
    let mut rows = env.originals();
    rows.pop();
    rows
}

// ------------------------------------------------------------------------------------ the No-AI note

#[test]
fn no_ai_note_from_what_is_stored_every_statement_with_evidence() {
    let w = world();
    let env = &w.env;
    let before = env.originals();
    let out = run(env, &Deps::no_ai(&Words), &json!({}));
    assert_eq!(
        json!([
            out["targets"],
            out["created"],
            out["thin"],
            out["fallbacks"]
        ]),
        json!([2, 2, 0, 0])
    );
    // records and ledger are as they were: a system version is not sealed (03 §7.2)
    assert_eq!(env.originals(), before);

    let v = view(env, &w.project);
    assert_eq!(
        (v.kind.as_str(), v.title.as_str(), v.owner, v.version),
        ("project", "drift-film", "machine", 1)
    );
    let names: Vec<&str> = v.sections.iter().map(|s| s.name).collect();
    assert_eq!(
        names,
        [
            "SUMMARY",
            "WHERE IT STANDS",
            "DECISIONS",
            "OPEN",
            "LESSONS",
            "DEAD ENDS",
            "TIMELINE"
        ]
    );
    // the status line: label, status by the newest record, first and last day
    let (first, first_tz, last, last_tz): (i64, i64, i64, i64) = env
        .db
        .writer()
        .query_row(
            "SELECT (SELECT created_at FROM records ORDER BY created_at LIMIT 1), \
                    (SELECT created_tz_min FROM records ORDER BY created_at LIMIT 1), \
                    (SELECT created_at FROM records ORDER BY created_at DESC, num DESC LIMIT 1), \
                    (SELECT created_tz_min FROM records ORDER BY created_at DESC, num DESC LIMIT 1)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        v.status_line,
        format!(
            "Project \u{b7} active \u{b7} {} to {}",
            long_date(first, first_tz),
            long_date(last, last_tz)
        )
    );
    // every statement has evidence, and every quote is in its record word for word
    let mut quotes = 0;
    for s in v.sections.iter().flat_map(|s| &s.statements) {
        assert_ne!(s.evidence.len(), 0, "{} stands without evidence", s.text);
        assert_eq!(s.run_id.as_deref(), out["run_id"].as_str());
        for e in &s.evidence {
            let Some(record) = &e.record_id else {
                assert!(e.object_id.is_some());
                continue;
            };
            let text = env.text("SELECT text FROM records WHERE id = ?1", &[record]);
            let quote = e.quote.as_deref().unwrap();
            assert!(text.contains(quote), "{quote} is not in its record");
            let (a, b) = (e.quote_start.unwrap(), e.quote_end.unwrap());
            assert_eq!(text.chars().skip(a).take(b - a).collect::<String>(), quote);
            assert!(e.date.as_deref().unwrap().starts_with("2026-1"));
            quotes += 1;
        }
    }
    assert!(quotes >= 8);
    // the head: three sentences of the person, each its own quote
    let summary = section(&v, "SUMMARY");
    assert_eq!(summary.len(), 3);
    for s in summary {
        assert_eq!(s.evidence.len(), 1);
        assert_eq!(s.evidence[0].quote.as_deref(), Some(s.text.as_str()));
        assert_eq!(s.evidence[0].speaker_label.as_deref(), Some("You"));
    }
    // without facts about the project: the newest thing the person said about it
    let stands = section(&v, "WHERE IT STANDS");
    assert_eq!(stands.len(), 1);
    assert_eq!(stands[0].evidence[0].speaker.as_deref(), Some("user"));
    // objects: their own words under them, and the object itself
    let d = &section(&v, "DECISIONS")[0];
    assert_eq!(
        d.text,
        "Cycles is the renderer of the drift film, not Eevee."
    );
    assert_eq!(
        d.evidence[0].quote.as_deref(),
        Some("Wir nehmen Cycles für den Drift-Film")
    );
    assert_eq!(d.evidence[1].object_type.as_deref(), Some("decision"));
    assert_eq!(
        section(&v, "OPEN")[0].text,
        "Motion blur in Blender or in the edit?"
    );
    let l = &section(&v, "LESSONS")[0];
    assert!(l
        .text
        .starts_with("Frag bitte IMMER bevor du einen langen render startest"));
    assert!(l
        .evidence
        .iter()
        .any(|e| e.object_type.as_deref() == Some("lesson") && e.severity.is_some()));
    assert_eq!(
        section(&v, "DEAD ENDS")[0].text,
        "Eevee for the drift film \u{2014} the tyre marks flicker"
    );
    let timeline: Vec<&str> = section(&v, "TIMELINE")
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(timeline.len(), 3);
    assert!(timeline[0].ends_with(": first mention") && timeline[2].ends_with(": latest entry"));
    assert!(timeline
        .iter()
        .any(|t| t.ends_with("decided \u{2014} Renderer")));

    // the rendered body: the fixed structure of §12.3
    let body = &v.body_md;
    assert!(body.starts_with(&format!(
        "# drift-film\n\n{}\n*{NOTICE}*\n\n## SUMMARY\n- ",
        v.status_line
    )));
    assert!(body.contains("\n  - You: \"Wir nehmen Cycles für den Drift-Film\" \u{b7} "));
    assert!(body.contains("\n- [high] Frag bitte IMMER") && body.contains(" \u{2192} [[Lesson: "));
    assert!(body.contains(" \u{2192} [[Decision: Renderer]]"));
    let (record, _, _) = place(env, "Wir nehmen Cycles");
    assert!(body.contains(&format!(" [^{record}]\n")) && body.ends_with("]]"));
    assert!(body.contains(&format!("\n[^{record}]: [[{record}]]")));

    // how it was made: one run, no model
    let run_row = env.run(out["run_id"].as_str().unwrap());
    assert_eq!(
        json!([
            run_row["step"],
            run_row["mode"],
            run_row["model"],
            run_row["status"],
            run_row["prompt_version"]
        ]),
        json!(["write_notes", "no_ai", null, "ok", "note_extractive.v1"])
    );
    assert!(run_row["agent"]
        .as_str()
        .unwrap()
        .starts_with("cortex.notes@"));
    assert_eq!(run_row["input_count"], 2);
    assert_eq!(out["no_ai_run_id"], Value::Null);
    // the tables: no statement without evidence, one version, footnotes in provenance
    assert_eq!(
        env.num(
            "SELECT count(*) FROM note_statements s WHERE NOT EXISTS \
               (SELECT 1 FROM note_statement_evidence e WHERE e.statement_id = s.id)",
            &[]
        ),
        0
    );
    assert_eq!(
        env.rows("SELECT version, author, via, ledger_seq, actor LIKE 'cortex.notes@%' FROM note_versions WHERE note_id = (SELECT id FROM notes WHERE note_kind = 'project')"),
        [json!([1, "machine", "pipeline", null, 1])]
    );
    assert!(
        env.num(
            "SELECT count(*) FROM provenance WHERE object_type = 'note'",
            &[]
        ) >= 8
    );
    assert_eq!(
        env.rows(
            "SELECT origin, created_by, stale, summary IS NOT NULL FROM notes ORDER BY note_kind"
        ),
        [
            json!(["generated", "rules", 0, 1]),
            json!(["generated", "rules", 0, 1])
        ]
    );

    // the entity note: its label, and the fact as where it stands
    let e = view(env, &w.blender);
    assert_eq!((e.kind.as_str(), e.title.as_str()), ("entity", "Blender"));
    assert!(e.status_line.starts_with("Tool \u{b7} active \u{b7} "));
    let stands = section(&e, "WHERE IT STANDS");
    assert_eq!(stands[0].text, "Blender used for the drift film");
    assert_eq!(
        stands[0].evidence[0].quote.as_deref(),
        Some("Ich baue einen kurzen Drift-Film in Blender")
    );
    assert_eq!(
        stands[0].evidence[1].object_id.as_deref(),
        Some(w.fact.as_str())
    );
    // the form of §12.5 for the views
    let j = serde_json::to_value(&e).unwrap();
    assert_eq!(j["sections"][0]["name"], "SUMMARY");
    assert_eq!(
        j["sections"][0]["statements"][0]["evidence"][0]["verified"],
        false
    );
    env.verify_ok();
}

#[test]
fn a_target_needs_enough_behind_it_and_words_of_the_person() {
    let env = bare();
    // a project with three records: no note (§12.1)
    env.talk(
        "s-small",
        Some("/Users/lena/code/klein"),
        T0 - 3 * DAY,
        &A[..3],
        false,
    );
    let out = run(&env, &Deps::no_ai(&Words), &json!({}));
    assert_eq!(json!([out["targets"], out["created"]]), json!([0, 0]));
    // named on purpose, but nothing the person said can be quoted: no note either
    let only_ai: Vec<Row> = (0..4)
        .map(|_| ("assistant", "Ich lege die Szene in Blender an."))
        .collect();
    env.talk(
        "s-ai",
        Some("/Users/lena/code/leer"),
        T0 - 2 * DAY,
        &only_ai,
        false,
    );
    let project = env.text(
        "SELECT id FROM projects WHERE path = '/Users/lena/code/leer'",
        &[],
    );
    let out = run(
        &env,
        &Deps::no_ai(&Words),
        &json!({"targets": [{"type": "project", "id": project}]}),
    );
    assert_eq!(
        json!([out["targets"], out["created"], out["thin"]]),
        json!([1, 0, 1])
    );
    assert_eq!(env.num("SELECT count(*) FROM notes", &[]), 0);
}

// ------------------------------------------------------------------------------- incremental update

#[test]
fn an_update_writes_a_new_version_and_only_what_changed() {
    let w = world();
    let env = &w.env;
    let deps = Deps::no_ai(&Words);
    run(env, &deps, &json!({}));
    let first = view(env, &w.project);
    let stored = |env: &Env| {
        env.rows("SELECT id, text, created_rev, retired_at, created_at, run_id FROM note_statements ORDER BY id")
    };
    let rows_before = stored(env);

    // nothing new: no version, no row touched
    let out = run(env, &deps, &json!({}));
    assert_eq!(
        json!([out["unchanged"], out["updated"], out["created"]]),
        json!([2, 0, 0])
    );
    assert_eq!(env.num("SELECT count(*) FROM note_versions", &[]), 2);
    assert_eq!(stored(env), rows_before);

    // a new decision for the project; the fact about Blender is replaced by a newer one
    decision(
        env,
        &w.project.id,
        "Camera",
        "The camera stays top-down, without a cut.",
        T0 - 4 * DAY,
        "Die Kamera im Drift-Film bleibt immer von oben",
    );
    let newer = fact(
        env,
        &w.blender.id,
        "used_for",
        "the drift film and its first full render",
        "rendern wir den Drift-Film in Blender zum ersten Mal komplett",
    );
    env.exec(
        "UPDATE facts SET status = 'superseded', superseded_by = ?2 WHERE id = ?1",
        params![w.fact, newer],
    );
    let out = run(env, &deps, &json!({}));
    assert_eq!(json!([out["updated"], out["unchanged"]]), json!([2, 0]));

    // the project note: version 2, the decision added, everything else the same rows
    let second = view(env, &w.project);
    assert_eq!(second.version, 2);
    let ids = |v: &NoteView, name: &str| -> Vec<String> {
        section(v, name).iter().map(|s| s.id.clone()).collect()
    };
    for name in ["SUMMARY", "WHERE IT STANDS", "OPEN", "LESSONS", "DEAD ENDS"] {
        assert_eq!(
            ids(&first, name),
            ids(&second, name),
            "{name} was rewritten"
        );
    }
    let decisions = section(&second, "DECISIONS");
    assert_eq!(decisions.len(), 2);
    assert_eq!(
        decisions[0].text,
        "The camera stays top-down, without a cut."
    );
    assert_eq!(
        (decisions[0].since_version, decisions[1].since_version),
        (2, 1)
    );
    assert_eq!(decisions[1].id, section(&first, "DECISIONS")[0].id);
    let ops: Value = serde_json::from_str(&env.text(
        "SELECT ops_json FROM note_versions WHERE note_id = ?1 AND version = 2",
        &[&second.id],
    ))
    .unwrap();
    let count = |op: &str| {
        ops.as_array()
            .unwrap()
            .iter()
            .filter(|o| o["op"] == op)
            .count()
    };
    // added: the decision and its line in the timeline
    assert_eq!((count("add"), count("revise"), count("retire")), (2, 0, 0));
    assert_eq!(
        count("keep"),
        first
            .sections
            .iter()
            .map(|s| s.statements.len())
            .sum::<usize>()
    );
    let (camera, _, _) = place(env, "Die Kamera im Drift-Film bleibt");
    assert_eq!(
        env.text(
            "SELECT from_records_json FROM note_versions WHERE note_id = ?1 AND version = 2",
            &[&second.id]
        ),
        json!([camera]).to_string()
    );
    // rows of the first version: untouched, down to their run
    let untouched = env.num(
        "SELECT count(*) FROM note_statements WHERE note_id = ?1 AND created_rev = 1 AND retired_at IS NULL AND run_id <> ?2",
        &[&second.id, &out["run_id"].as_str().unwrap()],
    );
    assert_eq!(untouched, i64::try_from(count("keep")).unwrap());
    assert!(second
        .body_md
        .contains("- The camera stays top-down, without a cut. \u{2192} [[Decision: Camera]]"));

    // the entity note: the statement about the old fact is revised, the old row stays in the history
    let e = view(env, &w.blender);
    let stands = section(&e, "WHERE IT STANDS");
    assert_eq!(stands.len(), 1);
    assert_eq!(
        stands[0].text,
        "Blender used for the drift film and its first full render"
    );
    let old = stands[0]
        .revises
        .clone()
        .expect("it names the statement it replaces");
    assert_eq!(
        env.rows(&format!("SELECT text, retired_at IS NOT NULL, created_rev FROM note_statements WHERE id = '{old}'")),
        [json!(["Blender used for the drift film", 1, 1])]
    );
    let ops: Value = serde_json::from_str(&env.text(
        "SELECT ops_json FROM note_versions WHERE note_id = ?1 AND version = 2",
        &[&e.id],
    ))
    .unwrap();
    assert!(ops
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["op"] == "revise" && o["revises"] == old.as_str()));
    // a third run finds nothing to do
    let out = run(env, &deps, &json!({}));
    assert_eq!(json!([out["unchanged"], out["updated"]]), json!([2, 0]));
    assert_eq!(env.num("SELECT count(*) FROM note_versions", &[]), 4);
}

// ---------------------------------------------------------------------------------------- the vault

#[test]
fn vault_round_trip_an_edit_in_obsidian_comes_back_as_a_sealed_human_version() {
    let w = world();
    let env = &w.env;
    let dir = tempfile::tempdir().unwrap();
    let deps = Deps {
        tokens: &Words,
        ai: None,
        vault: Some(dir.path()),
    };
    let out = run(env, &deps, &json!({}));
    assert_eq!(
        json!([out["created"], out["files"], out["human_edits"]]),
        json!([2, 2, 0])
    );
    let note = view(env, &w.project);
    let rel = env.text("SELECT file_path FROM notes WHERE id = ?1", &[&note.id]);
    assert_eq!(rel, "Cortex/Unsorted/drift-film/drift-film.md");
    let path = dir.path().join(&rel);
    let written = std::fs::read_to_string(&path).unwrap();
    // frontmatter with the note's id, then the body, one line break at the end
    assert!(written.starts_with(&format!(
        "---\ncortex_id: {}\ntype: note\nkind: project\nproject: drift-film\n",
        note.id
    )));
    assert!(written.contains("\ncreated_by: ai\ncortex_generated: true\nsources: [rec_"));
    assert!(written.contains("\ncortex_version: 1\n---\n# drift-film\n"));
    assert!(written.ends_with("]]\n") && !written.ends_with("\n\n"));
    let (fields, body) = vault::parse(&written);
    assert_eq!(fields["cortex_id"], note.id);
    assert_eq!(body, note.body_md);
    let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(leftovers, ["drift-film.md"]);
    // nothing changed outside: reading back does nothing
    let report = vault::sync_back(&env.db, &env.clock, dir.path()).unwrap();
    assert_eq!(
        (report.files, report.amended.len(), report.unknown),
        (2, 0, 0)
    );

    // the person takes one statement out and writes a line of their own
    let records_before = records(env);
    let ledger_before = env.num("SELECT count(*) FROM ledger_entries", &[]);
    let removed = "Cycles is the renderer of the drift film, not Eevee.";
    let mut edited = String::new();
    for line in written.lines().filter(|l| !l.contains(removed)) {
        edited.push_str(line);
        edited.push('\n');
    }
    edited.push_str("\nMy own line: the film is for the autumn reel.\n");
    std::fs::write(&path, &edited).unwrap();
    let report = vault::sync_back(&env.db, &env.clock, dir.path()).unwrap();
    assert_eq!(report.amended, std::slice::from_ref(&note.id));

    // a human version, sealed as an amendment of the version it replaced
    let versions = env.rows(&format!(
        "SELECT version, author, actor, via, ledger_seq FROM note_versions WHERE note_id = '{}' ORDER BY version",
        note.id
    ));
    assert_eq!(versions.len(), 2);
    let (base, seal) = (
        versions[0][4].as_i64().unwrap(),
        versions[1][4].as_i64().unwrap(),
    );
    assert_eq!(
        json!([
            versions[1][0],
            versions[1][1],
            versions[1][2],
            versions[1][3]
        ]),
        json!([2, "human", "obsidian", "vault_file"])
    );
    assert_eq!(
        env.rows(&format!(
            "SELECT seq, object_type, op, author, refers_to_seq, object_id = '{}', actor LIKE 'cortex.notes@%' \
               FROM ledger_entries WHERE seq > {ledger_before} ORDER BY seq",
            note.id
        )),
        [
            json!([base, "note_version", "add", "machine", null, 1, 1]),
            json!([seal, "note_version", "amend", "human", base, 1, null]),
        ]
    );
    env.verify_ok();
    assert_eq!(
        records(env),
        records_before,
        "the original records are untouched"
    );
    // the note is the person's now, with their text
    let mine = view(env, &w.project);
    assert_eq!((mine.owner, mine.version), ("human", 2));
    assert!(mine
        .body_md
        .ends_with("My own line: the film is for the autumn reel."));
    assert!(!mine.body_md.contains(removed));
    assert_eq!(
        env.text("SELECT created_by FROM notes WHERE id = ?1", &[&note.id]),
        "user"
    );
    // the statement they removed is retired and remembered; the others still stand
    assert_eq!(section(&mine, "DECISIONS").len(), 0);
    assert_eq!(section(&mine, "SUMMARY").len(), 3);
    assert_eq!(
        env.rows(&format!(
            "SELECT field, value FROM human_overrides WHERE object_type = 'note' AND object_id = '{}' ORDER BY field",
            note.id
        )),
        [json!(["note_statement_rejected", removed]), json!(["owner", "human"])]
    );
    // reading back again finds nothing new
    let report = vault::sync_back(&env.db, &env.clock, dir.path()).unwrap();
    assert_eq!(report.amended, Vec::<String>::new());
    assert_eq!(
        env.num("SELECT count(*) FROM ledger_entries", &[]),
        ledger_before + 2
    );

    // new material: no run writes into the person's note or file any more — it proposes
    decision(
        env,
        &w.project.id,
        "Camera",
        "The camera stays top-down, without a cut.",
        T0 - 4 * DAY,
        "Die Kamera im Drift-Film bleibt immer von oben",
    );
    let out = run(env, &deps, &json!({}));
    assert_eq!(
        json!([out["suggested"], out["updated"], out["human_edits"]]),
        json!([1, 0, 0])
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    let after = view(env, &w.project);
    assert_eq!(
        (after.version, after.body_md.as_str()),
        (2, mine.body_md.as_str())
    );
    let card: Value = serde_json::from_str(&env.text(
        "SELECT payload_json FROM inbox_items WHERE kind = 'note_update' AND object_id = ?1 AND status = 'open'",
        &[&note.id],
    ))
    .unwrap();
    let proposed: Vec<&str> = card["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["text"].as_str().unwrap())
        .collect();
    assert!(proposed.contains(&"The camera stays top-down, without a cut."));
    assert!(
        !proposed.contains(&removed),
        "what the person removed is never proposed again"
    );
    assert!(card["summary"]
        .as_str()
        .unwrap()
        .ends_with("suggested for *drift-film*"));
    // and it is proposed once: the next run has nothing new
    let out = run(env, &deps, &json!({}));
    assert_eq!(json!([out["suggested"], out["unchanged"]]), json!([0, 2]));

    // a file changed outside is never overwritten, even when the writer is called directly
    let other = view(env, &w.blender);
    let other_path = dir
        .path()
        .join(env.text("SELECT file_path FROM notes WHERE id = ?1", &[&other.id]));
    let mut text = std::fs::read_to_string(&other_path).unwrap();
    text.push_str("\nA thought of mine.\n");
    std::fs::write(&other_path, &text).unwrap();
    let result = vault::write(&env.db.writer(), dir.path(), &other.id).unwrap();
    assert!(matches!(result, vault::Written::EditedOutside(_)));
    assert_eq!(std::fs::read_to_string(&other_path).unwrap(), text);
    // a file that lost its frontmatter is still known by its place
    std::fs::write(
        &other_path,
        format!("{}\n\nA thought of mine.\n", other.body_md),
    )
    .unwrap();
    let report = vault::sync_back(&env.db, &env.clock, dir.path()).unwrap();
    assert_eq!(report.amended, std::slice::from_ref(&other.id));
    assert_eq!(view(env, &w.blender).owner, "human");
    env.verify_ok();
    assert_eq!(records(env), records_before);
}

#[test]
fn a_note_file_follows_its_note_and_a_moved_file_keeps_it() {
    let w = world();
    let env = &w.env;
    let dir = tempfile::tempdir().unwrap();
    let deps = Deps {
        tokens: &Words,
        ai: None,
        vault: Some(dir.path()),
    };
    // the folder comes from the caller; the setting is where the service finds it
    assert_eq!(vault::configured(&env.db.writer()).unwrap(), None);
    env.set(vault::SETTING, &json!(dir.path().to_str().unwrap()));
    assert_eq!(
        vault::configured(&env.db.writer()).unwrap().as_deref(),
        Some(dir.path())
    );
    run(env, &deps, &json!({}));
    let note = view(env, &w.project);
    let old = dir.path().join("Cortex/Unsorted/drift-film/drift-film.md");
    // a new version replaces the file, in one step
    decision(
        env,
        &w.project.id,
        "Camera",
        "The camera stays top-down, without a cut.",
        T0 - 4 * DAY,
        "Die Kamera im Drift-Film bleibt immer von oben",
    );
    let out = run(env, &deps, &json!({}));
    assert_eq!(json!([out["updated"], out["files"]]), json!([1, 1]));
    let text = std::fs::read_to_string(&old).unwrap();
    assert!(text.contains("\ncortex_version: 2\n") && text.contains("The camera stays top-down"));
    assert_eq!(vault::parse(&text).1, view(env, &w.project).body_md);
    // the person moves the file inside the vault: the note keeps it, no version
    let moved = dir.path().join("Cortex/Film/drift.md");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&old, &moved).unwrap();
    let report = vault::sync_back(&env.db, &env.clock, dir.path()).unwrap();
    assert_eq!((report.moved, report.amended.len()), (1, 0));
    assert_eq!(
        env.text("SELECT file_path FROM notes WHERE id = ?1", &[&note.id]),
        "Cortex/Film/drift.md"
    );
    assert_eq!(view(env, &w.project).owner, "machine");
    // a foreign Markdown file in the folder is left alone
    std::fs::write(
        dir.path().join("Cortex/Film/mine.md"),
        "# Mine\n\nNot a system note.\n",
    )
    .unwrap();
    let report = vault::sync_back(&env.db, &env.clock, dir.path()).unwrap();
    assert_eq!((report.unknown, report.amended.len()), (1, 0));
}

// ----------------------------------------------------------------------------------- pause and resume

#[test]
fn a_paused_job_stops_and_continues_from_its_checkpoint() {
    let w = world();
    let env = &w.env;
    let deps = Deps::no_ai(&Words);
    let job = env.queue("write_notes", &json!({}));
    jobs::set_state(&env.db.writer(), &job, "pause").unwrap();
    let out = notes::run_job(&env.db, &env.clock, &job, &deps).unwrap();
    assert_eq!(json!([out["stopped"], out["targets"]]), json!([true, 0]));
    assert_eq!(env.num("SELECT count(*) FROM notes", &[]), 0);
    assert_eq!(
        env.run(out["run_id"].as_str().unwrap())["status"],
        "partial"
    );
    assert_eq!(jobs::status(&env.db.writer(), &job).unwrap(), "paused");
    // a job that got as far as the entity continues after it
    {
        let c = env.db.writer();
        jobs::set_state(&c, &job, "resume").unwrap();
        assert_eq!(jobs::claim(&c, "test", env.now()).unwrap().unwrap().id, job);
        jobs::checkpoint(
            &c,
            &job,
            0.5,
            &json!({}),
            &json!({"after": w.blender.key(), "done": 1}),
            env.now(),
        )
        .unwrap();
    }
    let out = notes::run_job(&env.db, &env.clock, &job, &deps).unwrap();
    assert_eq!(
        json!([out["stopped"], out["targets"], out["created"]]),
        json!([false, 1, 1])
    );
    assert_eq!(
        env.rows("SELECT note_kind FROM notes"),
        [json!(["project"])]
    );
    assert_eq!(jobs::status(&env.db.writer(), &job).unwrap(), "done");
}

// ---------------------------------------------------------------------------------- through a model

/// The handles a call gives: records in the order they are sent.
fn handles(env: &Env, order: &[String]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for id in order {
        let n = out.len() + 1;
        out.entry(id.clone()).or_insert_with(|| format!("r{n}"));
    }
    let _ = env;
    out
}

#[test]
fn a_model_writes_the_note_and_quotes_are_checked_word_for_word() {
    let w = world();
    let env = &w.env;
    for c in &w.convs {
        env.open_space(c, "Building", "all");
    }
    let (fake, _) = env.api();
    let ai = env.ai(&fake);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
        vault: None,
    };
    let only = json!({"targets": [{"type": "project", "id": w.project.id}]});
    let rec = |needle: &str| place(env, needle).0;
    let sent: Vec<String> = {
        let c = env.db.writer();
        let m = material::load(&c, &w.project, env.now(), None)
            .unwrap()
            .unwrap();
        m.records.iter().map(|r| r.id.clone()).collect()
    };
    let h = handles(env, &sent);
    let answer = json!({"title": "Drift film", "status_word": "active", "ops": [], "sections": [
      {"name": "SUMMARY", "statements": [
        {"text": "A short drift film made in Blender.",
         "evidence": [{"r": h[&rec("Ich baue einen kurzen")], "quote": "einen kurzen Drift-Film in Blender"}]},
        {"text": "It plays at night on a wet junction.",
         "evidence": [{"r": h[&rec("nassen Kreuzung spielen")], "quote": "nachts auf einer nassen  Kreuzung"}]},
        // almost the person's words: one letter off. Close enough for the general quote check,
        // not for a note.
        {"text": "It has its own music.",
         "evidence": [{"r": h[&rec("eigene Musik, kein")], "quote": "Der Drift-Film bekommt eigene Musik, kein gekauftes Stuck."}]}]},
      {"name": "WHERE IT STANDS", "statements": [
        {"text": "The first full render ran in Blender.",
         "evidence": [{"r": h[&rec("zum ersten Mal komplett")], "quote": "rendern wir den Drift-Film in Blender zum ersten Mal komplett"}]}]},
      {"name": "DECISIONS", "statements": [
        {"text": "Cycles is the renderer.",
         "evidence": [{"object_ref": "D1"}, {"r": h[&rec("Wir nehmen Cycles")], "quote": "Wir nehmen Cycles für den Drift-Film"}]}]},
      {"name": "LESSONS", "statements": [
        {"text": "Ask before starting a long render.", "evidence": [{"object_ref": "L1"}]},
        {"text": "Something nobody said.", "evidence": [{"object_ref": "L7"}]}]}]});
    fake.push_text(&answer.to_string(), 2_400, 380);
    let before = env.originals();
    let out = run(env, &deps, &only);
    assert_eq!(
        json!([out["created"], out["fallbacks"], out["waiting_budget"]]),
        json!([1, 0, null])
    );
    assert_eq!(fake.calls(), 1);
    assert_eq!(env.originals(), before);

    let v = view(env, &w.project);
    assert_eq!(v.title, "drift-film", "a project is called by its name");
    let texts: Vec<&str> = v
        .sections
        .iter()
        .flat_map(|s| &s.statements)
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(
        texts,
        [
            "A short drift film made in Blender.",
            "It plays at night on a wet junction.",
            "The first full render ran in Blender.",
            "Cycles is the renderer.",
            "Ask before starting a long render."
        ],
        "the almost-right quote and the unknown reference took their statements with them"
    );
    // a normalised quote points at the words as they stand in the record
    assert_eq!(
        section(&v, "SUMMARY")[1].evidence[0].quote.as_deref(),
        Some("nachts auf einer nassen Kreuzung")
    );
    let d = &section(&v, "DECISIONS")[0];
    assert_eq!(
        (
            d.evidence[0].object_type.as_deref(),
            d.evidence[1].quote.as_deref()
        ),
        (
            Some("decision"),
            Some("Wir nehmen Cycles für den Drift-Film")
        )
    );
    // the run names the model; the statements belong to it
    let run_row = env.run(out["run_id"].as_str().unwrap());
    assert_eq!(
        json!([
            run_row["mode"],
            run_row["provider"],
            run_row["model"],
            run_row["prompt_version"],
            run_row["schema_version"],
            run_row["tokens_in"]
        ]),
        json!([
            "api",
            "anthropic",
            "test-model",
            "note_write.v3",
            "note.v3",
            2_400
        ])
    );
    assert_eq!(
        env.text("SELECT created_by FROM notes WHERE id = ?1", &[&v.id]),
        "ai"
    );
    // what the model was shown: the spec's prompt, the material under short names, the records
    let seen = fake.seen_text();
    assert!(seen.contains("TASK: Write or update a memory note about ONE subject"));
    assert!(seen.contains("<material>\nsubject: drift-film\nkind: project\n"));
    assert!(seen.contains("\nD1: Cycles is the renderer of the drift film, not Eevee. | r"));
    assert!(
        seen.contains("\nL1: Frag bitte IMMER") && seen.contains("\nX1: Eevee for the drift film")
    );
    assert!(seen.contains("\nY1: Motion blur in Blender or in the edit?"));
    assert!(seen.contains("<records>\n<r id=\"r1\""));

    // an update: the statements that stand travel as S1…, only what changed is rewritten
    decision(
        env,
        &w.project.id,
        "Camera",
        "The camera stays top-down, without a cut.",
        T0 - 4 * DAY,
        "Die Kamera im Drift-Film bleibt immer von oben",
    );
    let mut order: Vec<String> = [
        "Ich baue einen kurzen",
        "nassen Kreuzung spielen",
        "zum ersten Mal komplett",
        "Wir nehmen Cycles",
    ]
    .iter()
    .map(|n| rec(n))
    .collect();
    order.extend(sent.iter().cloned());
    let h = handles(env, &order);
    let update = json!({"title": "Drift film", "status_word": "active",
      "ops": [{"op": "keep", "id": "S1", "reason": "still true"}, {"op": "revise", "id": "S2", "reason": "camera decided"},
              {"op": "add", "id": null, "reason": "new decision"}, {"op": "retire", "id": "S5", "reason": "not about this film"}],
      "sections": [
      {"name": "SUMMARY", "statements": [
        {"existing_id": "S1", "text": "A short drift film made in Blender.",
         "evidence": [{"r": "r1", "quote": "einen kurzen Drift-Film in Blender"}]},
        {"existing_id": "S2", "text": "It plays at night on a wet junction, seen from above.",
         "evidence": [{"r": "r2", "quote": "nachts auf einer nassen Kreuzung"},
                      {"r": h[&rec("bleibt immer von oben")], "quote": "bleibt immer von oben, kein Schnitt"}]}]},
      {"name": "WHERE IT STANDS", "statements": [
        {"existing_id": "S3", "text": "The first full render ran in Blender.",
         "evidence": [{"r": "r3", "quote": "rendern wir den Drift-Film in Blender zum ersten Mal komplett"}]}]},
      {"name": "DECISIONS", "statements": [
        {"existing_id": "S4", "text": "Cycles is the renderer.", "evidence": [{"object_ref": "D2"}]},
        {"text": "The camera stays top-down without a cut.", "evidence": [{"object_ref": "D1"}]}]}]});
    fake.push_text(&update.to_string(), 2_900, 420);
    let out = run(env, &deps, &only);
    assert_eq!(
        json!([out["updated"], out["fallbacks"], out["statements"]]),
        json!([1, 0, [1, 1, 1]])
    );
    let seen = fake.seen_text();
    assert!(seen.contains("existing statements:\nS1 [SUMMARY]: A short drift film made in Blender. | r1 \"einen kurzen Drift-Film in Blender\""));
    assert!(seen.contains("\nS4 [DECISIONS]: Cycles is the renderer. | D2 | r4 \"Wir nehmen Cycles für den Drift-Film\""));
    let second = view(env, &w.project);
    assert_eq!(second.version, 2);
    let kept = |name: &str, i: usize| {
        (
            section(&v, name)[i].id.clone(),
            section(&second, name)[i].id.clone(),
        )
    };
    for (a, b) in [
        kept("SUMMARY", 0),
        kept("WHERE IT STANDS", 0),
        kept("DECISIONS", 0),
    ] {
        assert_eq!(a, b, "a kept statement is the same row");
    }
    let revised = &section(&second, "SUMMARY")[1];
    assert_eq!(
        revised.text,
        "It plays at night on a wet junction, seen from above."
    );
    assert_eq!(
        revised.revises.as_deref(),
        Some(section(&v, "SUMMARY")[1].id.as_str())
    );
    assert_eq!(revised.evidence.len(), 2);
    assert_eq!(
        section(&second, "DECISIONS")[1].text,
        "The camera stays top-down without a cut."
    );
    assert_eq!(
        section(&second, "LESSONS").len(),
        0,
        "retired, but kept in the history"
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM note_statements WHERE note_id = ?1 AND retired_at IS NOT NULL",
            &[&v.id]
        ),
        2
    );
    let ops = env.text(
        "SELECT ops_json FROM note_versions WHERE note_id = ?1 AND version = 2",
        &[&v.id],
    );
    assert!(
        ops.contains("\"op\":\"retire\"") && ops.contains("\"reason\":\"not about this film\"")
    );
    env.verify_ok();
}

#[test]
fn without_a_usable_answer_the_note_is_built_from_what_is_stored() {
    let w = world();
    let env = &w.env;
    for c in &w.convs {
        env.open_space(c, "Building", "all");
    }
    let (fake, _) = env.api();
    let ai = env.ai(&fake);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
        vault: None,
    };
    let only = json!({"targets": [{"type": "project", "id": w.project.id}]});
    // never valid: the whole ladder is used up
    for _ in 0..4 {
        fake.push_text("I would rather write prose, sorry.", 500, 10);
    }
    let out = run(env, &deps, &only);
    assert_eq!(json!([out["created"], out["fallbacks"]]), json!([1, 1]));
    assert!(out["fallback_reason"]
        .as_str()
        .unwrap()
        .starts_with("invalid answer"));
    // the statements belong to a run that says so: no model
    let no_ai = out["no_ai_run_id"].as_str().expect("a second run row");
    let run_row = env.run(no_ai);
    assert_eq!(
        json!([run_row["mode"], run_row["model"], run_row["prompt_version"]]),
        json!(["no_ai", null, "note_extractive.v1"])
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM note_statements WHERE run_id IS NOT ?1",
            &[&no_ai]
        ),
        0
    );
    assert_eq!(env.text("SELECT created_by FROM notes", &[]), "rules");
    // No AI as the mode: the provider is never asked
    env.set("memory.mode", &json!("no_ai"));
    let calls = fake.calls();
    let out = run(env, &deps, &json!({"rebuild": true}));
    assert_eq!(fake.calls(), calls);
    assert_eq!(env.run(out["run_id"].as_str().unwrap())["mode"], "no_ai");
}

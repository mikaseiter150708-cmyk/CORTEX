//! Carry over (spec 25), the acceptance tests of §10 that live in the core: `carry_tNN_…` maps 1:1
//! to test NN of the spec's list. Tests 6, 7, 8, 11 and 12 need the service (crates/cortex,
//! `carry_tests`), test 10 the MCP layer (crates/cortex-tools, `contract.rs`). Every record here
//! is invented, in a temporary folder.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::ids::new_id;
use cortex_core::ingest::{chatgpt_export, store_batch, Capture, NormConversation, NormMessage};
use cortex_core::ledger::Ledger;
use cortex_core::lessons::Deps;
use cortex_core::recall::{self, carry, Destination, RecallMode, RecallRequest};
use cortex_core::{classify, directions, facts, jobs, lessons, prefs, record};
use lessons_common::*;
use serde_json::{json, Value};

/// The person's conversation with a correction (05 §8.11 example A), a decision with a wish
/// (§11.5) and an idea with a dead end (§13.5): every No-AI step finds something in it.
const TALK: &[Row] = &[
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
    ("user", "was wäre, wenn die notes direkt als obsidian canvas rauskommen?"),
    ("assistant", "Möglich: .canvas ist JSON mit nodes und edges …"),
    (
        "user",
        "ich hab gestern versucht die embeddings mit nomic-embed in rust direkt zu laden, ging nicht, ort crasht auf intel macs",
    ),
];

fn engine(env: &Env) -> recall::Env<'static> {
    recall::Env {
        now_ms: env.now(),
        caches: None,
        embedder: None,
        tokens: &Words,
    }
}

fn carry_req(conv: &str, client: &str, dest: Option<Destination>) -> RecallRequest {
    RecallRequest {
        client: client.into(),
        destination: dest,
        mode: RecallMode::CarryOver,
        source_conversation: Some(conv.into()),
        budget_tokens: carry::BUDGET,
        tool: carry::TOOL.into(),
        ..RecallRequest::default()
    }
}

fn run(env: &Env, req: &RecallRequest) -> recall::RecallAnswer {
    let r = env.db.reader().unwrap();
    recall::recall(&r, &engine(env), req).unwrap()
}

/// Every derived object the steps can make, by table.
fn derived(env: &Env) -> Value {
    let mut m = serde_json::Map::new();
    for t in [
        "lessons",
        "lesson_candidates",
        "preferences",
        "decisions",
        "memory_candidates",
        "facts",
        "directions",
        "dead_ends",
    ] {
        m.insert(
            t.into(),
            json!(env.num(&format!("SELECT count(*) FROM {t}"), &[])),
        );
    }
    Value::Object(m)
}

fn total(v: &Value) -> i64 {
    v.as_object()
        .unwrap()
        .values()
        .map(|x| x.as_i64().unwrap())
        .sum()
}

/// The service's worker in small: claim job after job (by priority, as `jobs::claim` picks) and
/// run it in No-AI mode until the queue is empty. Returns the kinds in the order they ran.
fn drain(env: &Env) -> Vec<String> {
    let deps = Deps::no_ai(&Words);
    let fdeps = facts::Deps {
        tokens: &Words,
        ai: None,
        embedder: None,
    };
    let mut ran = Vec::new();
    for _ in 0..100 {
        let job = {
            let w = env.db.writer();
            jobs::claim(&w, "test", env.now()).unwrap()
        };
        let Some(job) = job else { return ran };
        ran.push(job.kind.clone());
        let (db, clock) = (&env.db, &env.clock);
        match job.kind.as_str() {
            "classify" => {
                classify::run_job(db, clock, &job.id, &Words, None).unwrap();
            }
            "detect_lessons" => {
                lessons::run_detect_job(db, clock, &job.id, &deps).unwrap();
            }
            "merge_lessons" => {
                lessons::run_merge_job(db, clock, &job.id, &deps).unwrap();
            }
            "extract_prefs_decisions" => {
                prefs::run_job(db, clock, &job.id, &deps).unwrap();
            }
            "extract_directions" => {
                directions::run_directions_job(db, clock, &job.id, &deps).unwrap();
            }
            "extract_conv" => {
                facts::run_extract_job(db, clock, &job.id, &fdeps).unwrap();
            }
            other => panic!("unexpected job {other}"),
        }
    }
    panic!("the queue did not come to rest")
}

/// The normal processing of resting conversations (what the worker queues after an import).
fn normal(env: &Env) -> Vec<String> {
    let w = env.db.writer();
    let now = env.now();
    for (kind, p) in [
        ("classify", 25),
        ("detect_lessons", 28),
        ("merge_lessons", 27),
        ("extract_conv", 26),
        ("extract_prefs_decisions", 26),
        ("extract_directions", 25),
    ] {
        jobs::enqueue(&w, kind, &json!({}), p, Some(kind), now).unwrap();
    }
    drop(w);
    drain(env)
}

/// Test 1: a conversation of a `local_only` space carried over to a cloud target is an empty
/// block with `hidden`.
#[test]
fn carry_t01_local_only_space_to_a_cloud_target_is_an_empty_block_with_hidden() {
    let env = bare();
    let conv = env.talk("med", None, T0 - DAY, TALK, false);
    env.open_space(&conv, "Medical", "local_only");
    let cloud = run(
        &env,
        &carry_req(&conv, "claude-code", Some(Destination::Remote)),
    );
    let lines: Vec<&str> = cloud.text.lines().collect();
    assert_eq!(lines.len(), 2, "{}", cloud.text);
    assert!(lines[0].starts_with("<cortex_memory source=\"carry_over\""));
    assert_eq!(lines[1], "</cortex_memory>");
    // the block itself says what was left out (spec 25 test 1: "ein leerer Block mit hidden")
    assert!(
        lines[0].contains(&format!(
            "hidden=\"{}\" hidden_reason=\"space_not_allowed\"",
            TALK.len()
        )),
        "{}",
        lines[0]
    );
    assert!(!cloud.text.contains("sqlite") && !cloud.text.contains("med"));
    let h = cloud.hidden.clone().expect("hidden");
    assert_eq!(h.reason, "space_not_allowed");
    assert_eq!(h.count, TALK.len() as u64);
    assert!(cloud.items.is_empty() && cloud.lessons.is_empty());
    assert_eq!(cloud.carry.as_ref().unwrap()["title"], Value::Null);
    // a copy target is a cloud target too (§5); on this Mac or in the window it is there
    let local = run(
        &env,
        &carry_req(&conv, "ollama-local", Some(Destination::Local)),
    );
    assert!(local.hidden.is_none() && local.text.contains("LAST WORDS"));
    let me = run(&env, &carry_req(&conv, "app", None));
    assert!(me.text.contains("sqlite + sqlcipher"));
}

/// Test 2: a conversation that is not resting carries the mark and no model is called.
#[test]
fn carry_t02_unrested_conversation_is_marked_and_calls_no_model() {
    let env = bare();
    let (provider, _account) = env.api();
    let conv = env.talk("live", None, T0 - HOUR, TALK, true);
    // a minute after its last message: not resting (05 §1.2)
    let last: i64 = env.num("SELECT ended_at FROM conversations WHERE id = ?1", &[&conv]);
    env.clock.set(last + 60_000);
    let before = (
        env.num("SELECT count(*) FROM ai_usage", &[]),
        env.num("SELECT count(*) FROM derivation_runs", &[]),
        env.num("SELECT count(*) FROM jobs", &[]),
    );
    let a = run(&env, &carry_req(&conv, "app", None));
    let second = a.text.lines().nth(1).unwrap();
    assert_eq!(second, carry::NOT_PROCESSED);
    assert_eq!(a.carry.as_ref().unwrap()["resting"], false);
    // the steps the worker would run now find nothing due: still no call, even with a model set up
    let ai = env.ai(&provider);
    let d = env.detect(&env.deps(Some(&ai), None), &json!({}));
    assert_eq!(d["conversations"], 0, "{d}");
    assert_eq!(provider.calls(), 0, "no language model on the carry path");
    assert_eq!(env.num("SELECT count(*) FROM ai_usage", &[]), before.0);
    assert_eq!(
        env.num(
            "SELECT count(*) FROM derivation_runs WHERE status = 'ok' AND tokens_in > 0",
            &[]
        ),
        0
    );
    let _ = before.1;
    assert!(before.2 <= env.num("SELECT count(*) FROM jobs", &[]));
    // ten quiet minutes later it rests and the mark is gone
    env.clock.set(last + 11 * 60_000);
    let b = run(&env, &carry_req(&conv, "app", None));
    assert!(!b.text.contains(carry::NOT_PROCESSED));
    assert_eq!(provider.calls(), 0);
}

/// Test 3: "Refresh first" queues exactly J1, J5, J6, J7, J8; the normal processing afterwards
/// adds no duplicates.
#[test]
fn carry_t03_refresh_first_queues_exactly_j1_j5_j6_j7_j8_and_later_adds_no_duplicates() {
    let env = bare();
    let conv = env.talk(
        "fresh",
        Some("/Users/lena/code/drift-film"),
        T0 - HOUR,
        TALK,
        true,
    );
    let last: i64 = env.num("SELECT ended_at FROM conversations WHERE id = ?1", &[&conv]);
    env.clock.set(last + 60_000);
    let plan = carry::refresh_plan(&env.db.reader().unwrap(), &conv, env.now()).unwrap();
    assert_eq!(plan.mode, "no_ai");
    assert_eq!(plan.cost_usd, 0.0);
    assert!(
        plan.suggest_wrap_up,
        "Claude Code can write its own wrap-up"
    );
    let ids = carry::refresh(&env.db.writer(), &conv, env.now()).unwrap();
    assert_eq!(ids.len(), 5);
    let kinds: Vec<String> = env
        .rows("SELECT type FROM jobs ORDER BY priority DESC, type")
        .iter()
        .map(|r| r[0].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        kinds,
        [
            "classify",
            "detect_lessons",
            "extract_directions",
            "extract_prefs_decisions",
            "merge_lessons"
        ],
        "exactly J1, J5, J7, J8 and then J6"
    );
    // asking again while they wait queues nothing twice
    assert_eq!(
        carry::refresh(&env.db.writer(), &conv, env.now()).unwrap(),
        ids
    );
    let ran = drain(&env);
    assert_eq!(ran[0], "classify", "{ran:?}");
    assert_eq!(ran.last().unwrap(), "merge_lessons", "{ran:?}");
    // facts (J2–J4) are not part of the refresh; the later processing may add them
    let without_facts = |mut v: Value| {
        v.as_object_mut().unwrap().remove("facts");
        v
    };
    let after_refresh = without_facts(derived(&env));
    assert!(
        env.num("SELECT count(*) FROM lessons", &[]) >= 1,
        "{after_refresh}"
    );
    assert!(total(&after_refresh) >= 3, "{after_refresh}");
    // the conversation rests; the normal processing runs over everything
    env.clock.set(last + 2 * HOUR);
    normal(&env);
    assert_eq!(without_facts(derived(&env)), after_refresh, "no duplicates");
    for (t, col) in [
        ("lessons", "rule"),
        ("memory_candidates", "statement"),
        ("directions", "statement"),
        ("dead_ends", "statement"),
    ] {
        assert_eq!(
            env.num(
                &format!("SELECT count(*) FROM (SELECT {col} FROM {t} GROUP BY {col} HAVING count(*) > 1)"),
                &[]
            ),
            0,
            "{t}"
        );
    }
    // the carry over now has the lesson of its own conversation
    let a = run(&env, &carry_req(&conv, "app", None));
    assert!(a.text.contains("LESSONS (must follow):"), "{}", a.text);
}

/// A carry-over block as it comes back pasted, wrapped or not.
fn pasted(wrapped: bool) -> String {
    let inner = "FROM:\n\
- Claude Code \u{b7} \"s-render\" \u{b7} last message 2026-11-30T21:14:03+01:00 [C:K2M9QX]\n\
LAST WORDS (verbatim, the person's own messages):\n\
- 2026-11-30T21:10:00+01:00 \u{201c}STOPP. frag bitte IMMER bevor du einen langen render startest, das blockiert mir den mac. ich hab das schon mal gesagt\u{201d} [src: rec_AB1234]\n\
- 2026-11-30T21:11:00+01:00 \u{201c}wir bleiben bei sqlite + sqlcipher, postgres ist overkill für eine lokale app\u{201d} [src: rec_AB1235]\n\
- 2026-11-30T21:12:00+01:00 \u{201c}nein. und antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe\u{201d} [src: rec_AB1236]\n\
- 2026-11-30T21:13:00+01:00 \u{201c}was wäre, wenn die notes direkt als obsidian canvas rauskommen?\u{201d} [src: rec_AB1237]\n\
- 2026-11-30T21:14:00+01:00 \u{201c}ich hab gestern versucht die embeddings mit nomic-embed in rust direkt zu laden, ging nicht, ort crasht auf intel macs\u{201d} [src: rec_AB1238]\n\
LESSONS (must follow):\n\
- [high] Frag bitte IMMER bevor du einen langen render startest. (corrected 2\u{d7}, last 2026-11-30) [L:K2M9QY]\n";
    if wrapped {
        format!(
            "<cortex_memory source=\"carry_over\" conversation=\"conv_x\" project=\"drift-film\" generated=\"2026-11-30T21:15:00+01:00\" recall_id=\"rcl_01JFA2ECHO\" as_of=\"2026-11-30\">\n{inner}</cortex_memory>"
        )
    } else {
        inner.to_string()
    }
}

/// One conversation as the extension captures it live: the AI started a render, the person pasted
/// the block and asked to go on.
fn through_extension(env: &Env, wrapped: bool) {
    let messages = vec![
        NormMessage {
            external_id: "ext-1".into(),
            speaker: "assistant".into(),
            author: "machine".into(),
            claimed_at_ms: Some(T0 - 2 * HOUR),
            text: "Starte jetzt: blender -b drift.blend -a (4096 samples, ca. 3 h 40 min).".into(),
            ..NormMessage::default()
        },
        NormMessage {
            external_id: "ext-2".into(),
            speaker: "user".into(),
            author: "human".into(),
            claimed_at_ms: Some(T0 - 2 * HOUR + 60_000),
            text: format!("{}\nmach da weiter", pasted(wrapped)),
            ..NormMessage::default()
        },
        NormMessage {
            external_id: "ext-3".into(),
            speaker: "assistant".into(),
            author: "machine".into(),
            claimed_at_ms: Some(T0 - 2 * HOUR + 120_000),
            text: "Okay, ich mache weiter.".into(),
            ..NormMessage::default()
        },
    ];
    let conv = NormConversation {
        external_id: "ext-conv".into(),
        title: Some("Render".into()),
        ..NormConversation::default()
    };
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let ledger = Ledger::load(&tx, &env.clock).unwrap();
    let src =
        record::ensure_source(&tx, "browser_ext_chatgpt", "Browser: ChatGPT", None, T0).unwrap();
    store_batch(
        &tx,
        &ledger,
        &src,
        "browser_ext_chatgpt",
        chatgpt_export::FAMILY,
        &conv,
        &messages,
        Capture::Live,
    )
    .unwrap();
    tx.commit().unwrap();
}

/// The same block in a `ChatGPT` export (`conversations.json`).
fn through_chatgpt_export(env: &Env, dir: &std::path::Path, wrapped: bool) {
    let node =
        |id: &str, parent: Option<&str>, child: Option<&str>, role: &str, t: f64, text: &str| {
            json!({"id": id, "parent": parent, "children": child.map_or_else(Vec::new, |c| vec![c]),
               "message": {"id": id, "author": {"role": role}, "create_time": t,
                           "content": {"content_type": "text", "parts": [text]}, "metadata": {}}})
        };
    let t = (T0 - 3 * HOUR) as f64 / 1000.0;
    let export = json!([{
        "title": "Weiter mit dem Render", "create_time": t, "update_time": t + 120.0,
        "conversation_id": "echo-1", "id": "echo-1", "current_node": "n3",
        "mapping": {
            "root": {"id": "root", "parent": null, "children": ["n1"], "message": null},
            "n1": node("n1", Some("root"), Some("n2"), "assistant", t, "Starte jetzt: blender -b drift.blend -a (4096 samples)."),
            "n2": node("n2", Some("n1"), Some("n3"), "user", t + 60.0, &format!("{}\nbitte weiter", pasted(wrapped))),
            "n3": node("n3", Some("n2"), None, "assistant", t + 120.0, "Gut, weiter."),
        }
    }]);
    let path = dir.join(format!("conversations-{wrapped}.json"));
    std::fs::write(&path, export.to_string()).unwrap();
    let parsed = chatgpt_export::parse(&path).unwrap();
    let mut w = env.db.writer();
    let src = record::ensure_source(
        &w,
        chatgpt_export::KIND,
        "ChatGPT export",
        Some("export"),
        T0,
    )
    .unwrap();
    for p in parsed {
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &env.clock).unwrap();
        store_batch(
            &tx,
            &ledger,
            &src,
            chatgpt_export::KIND,
            chatgpt_export::FAMILY,
            &p.conv,
            &p.messages,
            Capture::Import,
        )
        .unwrap();
        tx.commit().unwrap();
    }
}

/// Test 4: a pasted block that comes back through the extension and a `ChatGPT` export makes no
/// lesson, decision, preference or fact (nor any other derived object).
#[test]
fn carry_t04_an_echoed_block_from_the_extension_and_a_chatgpt_export_derives_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let run_with = |wrapped: bool| -> Value {
        let env = bare();
        env.clock.set(T0 - HOUR);
        through_extension(&env, wrapped);
        through_chatgpt_export(&env, tmp.path(), wrapped);
        env.clock.set(T0 + DAY);
        normal(&env);
        derived(&env)
    };
    let echoed = run_with(true);
    assert_eq!(total(&echoed), 0, "{echoed}");
    // the same words typed by the person (no block around them) do make objects: the test bites
    let typed = run_with(false);
    assert!(total(&typed) > 0, "{typed}");
}

/// Test 5: sub-agent conversations and "Not mine" are not in the list of suggestions.
#[test]
fn carry_t05_suggestions_leave_out_sub_agents_and_not_mine() {
    let env = bare();
    let mut convs = Vec::new();
    for i in 0..7 {
        let name = format!("c{i}");
        let text: &'static str =
            Box::leak(format!("message number {i} of the person").into_boxed_str());
        convs.push(env.talk(
            &name,
            None,
            T0 - DAY + i * HOUR,
            &[("user", text), ("assistant", "ok")],
            false,
        ));
    }
    // the two newest are a sub-agent's transcript and one marked "Not mine"
    env.exec(
        "UPDATE conversations SET meta = json_set(meta, '$.parent_session', 'sess-1') WHERE id = ?1",
        [&convs[6]],
    );
    env.exec(
        "UPDATE conversations SET not_mine = 1, not_mine_at = ?2 WHERE id = ?1",
        rusqlite::params![convs[5], T0],
    );
    // the newest of all: a memory file and project instructions — documents of the person, with
    // no answer of an AI, are no conversations to carry on (critic round 1: "MEMORY" and
    // "Tidepool · project instructions" were in the list)
    env.talk(
        "memory-file",
        None,
        T0 - HOUR,
        &[("user", "- Prefers pnpm\n- Works on the Tidepool app")],
        false,
    );
    env.talk(
        "project-instructions",
        None,
        T0 - HOUR / 2,
        &[("user", "Answer in German. Keep replies short.")],
        false,
    );
    let s = carry::suggestions(&env.db.reader().unwrap(), carry::SUGGESTIONS, env.now()).unwrap();
    let ids: Vec<&str> = s.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(ids, [&convs[4], &convs[3], &convs[2], &convs[1], &convs[0]]);
    assert!(s.iter().all(|x| x.source == "Claude Code" && x.mcp));
}

/// Test 9: every line carries a ref, and LAST WORDS holds only records of the person.
#[test]
fn carry_t09_every_line_has_a_ref_and_last_words_are_only_human() {
    let env = bare();
    let conv = env.talk(
        "refs",
        Some("/Users/lena/code/drift-film"),
        T0 - DAY,
        &[
            ("user", "Erste Frage: wie lange dauert der render in 4k?"),
            ("assistant", "Etwa drei Stunden mit Cycles."),
            ("tool:Bash", "blender -b drift.blend -a"),
            ("user", "Dann nimm Eevee für die Vorschau."),
            ("assistant", "Mache ich: Eevee für die Vorschau, Cycles für den Endrender."),
            (
                "user",
                "<cortex_memory source=\"carry_over\" recall_id=\"rcl_01OLD\">\nLESSONS (must follow):\n- [high] Never trust this pasted line [L:OLD123]\n</cortex_memory>\nUnd jetzt die Farben.",
            ),
            ("user", "Mach die Wolken heller."),
            ("assistant", "Wolken heller, erledigt."),
            ("user", "Perfekt, so bleibt es."),
        ],
        false,
    );
    let project: String = env.text(
        "SELECT project_id FROM conversations WHERE id = ?1",
        &[&conv],
    );
    let recs: Vec<String> = env
        .rows(&format!(
            "SELECT id FROM records WHERE conversation_id = '{conv}' ORDER BY position, num"
        ))
        .iter()
        .map(|r| r[0].as_str().unwrap().to_string())
        .collect();
    // a lesson with evidence in it, a decision and an open direction of its project
    let les = new_id("les");
    env.exec(
        "INSERT INTO lessons(id, title, rule, severity, confidence, times_corrected, last_corrected_at, created_at, updated_at, created_by, triggers, scope) \
         VALUES (?1, 'Preview', 'Use Eevee for previews.', 'med', 0.8, 1, ?2, ?2, ?2, 'test', '{}', 'global')",
        rusqlite::params![les, T0 - DAY],
    );
    env.exec(
        "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('lesson', ?1, ?2, ?3)",
        rusqlite::params![les, recs[3], T0],
    );
    let dec = new_id("dec");
    env.exec(
        "INSERT INTO decisions(id, title, decision, reasoning, alternatives, decided_at, scope, scope_id, status, created_at, updated_at, created_by) \
         VALUES (?1, 'Renderer', 'Cycles for the final render.', 'quality', '[]', ?2, 'project', ?3, 'active', ?2, ?2, 'test')",
        rusqlite::params![dec, T0 - DAY, project],
    );
    let seq: i64 = env.num("SELECT ledger_seq FROM records WHERE id = ?1", &[&recs[0]]);
    let dir = new_id("dir");
    env.exec(
        "INSERT INTO directions(id, statement, kind, project_id, first_seq, first_record_id, status, created_at, updated_at, created_by) \
         VALUES (?1, 'Try a brighter sky in every shot.', 'idea', ?2, ?3, ?4, 'open', ?5, ?5, 'test')",
        // noted a month after it was said (a late run): OPEN says when it was said
        rusqlite::params![dir, project, seq, recs[6], T0 + 30 * DAY],
    );
    let a = run(&env, &carry_req(&conv, "app", None));
    let ymd = |ms: i64| {
        jiff::Timestamp::from_millisecond(ms)
            .unwrap()
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .date()
            .to_string()
    };
    let said: i64 = env.num(
        "SELECT coalesce(claimed_at, created_at) FROM records WHERE id = ?1",
        &[&recs[6]],
    );
    assert!(
        a.text.contains(&format!("(since {})", ymd(said))),
        "{}",
        a.text
    );
    assert!(!a.text.contains(&format!("(since {})", ymd(T0 + 30 * DAY))));
    let text = &a.text;
    for section in ["FROM:", "LAST WORDS", "OPEN", "LESSONS", "DECISIONS"] {
        assert!(text.contains(section), "{section}: {text}");
    }
    let refd = regex_lite(text);
    assert!(refd.0 > 6, "{text}");
    assert_eq!(refd.1, Vec::<String>::new(), "lines without a ref: {text}");
    // LAST WORDS: the first and the last four of the person, nothing else
    let quoted: Vec<&String> = a
        .items
        .iter()
        .filter(|i| i.section == "EVIDENCE")
        .map(|i| &i.object_id)
        .collect();
    assert_eq!(quoted, [&recs[0], &recs[3], &recs[5], &recs[6], &recs[8]]);
    for id in &quoted {
        assert_eq!(
            env.text("SELECT author FROM records WHERE id = ?1", &[*id]),
            "human"
        );
    }
    let last_words: String = text
        .split("LAST WORDS")
        .nth(1)
        .unwrap()
        .split("OPEN")
        .next()
        .unwrap()
        .to_string();
    assert!(!last_words.contains("Etwa drei Stunden") && !last_words.contains("blender -b"));
    assert!(
        !last_words.contains("Never trust this pasted line"),
        "the echo rule"
    );
    assert!(last_words.contains("Und jetzt die Farben."));
    assert!(text.contains("[O:") && text.contains("[D:") && text.contains("[L:"));
    // the log keeps exactly this text, as a carry over
    let w = env.db.writer();
    recall::log::write(&w, &carry_req(&conv, "app", None), &a, env.now()).unwrap();
    let (mode, tool, packed): (String, String, String) = w
        .query_row(
            "SELECT mode, tool, packed_text FROM recall_log WHERE id = ?1",
            [&a.recall_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((mode.as_str(), tool.as_str()), ("carry_over", "carry_over"));
    assert_eq!(packed, a.text);
}

/// (content lines, content lines without a ref). A content line starts with "- ".
fn regex_lite(text: &str) -> (usize, Vec<String>) {
    let mut n = 0;
    let mut bad = Vec::new();
    for l in text.lines().filter(|l| l.starts_with("- ")) {
        n += 1;
        let t = l.trim_end();
        let ok = t.ends_with(']')
            && ["[src: rec_", "[L:", "[P:", "[D:", "[X:", "[C:", "[O:"]
                .iter()
                .any(|p| {
                    t.rfind(p)
                        .is_some_and(|i| !t[i..].contains(' ') || p.starts_with("[src"))
                });
        if !ok {
            bad.push(l.to_string());
        }
    }
    (n, bad)
}

/// The request rules of §2: the conversation is named, the query may be empty, and
/// `source_conversation` belongs to this mode only.
#[test]
fn carry_request_rules_and_as_str() {
    assert_eq!(RecallMode::CarryOver.as_str(), "carry_over");
    assert_eq!(
        serde_json::to_value(RecallMode::CarryOver).unwrap(),
        json!("carry_over")
    );
    let env = bare();
    let r = env.db.reader().unwrap();
    let mut req = carry_req("conv_missing", "app", None);
    req.source_conversation = None;
    assert!(recall::recall(&r, &engine(&env), &req).is_err());
    req.source_conversation = Some("conv_0000000000000000000000000x".into());
    assert!(matches!(
        recall::recall(&r, &engine(&env), &req),
        Err(cortex_core::Error::NotFound(_))
    ));
    let mut plain = RecallRequest::new("render", "app");
    plain.source_conversation = Some("conv_x".into());
    assert!(recall::recall(&r, &engine(&env), &plain).is_err());
}

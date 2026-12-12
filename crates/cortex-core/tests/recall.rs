//! The recall engine and Ask (05 §18, §19) on invented conversations: the visibility mask, the
//! mandatory share, the packer's budget, the output grammar, logging and feedback, the cache, the
//! brief, time travel, the vector channel with a fake embedder, Ask without and with a (scripted)
//! model, and the "from another field" hook of spec 19 §4.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::cache::Caches;
use cortex_core::embed::{embed_pending, EmbedRun, FakeEmbedder};
use cortex_core::ids::new_id;
use cortex_core::ingest::chunk::{Cl100k, Tokens};
use cortex_core::llm::call::Llm;
use cortex_core::recall::ask::{self, AskModel, AskRequest};
use cortex_core::recall::{self, Destination, RecallMode, RecallRequest};
use lessons_common::*;
use rusqlite::params;
use serde_json::{json, Value};

const PROJECT_CWD: &str = "/Users/test/code/cortex-app";

fn records(env: &Env, conv: &str) -> Vec<String> {
    env.rows(&format!(
        "SELECT id FROM records WHERE conversation_id = '{conv}' ORDER BY position, num"
    ))
    .iter()
    .map(|r| r[0].as_str().unwrap().to_string())
    .collect()
}

fn engine<'a>(env: &Env, tok: &'a dyn Tokens, caches: Option<&'a Caches>) -> recall::Env<'a> {
    recall::Env {
        now_ms: env.now(),
        caches,
        embedder: None,
        tokens: tok,
    }
}

fn run(env: &Env, req: &RecallRequest) -> recall::RecallAnswer {
    let r = env.db.reader().unwrap();
    recall::recall(&r, &engine(env, &Words, None), req).unwrap()
}

fn req(query: &str, client: &str) -> RecallRequest {
    RecallRequest::new(query, client)
}

fn exec(env: &Env, sql: &str, p: &[&dyn rusqlite::ToSql]) {
    env.db.writer().execute(sql, p).unwrap();
}

fn lesson(env: &Env, rule: &str, severity: &str, triggers: &Value, never: &str) -> String {
    let id = new_id("les");
    exec(
        env,
        "INSERT INTO lessons(id, title, rule, never_when, severity, confidence, times_corrected, last_corrected_at, \
           created_at, updated_at, created_by, triggers, scope) \
         VALUES (?1, ?2, ?2, ?3, ?4, 0.8, 2, ?5, ?5, ?5, 'test', ?6, 'global')",
        &[&id, &rule, &never, &severity, &(T0 - DAY), &triggers.to_string()],
    );
    id
}

fn evidence(env: &Env, ty: &str, id: &str, record: &str) {
    exec(
        env,
        "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES (?1, ?2, ?3, ?4)",
        &[&ty, &id, &record, &T0],
    );
}

/// One conversation per kind of record the mask must hold back, each with the word `zebracorn`
/// and its own marker word.
struct Fixture {
    visible: String,
    sealed: String,
    hidden: String,
    not_mine: String,
    excluded: String,
    local_space: String,
    denied_space: String,
}

fn fixture(env: &Env) -> Fixture {
    let mut ids = Vec::new();
    for (i, marker) in [
        "visibleword",
        "sealedword",
        "hiddenword",
        "notmineword",
        "excludedword",
        "localword",
        "deniedword",
    ]
    .iter()
    .enumerate()
    {
        let conv = env.talk(
            &format!("c{i}"),
            None,
            T0 + i64::try_from(i).unwrap() * HOUR,
            &[
                (
                    "user",
                    Box::leak(
                        format!("the zebracorn plan needs a {marker} today").into_boxed_str(),
                    ),
                ),
                ("assistant", "Noted."),
            ],
            false,
        );
        ids.push((conv.clone(), records(env, &conv)[0].clone()));
    }
    let f = Fixture {
        visible: ids[0].1.clone(),
        sealed: ids[1].1.clone(),
        hidden: ids[2].1.clone(),
        not_mine: ids[3].1.clone(),
        excluded: ids[4].1.clone(),
        local_space: ids[5].1.clone(),
        denied_space: ids[6].1.clone(),
    };
    exec(
        env,
        "UPDATE records SET sealed_category = 'health' WHERE id = ?1",
        &[&f.sealed],
    );
    exec(
        env,
        "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE id = ?1",
        &[&f.hidden],
    );
    exec(
        env,
        "UPDATE conversations SET not_mine = 1, not_mine_at = ?2 WHERE id = ?1",
        &[&ids[3].0, &T0],
    );
    exec(
        env,
        "UPDATE records SET hidden = 1, hidden_reason = 'not_mine' WHERE conversation_id = ?1",
        &[&ids[3].0],
    );
    exec(
        env,
        "UPDATE records SET ai_excluded = 1 WHERE id = ?1",
        &[&f.excluded],
    );
    env.open_space(&ids[5].0, "Medical", "local_only");
    let work = env.open_space(&ids[6].0, "Work", "all");
    // claude-code is a known cloud agent that may read Unsorted but not "Work"
    let agent = new_id("agt");
    exec(
        env,
        "INSERT INTO agent_clients(id, slug, display_name, kind, locality, first_seen) VALUES (?1, 'claude-code', 'Claude Code', 'mcp', 'cloud', ?2)",
        &[&agent, &T0],
    );
    exec(
        env,
        "INSERT INTO agent_space_permissions(client_id, space_key, access) VALUES (?1, '', 'read')",
        &[&agent],
    );
    exec(
        env,
        "INSERT INTO agent_space_permissions(client_id, space_key, access) VALUES (?1, ?2, 'none')",
        &[&agent, &work],
    );
    f
}

fn ids_of(a: &recall::RecallAnswer) -> Vec<String> {
    a.items.iter().map(|i| i.object_id.clone()).collect()
}

#[test]
fn the_mask_never_returns_what_the_client_may_not_see() {
    let env = bare();
    let f = fixture(&env);
    // a cloud agent: only the visible record
    let a = run(&env, &req("zebracorn plan", "claude-code"));
    let got = ids_of(&a);
    assert!(got.contains(&f.visible), "{a:#?}");
    for (what, id) in [
        ("sealed", &f.sealed),
        ("hidden", &f.hidden),
        ("not mine", &f.not_mine),
        ("excluded", &f.excluded),
        ("local_only space", &f.local_space),
        ("space without rights", &f.denied_space),
    ] {
        assert!(!got.contains(id), "{what} record came back: {}", a.text);
    }
    for word in [
        "sealedword",
        "hiddenword",
        "notmineword",
        "excludedword",
        "localword",
        "deniedword",
    ] {
        assert!(!a.text.contains(word), "{word} in {}", a.text);
    }
    // the denied space is counted, never shown (07 §2.4)
    assert_eq!(
        a.hidden.as_ref().map(|h| h.reason.as_str()),
        Some("space_not_allowed")
    );
    assert!(a.hidden.as_ref().unwrap().count >= 1);
    // a local model sees the local_only space, still nothing sealed by the owner? health is a sealed
    // category but not the owner's: a local model may see it (06), the cloud never
    let mut local = req("zebracorn plan", "lmstudio");
    local.destination = Some(Destination::Local);
    let got = ids_of(&run(&env, &local));
    assert!(got.contains(&f.local_space) && got.contains(&f.sealed));
    assert!(!got.contains(&f.hidden) && !got.contains(&f.not_mine) && !got.contains(&f.excluded));
    // the person sees sealed and seal-only entries, never hidden or "Not mine" ones
    let got = ids_of(&run(&env, &req("zebracorn plan", "app")));
    for id in [
        &f.visible,
        &f.sealed,
        &f.excluded,
        &f.local_space,
        &f.denied_space,
    ] {
        assert!(got.contains(id), "{id} missing for the person");
    }
    assert!(!got.contains(&f.hidden) && !got.contains(&f.not_mine));
    // narrowing to one space never widens
    let mut narrow = req("zebracorn plan", "claude-code");
    narrow.spaces = Some(vec!["Work".into()]);
    assert!(ids_of(&run(&env, &narrow)).is_empty());
}

#[test]
fn derived_objects_follow_their_evidence() {
    let env = bare();
    let f = fixture(&env);
    let open = lesson(
        &env,
        "Ask before every zebracorn run.",
        "critical",
        &json!({}),
        "",
    );
    let sealed = lesson(
        &env,
        "Never mention the zebracorn diagnosis.",
        "critical",
        &json!({}),
        "",
    );
    evidence(&env, "lesson", &open, &f.visible);
    evidence(&env, "lesson", &sealed, &f.sealed);
    let dec = new_id("dec");
    exec(
        &env,
        "INSERT INTO decisions(id, title, decision, alternatives, decided_at, scope, created_at, updated_at, created_by) \
         VALUES (?1, 'Zebracorn storage', 'Keep zebracorn data local.', '[{\"name\":\"Cloud\"}]', ?2, 'global', ?2, ?2, 'test')",
        &[&dec, &T0],
    );
    evidence(&env, "decision", &dec, &f.hidden);
    let a = run(&env, &req("zebracorn plan with cloud", "claude-code"));
    let got = ids_of(&a);
    assert!(got.contains(&open));
    assert!(
        !got.contains(&sealed),
        "a lesson of a sealed record went to the cloud"
    );
    assert!(
        !got.contains(&dec),
        "a decision of a hidden record came back"
    );
    // the person sees the sealed one
    assert!(ids_of(&run(&env, &req("zebracorn plan", "app"))).contains(&sealed));
}

#[test]
fn the_mandatory_share_brings_what_applies() {
    let env = bare();
    let conv = env.talk(
        "render",
        None,
        T0,
        &[
            (
                "user",
                "please render the turntable at 4K with blender -b scene.blend",
            ),
            ("assistant", "Rendering now."),
        ],
        false,
    );
    let rec = records(&env, &conv)[0].clone();
    let critical = lesson(
        &env,
        "Always keep the record sealed.",
        "critical",
        &json!({}),
        "",
    );
    let command = lesson(
        &env,
        "Ask before long renders.",
        "high",
        &json!({"commands": ["blender -b"], "keywords": ["render"]}),
        "",
    );
    let keywords = lesson(
        &env,
        "Use pnpm, not npm.",
        "med",
        &json!({"keywords": ["pnpm", "install"]}),
        "",
    );
    let never = lesson(
        &env,
        "Render previews at half size.",
        "med",
        &json!({"keywords": ["render", "turntable"]}),
        "turntable final",
    );
    let unrelated = lesson(
        &env,
        "Write commit messages in English.",
        "low",
        &json!({"keywords": ["commit"]}),
        "",
    );
    for l in [&critical, &command, &keywords, &never, &unrelated] {
        evidence(&env, "lesson", l, &rec);
    }
    let pref = new_id("pref");
    exec(
        &env,
        "INSERT INTO preferences(id, statement, scope, strength, confidence, created_at, updated_at, created_by) \
         VALUES (?1, 'Answers in German.', 'global', 0.8, 0.9, ?2, ?2, 'test')",
        &[&pref, &T0],
    );
    let weak = new_id("pref");
    exec(
        &env,
        "INSERT INTO preferences(id, statement, scope, strength, confidence, created_at, updated_at, created_by) \
         VALUES (?1, 'Likes dark themes.', 'global', 0.3, 0.9, ?2, ?2, 'test')",
        &[&weak, &T0],
    );
    let dec = new_id("dec");
    exec(
        &env,
        "INSERT INTO decisions(id, title, decision, reasoning, alternatives, decided_at, scope, created_at, updated_at, created_by) \
         VALUES (?1, 'Render engine', 'Use Cycles.', 'quality', '[{\"name\":\"Eevee\",\"why_not\":\"noise\"}]', ?2, 'global', ?2, ?2, 'test')",
        &[&dec, &T0],
    );
    let dead = new_id("dead");
    exec(
        &env,
        "INSERT INTO dead_ends(id, statement, reason, first_seq, created_at, updated_at, created_by) \
         VALUES (?1, 'Rendering the turntable in Eevee', 'it ran out of memory', 1, ?2, ?2, 'test')",
        &[&dead, &T0],
    );
    let a = run(
        &env,
        &req(
            "render the turntable final in eevee with blender -b",
            "claude-code",
        ),
    );
    let got = ids_of(&a);
    assert!(got.contains(&critical), "critical lessons always come");
    assert!(
        got.contains(&command),
        "a command trigger brings its lesson"
    );
    assert!(!got.contains(&keywords), "no keyword of it in the query");
    assert!(!got.contains(&never), "never_when matched");
    assert!(!got.contains(&unrelated));
    assert!(
        got.contains(&pref) && !got.contains(&weak),
        "strong global preferences only"
    );
    assert!(
        got.contains(&dec),
        "a named alternative brings its decision"
    );
    assert!(got.contains(&dead), "a similar dead end comes");
    // critical first, then by rank
    assert_eq!(a.lessons[0].id, critical);
    assert!(a.text.contains("LESSONS (must follow):\n- [critical] Always keep the record sealed. (corrected 2\u{d7}, last "));
    assert!(a
        .text
        .contains("DECISIONS (do not reopen unless asked):\n- "));
    assert!(a
        .text
        .contains("Render engine: Use Cycles. (why: quality; rejected: Eevee) [D:"));
    assert!(a.text.contains("DEAD ENDS (already tried, do not suggest again):\n- Rendering the turntable in Eevee \u{2192} it ran out of memory ("));
    // lessons only: no decisions, no context
    let mut lo = req("render with blender -b", "claude-code");
    lo.mode = RecallMode::LessonsOnly;
    let a = run(&env, &lo);
    assert!(a.decisions.is_empty() && a.context.is_empty() && a.dead_ends.is_empty());
    assert!(ids_of(&a).contains(&command));
}

#[test]
fn the_packer_keeps_the_budget_and_never_drops_a_critical_lesson() {
    let env = bare();
    let tok = Cl100k::new().unwrap();
    for i in 0..30 {
        env.talk(
            &format!("long{i}"),
            None,
            T0 + i * HOUR,
            &[(
                "user",
                Box::leak(
                    format!(
                        "The migration of the archive server number {i} failed again. We tried the backup tool first. \
                         Then the archive index was rebuilt from scratch. It took the whole night and the archive \
                         was still slow. Next time we move the archive server before the backup window. {}",
                        "More notes about the archive server and its disks follow here. ".repeat(6)
                    )
                    .into_boxed_str(),
                ),
            )],
            false,
        );
    }
    let r = env.db.reader().unwrap();
    for budget in [300u32, 800, 2_000] {
        let mut q = req("archive server migration", "claude-code");
        q.budget_tokens = budget;
        let a = recall::recall(&r, &engine(&env, &tok, None), &q).unwrap();
        let limit = (f64::from(budget) * 0.92).floor() as usize;
        assert!(
            tok.count(&a.text) <= limit,
            "{} tokens for budget {budget}",
            tok.count(&a.text)
        );
        assert_eq!(a.tokens as usize, tok.count(&a.text));
        assert!(!a.context.is_empty(), "budget {budget}");
        assert!(
            a.degraded.contains(&"rerank".to_string())
                && a.degraded.contains(&"vector".to_string())
        );
        // excerpts end at sentence borders or with an ellipsis, never inside a word
        for c in &a.context {
            let t = c.text.trim_end_matches(" \u{2026}");
            assert!(
                t.ends_with('.')
                    || t.ends_with('!')
                    || t.ends_with('?')
                    || c.text.ends_with('\u{2026}'),
                "{t}"
            );
        }
    }
    let mut small = req("archive", "claude-code");
    small.budget_tokens = 299;
    assert!(
        recall::recall(&r, &engine(&env, &tok, None), &small).is_err(),
        "budget_too_small"
    );
    drop(r);
    // critical lessons larger than the budget: all of them, no context, degraded
    let long = "Never touch the archive server during the backup window. ".repeat(8);
    let ids: Vec<String> = (0..6)
        .map(|_| lesson(&env, &long, "critical", &json!({}), ""))
        .collect();
    let r = env.db.reader().unwrap();
    let mut q = req("archive server", "claude-code");
    q.budget_tokens = 300;
    let a = recall::recall(&r, &engine(&env, &tok, None), &q).unwrap();
    for id in &ids {
        assert!(ids_of(&a).contains(id));
    }
    assert!(a.context.is_empty());
    assert!(a
        .degraded
        .contains(&"budget_exceeded_for_critical".to_string()));
}

#[test]
fn the_text_follows_the_grammar_of_18_9() {
    let env = bare();
    let conv = env.talk(
        "db",
        Some(PROJECT_CWD),
        T0,
        &[
            (
                "user",
                "wir bleiben bei sqlite + sqlcipher, postgres ist overkill für eine lokale app",
            ),
            ("assistant", "Okay, SQLite mit SQLCipher."),
        ],
        false,
    );
    let rec = records(&env, &conv)[0].clone();
    assert_eq!(
        env.num(
            "SELECT count(*) FROM records WHERE id = ?1 AND claimed_at IS NOT NULL",
            &[&rec]
        ),
        1
    );
    let mut q = req("sqlite sqlcipher postgres", "claude-code");
    q.project_hint = Some(format!("{PROJECT_CWD}/src"));
    let a = run(&env, &q);
    let re = regex::Regex::new(
        r#"^<cortex_memory project="[^"]+" generated="\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d[+-]\d\d:\d\d" recall_id="rcl_[0-9A-Z]{26}" as_of="\d{4}-\d\d-\d\d">\n"#,
    )
    .unwrap();
    assert!(re.is_match(&a.text), "{}", a.text);
    assert!(a.text.ends_with("\n</cortex_memory>"));
    assert_eq!(
        a.project.as_deref(),
        Some("cortex-app"),
        "the project from the path hint"
    );
    // empty sections are left out entirely
    assert!(
        !a.text.contains("LESSONS")
            && !a.text.contains("PREFERENCES")
            && !a.text.contains("DEAD ENDS")
    );
    let line = a.text.lines().find(|l| l.contains("sqlcipher")).unwrap();
    let suffix = format!("  [src: rec_{} (claimed ", &rec[rec.len() - 6..]);
    assert!(line.starts_with("- ") && line.contains(&suffix), "{line}");
    // the JSON of §18.9
    let v = recall::to_json(&a);
    for k in [
        "recall_id",
        "project",
        "as_of",
        "tokens",
        "latency_ms",
        "degraded",
        "lessons",
        "preferences",
        "decisions",
        "dead_ends",
        "context",
        "text",
    ] {
        assert!(v.get(k).is_some(), "{k}");
    }
    assert_eq!(v["context"][0]["type"], "record");
}

#[test]
fn the_log_counts_triggers_and_feedback_moves_strength() {
    let env = bare();
    let conv = env.talk(
        "x",
        None,
        T0,
        &[("user", "deploy the staging server with kubectl apply")],
        false,
    );
    let rec = records(&env, &conv)[0].clone();
    let l = lesson(
        &env,
        "Check the context before kubectl apply.",
        "high",
        &json!({"commands": ["kubectl apply"]}),
        "",
    );
    evidence(&env, "lesson", &l, &rec);
    let mut q = req("kubectl apply to staging", "claude-code");
    q.session_id = Some("sess-1".into());
    q.channel = "hook".into();
    q.tool = "hook:UserPromptSubmit".into();
    let a = recall::recall_and_log(&env.db, &engine(&env, &Words, None), &q).unwrap();
    assert_eq!(
        env.num(
            "SELECT count(*) FROM recall_log WHERE id = ?1",
            &[&a.recall_id]
        ),
        1
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM recall_items WHERE recall_id = ?1",
            &[&a.recall_id]
        ),
        i64::try_from(a.items.len()).unwrap()
    );
    let logged = env.rows(&format!(
        "SELECT channel, tool, session_id, mode, task, packed_text, cache_hit FROM recall_log WHERE id = '{}'",
        a.recall_id
    ));
    assert_eq!(logged[0][0], "hook");
    assert_eq!(logged[0][2], "sess-1");
    assert_eq!(logged[0][3], "full");
    assert_eq!(logged[0][4], "ops");
    assert_eq!(logged[0][5], a.text.as_str());
    assert_eq!(
        env.num("SELECT times_triggered FROM lessons WHERE id = ?1", &[&l]),
        1
    );
    // the same session counts once
    let b = recall::recall_and_log(&env.db, &engine(&env, &Words, None), &q).unwrap();
    assert_ne!(a.recall_id, b.recall_id);
    assert_eq!(
        env.num("SELECT times_triggered FROM lessons WHERE id = ?1", &[&l]),
        1
    );
    assert_eq!(
        env.num(
            "SELECT recalls_total FROM memory_strength WHERE object_id = ?1",
            &[&l]
        ),
        2
    );
    // feedback: helpful raises the strength once, a second feedback overwrites only the flag
    let w = env.db.writer();
    let fb = recall::log::feedback(
        &w,
        &a.recall_id,
        true,
        &[],
        &[],
        Some("claude-code"),
        env.now(),
    )
    .unwrap();
    let ch = fb.strength_changes.iter().find(|c| c.id == l).unwrap();
    assert!(
        (ch.from - 0.6).abs() < 1e-9 && (ch.to - 0.7).abs() < 1e-9,
        "{ch:?}"
    );
    let again = recall::log::feedback(
        &w,
        &a.recall_id,
        false,
        &[],
        std::slice::from_ref(&l),
        None,
        env.now(),
    )
    .unwrap();
    assert!(again.strength_changes.is_empty());
    assert_eq!(again.violated, vec![l.clone()]);
    drop(w);
    assert_eq!(
        env.num(
            "SELECT helpful FROM recall_log WHERE id = ?1",
            &[&a.recall_id]
        ),
        0
    );
    assert_eq!(
        env.num("SELECT times_violated FROM lessons WHERE id = ?1", &[&l]),
        1
    );
    let w = env.db.writer();
    assert!(
        recall::log::feedback(&w, &a.recall_id, true, &[], &[], Some("cursor"), env.now()).is_err()
    );
    assert!(recall::log::feedback(&w, "rcl_NOPE", true, &[], &[], None, env.now()).is_err());
}

#[test]
fn a_repeated_query_comes_from_the_cache_until_the_memory_changes() {
    let env = bare();
    env.talk(
        "x",
        None,
        T0,
        &[("user", "the lighthouse renovation budget is tight")],
        false,
    );
    let caches = Caches::default();
    let r = env.db.reader().unwrap();
    let e = engine(&env, &Words, Some(&caches));
    let q = req("lighthouse renovation", "claude-code");
    let a = recall::recall(&r, &e, &q).unwrap();
    let b = recall::recall(&r, &e, &q).unwrap();
    assert!(!a.cache_hit && b.cache_hit);
    assert_ne!(a.recall_id, b.recall_id);
    assert!(b.text.contains(&b.recall_id) && !b.text.contains(&a.recall_id));
    assert!(
        caches.memory.stats().used_bytes > 0
            && caches.memory.stats().used_bytes <= 20 * 1024 * 1024
    );
    drop(r);
    lesson(
        &env,
        "Keep the lighthouse budget in the shared sheet.",
        "critical",
        &json!({}),
        "",
    );
    let r = env.db.reader().unwrap();
    let c = recall::recall(&r, &e, &q).unwrap();
    assert!(!c.cache_hit, "a new lesson changes the memory version");
    assert_eq!(c.lessons.len(), 1);
    // memory pressure empties it
    assert!(caches.clear() > 0);
    assert_eq!(caches.memory.stats().used_bytes, 0);
    assert_eq!(caches.results.stats().used_bytes, 0);
}

#[test]
fn the_brief_and_time_travel() {
    let env = bare();
    let conv = env.talk(
        "p",
        Some(PROJECT_CWD),
        T0,
        &[(
            "user",
            "phase one of the seal is built, the verifier crate exists",
        )],
        false,
    );
    let rec = records(&env, &conv)[0].clone();
    let project: String = env.rows("SELECT id FROM projects")[0][0]
        .as_str()
        .unwrap()
        .to_string();
    let note = new_id("note");
    exec(
        &env,
        "INSERT INTO notes(id, title, slug, body_md, project_id, origin, created_at, updated_at, created_by) \
         VALUES (?1, 'CORTEX app', 'cortex-app', '# CORTEX app', ?2, 'generated', ?3, ?3, 'test')",
        &[&note, &project, &T0],
    );
    for (i, (section, text)) in [
        ("WHERE IT STANDS", "Phase 1 is being built."),
        ("OPEN", "Who signs the release?"),
    ]
    .iter()
    .enumerate()
    {
        let st = format!("st_{i}");
        exec(
            &env,
            "INSERT INTO note_statements(id, note_id, section, ord, text, created_rev, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
            &[&st, &note, section, &i64::try_from(i).unwrap(), text, &T0],
        );
        exec(
            &env,
            "INSERT INTO note_statement_evidence(statement_id, ord, record_id, quote_start, quote_end) VALUES (?1, 0, ?2, 0, 9)",
            &[&st, &rec],
        );
    }
    let mut b = RecallRequest::new("", "claude-code");
    b.mode = RecallMode::Brief;
    b.budget_tokens = recall::BRIEF_BUDGET;
    b.project_hint = Some(PROJECT_CWD.into());
    let a = run(&env, &b);
    assert!(
        a.text.contains("- Phase 1 is being built.  [src: rec_"),
        "{}",
        a.text
    );
    assert!(a.text.contains("- Who signs the release?"));
    assert_eq!(
        a.text.matches("Phase 1 is being built.").count(),
        1,
        "{}",
        a.text
    );
    // time travel: what CORTEX did not know yet does not come back
    let sealed_at = env.num("SELECT sealed_at FROM records WHERE id = ?1", &[&rec]);
    let mut q = req("verifier crate", "app");
    q.as_of = Some(sealed_at - 1);
    assert!(!ids_of(&run(&env, &q)).contains(&rec));
    q.as_of = Some(sealed_at);
    assert!(ids_of(&run(&env, &q)).contains(&rec));
}

#[test]
fn the_vector_channel_runs_with_a_local_embedder() {
    let env = bare();
    env.talk(
        "v",
        None,
        T0,
        &[
            (
                "user",
                "the orchard irrigation schedule changes every spring",
            ),
            ("assistant", "Understood."),
        ],
        false,
    );
    {
        let w = env.db.writer();
        cortex_core::chunks::chunk_pending(&w, &Words, 1_000).unwrap();
    }
    let fake = FakeEmbedder::new("fake-e5", 384);
    embed_pending(&env.db, &env.clock, &EmbedRun::new(Some(&fake), &Words)).unwrap();
    let r = env.db.reader().unwrap();
    let mut e = engine(&env, &Words, None);
    e.embedder = Some(&fake);
    let a = recall::recall(&r, &e, &req("orchard irrigation schedule", "claude-code")).unwrap();
    assert!(
        !a.degraded.contains(&"vector".to_string()),
        "{:?}",
        a.degraded
    );
    assert!(!a.context.is_empty());
    // a remote embedder never gets the query
    let remote = FakeEmbedder::new("fake-e5", 384).remote();
    e.embedder = Some(&remote);
    let a = recall::recall(&r, &e, &req("orchard irrigation", "claude-code")).unwrap();
    assert!(a.degraded.contains(&"vector".to_string()));
}

#[test]
fn ask_without_a_model_answers_from_the_evidence() {
    let env = bare();
    env.talk(
        "db",
        None,
        T0,
        &[
            (
                "user",
                "we stay with sqlite and sqlcipher, postgres is overkill for a local app",
            ),
            ("assistant", "Okay, SQLite with SQLCipher it is."),
        ],
        false,
    );
    let r = env.db.reader().unwrap();
    let e = engine(&env, &Words, None);
    let res = ask::ask(
        &r,
        &e,
        &AskRequest {
            question: "why did we pick sqlcipher over postgres?".into(),
            ..AskRequest::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(res.answer.mode, "extractive");
    assert!(res.answer.found);
    assert!(
        res.answer
            .answer
            .starts_with("Closest passages in your record:"),
        "{}",
        res.answer.answer
    );
    assert!(res.answer.answer.contains("[1]"));
    assert!(!res.answer.citations.is_empty());
    assert_eq!(res.request.tool, "ask");
    // nothing about it: the abstention template, in the question's language
    let res = ask::ask(
        &r,
        &e,
        &AskRequest {
            question: "Wie heisst der Hund meiner Schwester?".into(),
            ..AskRequest::default()
        },
        None,
    )
    .unwrap();
    assert!(!res.answer.found);
    assert!(
        res.answer
            .answer
            .starts_with("Dazu finde ich in deiner Akte nichts."),
        "{}",
        res.answer.answer
    );
    // first mention and counts
    let conv = env.talk(
        "t2",
        None,
        T0 + 10 * DAY,
        &[("user", "tauri is our desktop shell now")],
        false,
    );
    let later = records(&env, &conv)[0].clone();
    drop(r);
    let ent = new_id("ent");
    exec(
        &env,
        "INSERT INTO entities(id, type, name, name_norm, hub_score, created_by, created_at, updated_at) \
         VALUES (?1, 'product', 'Tauri', 'tauri', 0.5, 'test', ?2, ?2)",
        &[&ent, &T0],
    );
    exec(
        &env,
        "INSERT INTO entity_mentions(entity_id, record_id, start_char, end_char, created_at) VALUES (?1, ?2, 0, 5, ?3)",
        &[&ent, &later, &T0],
    );
    let r = env.db.reader().unwrap();
    let e = engine(&env, &Words, None);
    let res = ask::ask(
        &r,
        &e,
        &AskRequest {
            question: "how often did I mention Tauri?".into(),
            ..AskRequest::default()
        },
        None,
    )
    .unwrap();
    assert!(
        res.answer
            .answer
            .starts_with("You mentioned *Tauri* in 1 entry across 1 conversation."),
        "{}",
        res.answer.answer
    );
    let res = ask::ask(
        &r,
        &e,
        &AskRequest {
            question: "when did I first mention tauri desktop shell?".into(),
            ..AskRequest::default()
        },
        None,
    )
    .unwrap();
    assert!(
        res.answer.answer.starts_with("First mention: "),
        "{}",
        res.answer.answer
    );
}

/// The answer to "when did I first write about X" (05 §19.5, phase-4 rework): the person's own oldest
/// words, never an assistant line that came earlier; sources in date order; a short sentence with
/// chips instead of the passages; and the same question answers the same way every time — with or
/// without vectors, never "I couldn't find this" above entries that hold its words.
#[test]
fn ask_first_mention_is_the_persons_own_in_date_order_and_one_answer_per_question() {
    let env = bare();
    // the assistant raises it first, the person writes about it two and five days later
    env.talk(
        "a",
        None,
        T0,
        &[
            ("user", "what should we do about the slow builds"),
            (
                "assistant",
                "You could put a merge queue in front of main so every pull request is tested against the latest main before it lands.",
            ),
        ],
        false,
    );
    let mine = env.talk(
        "b",
        None,
        T0 + 2 * DAY,
        &[(
            "user",
            "I set up the merge queue for the app repo today, two runners for now.",
        )],
        false,
    );
    env.talk(
        "c",
        None,
        T0 + 5 * DAY,
        &[(
            "user",
            "The merge queue keeps main green. Batching four pull requests at a time works.",
        )],
        false,
    );
    env.talk(
        "d",
        None,
        T0 + 6 * DAY,
        &[(
            "user",
            "Lunch with Maya, she starts at the bakery next week.",
        )],
        false,
    );
    {
        let w = env.db.writer();
        cortex_core::chunks::chunk_pending(&w, &Words, 1_000).unwrap();
    }
    let first_own = records(&env, &mine)[0].clone();
    let q = "When did I first write about the merge queue?";
    let r = env.db.reader().unwrap();
    let e = engine(&env, &Words, None);
    let ask_it = |e: &recall::Env<'_>| {
        ask::ask(
            &r,
            e,
            &AskRequest {
                question: q.into(),
                ..AskRequest::default()
            },
            None,
        )
        .unwrap()
        .answer
    };
    let a = ask_it(&e);
    assert!(a.found, "{}", a.answer);
    assert!(
        a.answer.starts_with("First mention: ") && a.answer.contains("in your own words [1]."),
        "{}",
        a.answer
    );
    let d0 = a.citations[0].date.clone().unwrap();
    let dd: u32 = d0[8..10].parse().unwrap();
    assert!(
        a.answer.starts_with(&format!("First mention: {dd} ")),
        "{} vs {d0}",
        a.answer
    );
    assert_eq!(
        a.citations[0].id, first_own,
        "the person's own first words lead"
    );
    assert_eq!(a.citations[0].speaker.as_deref(), Some("user"));
    // sources numbered 1.. in the order they are listed; after the person's own, by date
    for (i, c) in a.citations.iter().enumerate() {
        assert_eq!(c.n, i + 1);
    }
    let own: Vec<&str> = a
        .citations
        .iter()
        .filter(|c| c.speaker.as_deref() == Some("user"))
        .filter_map(|c| c.date.as_deref())
        .collect();
    let mut sorted = own.clone();
    sorted.sort_unstable();
    assert_eq!(own, sorted, "the person's mentions in date order");
    // a short answer: no passage words in it, only chips; the excerpts are the citations' quotes
    assert!(a.answer.lines().count() <= 2, "{}", a.answer);
    assert!(!a.answer.contains("runners"), "{}", a.answer);
    assert!(a.citations.iter().all(|c| c.quote.chars().count() <= 245));
    // the same question, again and with a local embedder: the same answer
    assert_eq!(ask_it(&e).answer, a.answer);
    // through the service's results cache: the second ask is a cache hit without a ranking, and
    // still the same answer (the critic's "First mention" here, "I couldn't find this" there)
    let caches = Caches::default();
    let ec = engine(&env, &Words, Some(&caches));
    for question in [q, "merge queue", "merge queue last spring"] {
        let ask_c = || {
            ask::ask(
                &r,
                &ec,
                &AskRequest {
                    question: question.into(),
                    ..AskRequest::default()
                },
                None,
            )
            .unwrap()
            .answer
        };
        let one = ask_c();
        let two = ask_c();
        assert!(
            one.found && two.found,
            "{question}: {} / {}",
            one.answer,
            two.answer
        );
        assert_eq!(one.answer, two.answer, "{question}");
    }
    let fake = FakeEmbedder::new("fake-e5", 384);
    embed_pending(&env.db, &env.clock, &EmbedRun::new(Some(&fake), &Words)).unwrap();
    let mut ev = engine(&env, &Words, None);
    ev.embedder = Some(&fake);
    let b = ask_it(&ev);
    assert!(b.found, "{}", b.answer);
    assert!(b.answer.starts_with("First mention: "), "{}", b.answer);
    assert_eq!(b.citations[0].id, first_own);
    // a plain question about it: found, never "I couldn't find this" with matching entries below
    for question in [
        "merge queue",
        "what did I write about the merge queue last spring",
        "Show me everything about my merge queue",
    ] {
        let a = ask::ask(
            &r,
            &ev,
            &AskRequest {
                question: question.into(),
                ..AskRequest::default()
            },
            None,
        )
        .unwrap()
        .answer;
        assert!(a.found, "{question}: {}", a.answer);
        assert!(
            !a.answer.contains("couldn't find"),
            "{question}: {}",
            a.answer
        );
        assert!(
            a.answer.starts_with("Closest passages in your record: [1]"),
            "{question}: {}",
            a.answer
        );
    }
    // nothing about it: the abstention with chips, and its closest entries do not hold the words
    let a = ask::ask(
        &r,
        &e,
        &AskRequest {
            question: "When did I first write about the greenhouse heater?".into(),
            ..AskRequest::default()
        },
        None,
    )
    .unwrap()
    .answer;
    assert!(!a.found, "{}", a.answer);
    assert!(a.answer.starts_with("I couldn't find this in your record."));
    assert!(a
        .citations
        .iter()
        .all(|c| !c.quote.to_lowercase().contains("greenhouse")));
}

#[test]
fn excerpts_keep_the_topic_in_view() {
    let topic = vec!["merge".to_string(), "queue".to_string()];
    let text = "First a long introduction that has nothing to do with it. Then more filler. \
                We put a merge queue in front of main. It batches four pull requests. And then a long tail.";
    let e = ask::excerpt(text, &topic, 240);
    assert!(e.starts_with("\u{2026} We put a merge queue"), "{e}");
    assert!(e.contains("batches four"), "{e}");
    let long = format!(
        "{} merge queue {}",
        "word ".repeat(200),
        "tail ".repeat(200)
    );
    let e = ask::excerpt(&long, &topic, 120);
    assert!(e.contains("merge queue"), "{e}");
    assert!(e.chars().count() <= 122, "{}", e.chars().count());
}

#[test]
fn ask_with_a_scripted_model_cites_and_repairs() {
    let env = bare();
    let conv = env.talk(
        "db",
        None,
        T0,
        &[(
            "user",
            "we stay with sqlite and sqlcipher, postgres is overkill for a local app",
        )],
        false,
    );
    env.open_space(&conv, "Work", "all");
    let (provider, _account) = env.api();
    // first answer: too few citations → one repair; second answer cites the item
    provider.push_text(
        &json!({"answer": "You chose SQLite with SQLCipher because Postgres felt like too much for a local app here. It was a long discussion with many details about everything."}).to_string(),
        100,
        20,
    );
    provider.push_text(
        &json!({"answer": "You chose SQLite with SQLCipher because Postgres is overkill for a local app [1]. A wrong marker [7]."}).to_string(),
        100,
        20,
    );
    let w = env.db.writer();
    let llm = Llm {
        conn: &w,
        clock: &env.clock,
        tok: &Words,
        sleeper: &env.naps,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    };
    let route = cortex_core::llm::Route {
        provider: &provider,
        escalate: None,
        local_available: false,
    };
    let e = engine(&env, &Words, None);
    let res = ask::ask(
        &w,
        &e,
        &AskRequest {
            question: "why sqlcipher and not postgres?".into(),
            ..AskRequest::default()
        },
        Some(AskModel { llm: &llm, route }),
    )
    .unwrap();
    assert_eq!(res.answer.mode, "generative", "{:?}", res.answer.refused);
    assert_eq!(provider.calls(), 2, "one repair");
    assert!(res.answer.answer.contains("[1]."));
    assert_eq!(res.answer.removed_markers, 1);
    assert_eq!(res.answer.citations.len(), 1);
    assert_eq!(res.answer.citations[0].kind, "record");
    assert!(res.answer.found);
    // the material went to a cloud model as the destination says: the prompt is ask.v2
    let seen = provider.seen_text();
    assert!(seen.contains("You are the user's own memory assistant inside CORTEX."));
    assert!(seen.contains("Do not use general world knowledge."));
    assert_eq!(res.request.destination, Some(Destination::Remote));
}

#[test]
fn entries_from_another_field_are_marked_at_most_twice() {
    let env = bare();
    for (i, text) in [
        "glacier melt measurements in the alps show a fast retreat",
        "glacier melt data for the alps came from the survey",
        "glacier melt in the alps inspired the ice texture of the game level",
        "glacier melt in the alps became a melody in the new song",
        "glacier melt alps poster for the gallery show",
    ]
    .iter()
    .enumerate()
    {
        env.talk(
            &format!("g{i}"),
            None,
            T0 + i64::try_from(i).unwrap() * HOUR,
            &[("user", text)],
            false,
        );
    }
    let recs: Vec<String> = env
        .rows("SELECT id FROM records ORDER BY num")
        .iter()
        .map(|r| r[0].as_str().unwrap().to_string())
        .collect();
    // nothing marked while record_fields is empty
    let a = run(&env, &req("glacier melt alps", "app"));
    assert!(a.context.iter().all(|c| c.other_field.is_none()));
    let w = env.db.writer();
    // this test's own four fields instead of the seeded taxonomy (V0036)
    w.execute("DELETE FROM fields", []).unwrap();
    for (id, name) in [
        (1, "Climate science"),
        (2, "Game design"),
        (3, "Music"),
        (4, "Visual art"),
    ] {
        w.execute(
            "INSERT INTO fields(id, name) VALUES (?1, ?2)",
            params![id, name],
        )
        .unwrap();
    }
    for (i, f) in [1, 1, 2, 3, 4].iter().enumerate() {
        w.execute(
            "INSERT INTO record_fields(record_id, field_id, weight) VALUES (?1, ?2, 1.0)",
            params![recs[i], f],
        )
        .unwrap();
    }
    drop(w);
    let a = run(&env, &req("glacier melt alps", "app"));
    let marked: Vec<&recall::ContextOut> = a
        .context
        .iter()
        .filter(|c| c.other_field.is_some())
        .collect();
    assert!(!marked.is_empty() && marked.len() <= 2, "{:#?}", a.context);
    assert!(marked
        .iter()
        .all(|c| c.other_field.as_deref() != Some("Climate science")));
    assert!(a.text.contains("(from another field: "));
}

/// Critic round 2: an opened block gave the same sentence twelve times among its 30 passages. A
/// passage whose words are those of one already packed is handed over once; its line says how often
/// it came up, and the delivered items hold it once.
#[test]
fn near_duplicate_passages_are_packed_once() {
    let env = bare();
    let same = "Write the merge queue part now. I'll review the merge queue tonight.";
    for d in 0..12 {
        env.talk(
            &format!("mq{d}"),
            None,
            T0 + d * DAY,
            &[("user", same), ("assistant", "Okay, on it.")],
            false,
        );
    }
    env.talk(
        "mq-other",
        None,
        T0 + 20 * DAY,
        &[
            (
                "user",
                "How should I structure the merge queue so that a flaky test does not block main?",
            ),
            ("assistant", "Retry once, then quarantine."),
        ],
        false,
    );
    let a = run(&env, &req("merge queue", "claude-code"));
    let block = &a.text;
    assert_eq!(
        block.matches("Write the merge queue part now").count(),
        1,
        "{block}"
    );
    assert!(block.contains("(said 11 more times)"), "{block}");
    assert!(block.contains("flaky test"), "{block}");
    let same_items = a
        .context
        .iter()
        .filter(|c| c.text.contains("Write the merge queue part now"))
        .count();
    assert_eq!(same_items, 1);
}

/// §18.2 step 5 and §18.7: a project's decisions come with a read of that project. The project of
/// an earlier read carries over only inside a conversation (an agent's session); a question outside
/// any (Your AI in the app) that names nothing of the record gets no decisions (critic round 3: the
/// same two decisions on "what is the capital of Mongolia").
#[test]
fn a_project_carries_over_only_inside_a_conversation() {
    let env = bare();
    let prj = new_id("prj");
    exec(
        &env,
        "INSERT INTO projects(id, name, slug, path, created_by, created_at) VALUES (?1, 'Unifolio', 'unifolio', ?2, 'user', ?3)",
        &[&prj, &PROJECT_CWD, &T0],
    );
    let dec = new_id("dec");
    exec(
        &env,
        "INSERT INTO decisions(id, title, decision, reasoning, alternatives, decided_at, scope, scope_id, created_at, updated_at, created_by) \
         VALUES (?1, 'Pricing', 'Charge per seat, not per project.', 'simple', '[]', ?2, 'project', ?3, ?2, ?2, 'test')",
        &[&dec, &T0, &prj],
    );
    let logged = |r: &RecallRequest| {
        let a = run(&env, r);
        recall::log::write(&env.db.writer(), r, &a, env.now()).unwrap();
        a
    };
    // a read in the project, by the app and by an agent's session
    let mut first = req("the pricing of unifolio", "app");
    first.project_hint = Some("Unifolio".into());
    assert!(
        ids_of(&logged(&first)).contains(&dec),
        "a read of the project brings its decisions"
    );
    let mut agent = req("the pricing of unifolio", "claude-code");
    agent.project_hint = Some(PROJECT_CWD.into());
    agent.session_id = Some("S1".into());
    logged(&agent);
    // the next question in the app names nothing of the record: no project, no decisions
    let off = logged(&req("what is the capital of Mongolia", "app"));
    assert!(
        off.decisions.is_empty(),
        "no decision for a question outside the record"
    );
    assert!(!off.text.contains("DECISIONS"));
    // the agent's next prompt in the same session keeps its project
    let mut next = req("what should I do next", "claude-code");
    next.session_id = Some("S1".into());
    assert!(
        ids_of(&run(&env, &next)).contains(&dec),
        "inside a session the project carries over"
    );
}

/// Phase 7 (agent B's finding in the acceptance run): a No-AI answer whose first source is the
/// right one must not open with "I couldn't find this in your record". The question names a slot
/// ("which package manager") that the answer fills with a word the question does not hold
/// ("pnpm"), and a project name the person did not repeat in that line.
#[test]
fn a_no_ai_answer_does_not_disown_its_right_first_source() {
    let env = bare();
    env.talk(
        "garden",
        None,
        T0,
        &[
            (
                "user",
                "Set up the garden planner: a list of beds, what grows in each, and when to water.",
            ),
            (
                "assistant",
                "I created beds.ts with three beds and a watering table. I will install the date library with npm install date-fns.",
            ),
            (
                "user",
                "No, not npm! In this repo we always use pnpm to install packages. Remember this.",
            ),
            (
                "assistant",
                "Understood. I removed package-lock.json and ran pnpm add date-fns instead.",
            ),
            (
                "user",
                "Good. The tomatoes in bed 2 need water every morning before 9.",
            ),
            (
                "assistant",
                "Added: bed 2, tomatoes, water daily before 09:00. The planner shows it in the morning list.",
            ),
        ],
        false,
    );
    {
        let w = env.db.writer();
        cortex_core::chunks::chunk_pending(&w, &Words, 1_000).unwrap();
    }
    let r = env.db.reader().unwrap();
    let e = engine(&env, &Words, None);
    let ask_it = |question: &str| {
        ask::ask(
            &r,
            &e,
            &AskRequest {
                question: question.into(),
                ..AskRequest::default()
            },
            None,
        )
        .unwrap()
        .answer
    };
    let a = ask_it("Which package manager do we use to install packages in the garden planner?");
    assert!(
        a.citations
            .first()
            .is_some_and(|c| c.quote.contains("pnpm")),
        "{a:?}"
    );
    assert!(a.found, "{}", a.answer);
    assert!(!a.answer.contains("couldn't find"), "{}", a.answer);
    // still honest when nothing answers: a question about something the record never held
    let none = ask_it("Which vet do we take the cat to?");
    assert!(!none.found, "{}", none.answer);
    assert!(none
        .answer
        .starts_with("I couldn't find this in your record."));
}

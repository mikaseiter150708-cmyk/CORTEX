//! spec/04 Testfälle 1–6, 27, 45, 49, 58 for the Claude Code importer, plus search.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "tests"
)]

use cortex_core::clock::TestClock;
use cortex_core::db::Db;
use cortex_core::ingest::run;
use cortex_core::jobs;
use cortex_core::ledger::Ledger;
use cortex_core::search::{self, Query};
use cortex_core::verify;
use cortex_verify::envelope::Envelope;
use rusqlite::params;
use std::path::{Path, PathBuf};

const T0: i64 = 1_796_115_600_000; // 2026-12-01 10:00 Zurich

struct Env {
    _dir: tempfile::TempDir,
    root: PathBuf,
    db: Db,
    clock: TestClock,
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}

fn setup() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("projects");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ingest/claude_code/projects"),
        &root,
    );
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        let l = Ledger::with_tz("Europe/Zurich", &clock).unwrap();
        l.ensure_genesis(&w, "dev_TEST", None).unwrap();
    }
    Env {
        _dir: dir,
        root,
        db,
        clock,
    }
}

fn backlog(env: &Env) -> String {
    let id = {
        let w = env.db.writer();
        let id = jobs::enqueue(
            &w,
            "import_source",
            &serde_json::json!({"root": env.root}),
            jobs::prio::USER_IMPORT,
            Some("import:claude_code"),
            T0,
        )
        .unwrap();
        jobs::claim(&w, "test", T0).unwrap().unwrap();
        id
    };
    run::run_backlog(&env.db, &env.clock, &id).unwrap();
    id
}

type Rec = (
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<f64>,
    Option<String>,
);

fn records_of(env: &Env, conv_ext: &str) -> Vec<Rec> {
    let r = env.db.reader().unwrap();
    let mut st = r
        .prepare(
            "SELECT r.speaker, r.author, r.kind, r.text, r.reaction, r.reaction_conf, r.reaction_by FROM records r
               JOIN conversations c ON c.id = r.conversation_id WHERE c.external_id = ?1 AND r.is_current = 1 ORDER BY r.position",
        )
        .unwrap();
    st.query_map([conv_ext], |x| {
        Ok((
            x.get(0)?,
            x.get(1)?,
            x.get(2)?,
            x.get(3)?,
            x.get(4)?,
            x.get(5)?,
            x.get(6)?,
        ))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

#[test]
fn t1_session_mapping_title_and_project() {
    let env = setup();
    backlog(&env);
    let recs = records_of(&env, "1f0c2a9e-4d6b-4b8e-9a51-0c7e2d3f4a01");
    let by = |sp: &str, au: &str| recs.iter().filter(|r| r.0 == sp && r.1 == au).count();
    assert_eq!(by("user", "human"), 2, "{recs:#?}");
    assert_eq!(by("assistant", "machine"), 1);
    assert_eq!(
        by("machine", "machine"),
        5,
        "Bash, tool_result, Write, compact boundary, compact summary"
    );
    assert!(recs
        .iter()
        .any(|r| r.0 == "user" && r.3.ends_with("[image]")));
    assert!(recs
        .iter()
        .any(|r| r.0 == "machine" && r.2.as_deref() == Some("error")));
    assert!(
        recs.iter().all(|r| !r.3.contains("off by one")),
        "thinking is not imported"
    );
    let r = env.db.reader().unwrap();
    let (title, project): (String, String) = r
        .query_row(
            "SELECT c.title, p.name FROM conversations c JOIN projects p ON p.id = c.project_id WHERE c.external_id = '1f0c2a9e-4d6b-4b8e-9a51-0c7e2d3f4a01'",
            [],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .unwrap();
    assert_ne!(title, "");
    assert!(
        !title.starts_with("Why does"),
        "custom title wins over the first message"
    );
    assert_eq!(project, "atlas");
    // every record is sealed and the ledger is green
    let unsealed: i64 = r
        .query_row(
            "SELECT count(*) FROM records WHERE ledger_seq IS NULL",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(unsealed, 0);
    drop(r);
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    assert_eq!(verify::verify(&w, &l, true).unwrap().result(), "ok");
}

#[test]
fn t2_partial_line_then_tail() {
    let env = setup();
    backlog(&env);
    assert_eq!(records_of(&env, "s2").len(), 2);
    let f = env.root.join("-Users-lena-code-atlas/s2_partial.jsonl");
    let mut body = std::fs::read(&f).unwrap();
    body.extend_from_slice(b"\"Done, thanks.\"}}\n");
    std::fs::write(&f, &body).unwrap();
    let s = run::tail_file(&env.db, &env.clock, &env.root, &f).unwrap();
    assert_eq!(s.new, 1);
    assert_eq!(records_of(&env, "s2").len(), 3);
    let off: i64 = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT offset FROM ingest_cursors WHERE locator = ?1",
            [f.to_string_lossy()],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(off, i64::try_from(body.len()).unwrap());
    // tailing again changes nothing
    assert_eq!(
        run::tail_file(&env.db, &env.clock, &env.root, &f)
            .unwrap()
            .new,
        0
    );
}

#[test]
fn t3_t4_t5_subagent_denial_command() {
    let env = setup();
    backlog(&env);
    let sub = records_of(&env, "s3/agent-a1");
    assert_eq!(sub.len(), 4);
    assert!(sub.iter().all(|r| r.0 == "machine" && r.1 == "machine"));
    let parent: String = env
        .db
        .reader()
        .unwrap()
        .query_row("SELECT json_extract(meta, '$.parent_session') FROM conversations WHERE external_id = 's3/agent-a1'", [], |x| x.get(0))
        .unwrap();
    assert_eq!(parent, "s3");
    let s4 = records_of(&env, "s4");
    let a = s4.iter().find(|r| r.0 == "assistant").unwrap();
    assert_eq!(
        (a.4.as_deref(), a.5, a.6.as_deref()),
        (Some("rejected"), Some(0.9), Some("rules"))
    );
    let s5 = records_of(&env, "s5");
    assert!(
        s5.iter()
            .any(|r| r.0 == "user" && r.1 == "human" && r.3 == "/review auth"),
        "{s5:#?}"
    );
    assert!(s5
        .iter()
        .any(|r| r.0 == "machine" && r.2.as_deref() == Some("log")));
}

#[test]
fn t6_memory_files_and_new_version() {
    let env = setup();
    backlog(&env);
    let mem = records_of(&env, "memory:-Users-lena-code-atlas/memory/pricing.md");
    assert_ne!(mem.len(), 0);
    assert!(mem
        .iter()
        .all(|r| r.1 == "human" && r.2.as_deref() == Some("fact")));
    let name: String = env
        .db
        .reader()
        .unwrap()
        .query_row("SELECT json_extract(meta, '$.claude_memory.name') FROM records WHERE text LIKE 'Show one normal price%'", [], |x| x.get(0))
        .unwrap();
    assert_eq!(name, "pricing");
    let f = env.root.join("-Users-lena-code-atlas/memory/pricing.md");
    let t = std::fs::read_to_string(&f).unwrap().replace(
        "discounts confused clients.",
        "discounts confused clients and lowered trust.",
    );
    std::fs::write(&f, t).unwrap();
    let s = run::tail_file(&env.db, &env.clock, &env.root, &f).unwrap();
    assert_eq!((s.new, s.versions), (0, 1));
    let amends: i64 = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM ledger_entries WHERE op = 'amend'",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(amends, 1);
}

fn live_line(session: &str, uuid: &str, at: &str, text: &str) -> String {
    format!(
        "{{\"type\":\"user\",\"uuid\":\"{uuid}\",\"sessionId\":\"{session}\",\"cwd\":\"/Users/lena/code/atlas\",\"timestamp\":\"{at}\",\"message\":{{\"role\":\"user\",\"content\":\"{text}\"}}}}\n"
    )
}

fn iso(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).unwrap().to_string()
}

#[test]
fn t49_verified_rule_and_t27_secret_never_sealed() {
    let env = setup();
    let f = env.root.join("-Users-lena-code-atlas/live.jsonl");
    let now = T0 + 5_000;
    env.clock.set(now);
    let key = "sk-ant-api03-Zq8vR2mN4kL7pX1cT9bW3yH6jF0dS5aE";
    let body = [
        live_line("live", "a", &iso(now), "live line right now"),
        live_line(
            "live",
            "b",
            "2024-06-04T19:14:03Z",
            "backlog line from 2024",
        ),
        live_line("live", "c", &iso(now - 600_000), "ten minutes late"),
        live_line("live", "d", "2099-01-01T00:00:00Z", "from the future"),
        live_line(
            "live",
            "e",
            &iso(now),
            &format!("my key is {key} keep it secret"),
        ),
    ]
    .concat();
    std::fs::write(&f, body).unwrap();
    run::tail_file(&env.db, &env.clock, &env.root, &f).unwrap();
    let r = env.db.reader().unwrap();
    let get = |frag: &str| -> (i64, Option<i64>, String) {
        r.query_row(
            "SELECT verified, claimed_at, meta FROM records WHERE text LIKE ?1",
            [format!("%{frag}%")],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )
        .unwrap()
    };
    assert_eq!(get("right now").0, 1);
    assert_eq!(get("right now").1, None, "live: claimed_at NULL");
    assert_eq!(get("from 2024").0, 0);
    assert_eq!(get("ten minutes").0, 0);
    let fut = get("future");
    assert_eq!((fut.0, fut.1), (0, None));
    assert!(fut.2.contains("W_DATE_FUTURE"));
    // the secret is only in `redactions`
    let n: i64 = r
        .query_row(
            "SELECT count(*) FROM records WHERE text LIKE ?1",
            [format!("%{key}%")],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
    let hits = search::search(
        &r,
        &Query {
            text: "Zq8vR2mN4kL7pX1cT9bW3yH6jF0dS5aE".into(),
            limit: 10,
            ..Query::default()
        },
    )
    .unwrap();
    assert!(hits.is_empty());
    let mut st = r.prepare("SELECT envelope FROM ledger_payloads").unwrap();
    for env_bytes in st.query_map([], |x| x.get::<_, Vec<u8>>(0)).unwrap() {
        let e = Envelope::decode(&env_bytes.unwrap()).unwrap();
        assert!(!e.text.contains(key));
    }
    let (value, ph): (String, String) = r
        .query_row(
            "SELECT secret_value, placeholder FROM redactions",
            [],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (value.as_str(), ph.as_str()),
        (key, "\u{2039}secret:api_key\u{203a}")
    );
}

#[test]
fn t45_resume_is_idempotent_and_t58_pause() {
    let env = setup();
    // paused before it runs: nothing happens
    let id = {
        let w = env.db.writer();
        let id = jobs::enqueue(
            &w,
            "import_source",
            &serde_json::json!({"root": env.root}),
            jobs::prio::USER_IMPORT,
            None,
            T0,
        )
        .unwrap();
        jobs::claim(&w, "test", T0).unwrap();
        jobs::set_state(&w, &id, "pause").unwrap();
        id
    };
    let s = run::run_backlog(&env.db, &env.clock, &id).unwrap();
    assert_eq!(s.new, 0);
    {
        let w = env.db.writer();
        jobs::set_state(&w, &id, "resume").unwrap();
        jobs::claim(&w, "test", T0).unwrap().unwrap();
    }
    let first = run::run_backlog(&env.db, &env.clock, &id).unwrap();
    assert!(first.new > 20);
    let hashes = |env: &Env| -> Vec<Vec<u8>> {
        let r = env.db.reader().unwrap();
        let mut st = r.prepare("SELECT hash FROM records ORDER BY hash").unwrap();
        st.query_map([], |x| x.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let before = hashes(&env);
    // a crash after file 2: checkpoint back to 2, running again; the restart must not add anything
    {
        let w = env.db.writer();
        w.execute(
            "UPDATE jobs SET status = 'running', checkpoint = '{\"file_index\":2}' WHERE id = ?1",
            [&id],
        )
        .unwrap();
        w.execute("UPDATE ingest_cursors SET offset = 0", [])
            .unwrap();
    }
    let again = run::run_backlog(&env.db, &env.clock, &id).unwrap();
    assert_eq!(again.new, 0);
    assert_eq!(hashes(&env), before);
    // a fresh record of the same folder gives the same set of record hashes
    let env2 = setup();
    backlog(&env2);
    assert_eq!(hashes(&env2), before);
    // crash loop: three restarts without progress fail the job
    let w = env.db.writer();
    let j2 = jobs::enqueue(
        &w,
        "import_source",
        &serde_json::json!({"root": "/nonexistent"}),
        60,
        None,
        T0,
    )
    .unwrap();
    for i in 0..3 {
        w.execute(
            "UPDATE jobs SET status = 'running', lease_until = 0 WHERE id = ?1",
            [&j2],
        )
        .unwrap();
        let failed = jobs::recover(&w, T0 + i).unwrap();
        assert_eq!(failed.len(), usize::from(i == 2));
    }
    let code: String = w
        .query_row("SELECT error_code FROM jobs WHERE id = ?1", [&j2], |x| {
            x.get(0)
        })
        .unwrap();
    assert_eq!(code, "E_CRASH_LOOP");
    let st: String = w
        .query_row("SELECT status FROM jobs WHERE id = ?1", params![id], |x| {
            x.get(0)
        })
        .unwrap();
    assert_eq!(st, "done");
}

#[test]
fn search_finds_and_ranks() {
    let env = setup();
    backlog(&env);
    let r = env.db.reader().unwrap();
    let hits = search::search(
        &r,
        &Query {
            text: "merge loop".into(),
            limit: 10,
            ..Query::default()
        },
    )
    .unwrap();
    assert!(!hits.is_empty());
    assert!(
        hits[0].excerpt.contains('\u{e000}'),
        "{:?}",
        hits[0].excerpt
    );
    let human = search::search(
        &r,
        &Query {
            text: String::new(),
            limit: 50,
            author: Some("human".into()),
            ..Query::default()
        },
    )
    .unwrap();
    assert!(human.iter().all(|h| h.author == "human"));
    // each hit names its conversation (spec 25 §5: "Carry over…" in the list's context menu), and
    // the excerpt stays the entry's own words
    for h in hits.iter().chain(human.iter()) {
        assert!(
            h.conversation_id
                .as_deref()
                .is_some_and(|c| c.starts_with("conv_")),
            "{h:?}"
        );
        assert!(!h.excerpt.starts_with("conv_"), "{h:?}");
    }
}

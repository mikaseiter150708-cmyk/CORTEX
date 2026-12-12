//! spec/04 test cases 42 and 43 and the behaviour of §10.3 and §11: exclusion rules in front of the
//! store and over the existing record, "Not mine" with undo, and what search, the canvas snapshot and
//! ledger verification see afterwards. (Case 41, the parser, and every example of §10.2 are unit
//! tests in `exclude::syntax`.) All data is invented.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "tests"
)]

use cortex_core::chunks::chunk_pending;
use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::Db;
use cortex_core::exclude::{self, ApplyProgress};
use cortex_core::ingest::chunk::Cl100k;
use cortex_core::ingest::{run, store_batch, Capture, NormConversation, NormMessage, Stats};
use cortex_core::jobs;
use cortex_core::ledger::Ledger;
use cortex_core::not_mine::{self, Scope};
use cortex_core::record::ensure_source;
use cortex_core::search::{self, Query};
use cortex_core::{verify, viz};
use cortex_verify::envelope::Envelope;
use rusqlite::{params, Connection};
use serde_json::json;
use std::path::{Path, PathBuf};

const T0: i64 = 1_796_115_600_000; // 2026-12-01 10:00 Zurich
const DAY: i64 = 86_400_000;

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

/// An empty record with a genesis entry.
fn bare() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("projects");
    std::fs::create_dir_all(&root).unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
    }
    Env {
        _dir: dir,
        root,
        db,
        clock,
    }
}

/// A record whose Claude Code folder holds the invented fixture sessions (project `atlas`).
fn with_fixtures() -> Env {
    let env = bare();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ingest/claude_code/projects"),
        &env.root,
    );
    env
}

/// One more invented session, in the working directory `/Users/lena/code/client-x`; its words say
/// "quokka" where the fixture says "merge".
fn add_client_session(env: &Env) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ingest/claude_code/projects/-Users-lena-code-atlas/s1.jsonl");
    let text = std::fs::read_to_string(src)
        .unwrap()
        .replace("/Users/lena/code/atlas", "/Users/lena/code/client-x")
        .replace("1f0c2a9e", "9c0ffee0")
        .replace("merge", "quokka");
    let dir = env.root.join("-Users-lena-code-client-x");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("x1.jsonl"), text).unwrap();
}

fn backlog(env: &Env) -> Stats {
    let id = {
        let w = env.db.writer();
        let id = jobs::enqueue(
            &w,
            "import_source",
            &json!({"root": env.root}),
            jobs::prio::USER_IMPORT,
            Some("import:claude_code"),
            T0,
        )
        .unwrap();
        jobs::claim(&w, "test", T0).unwrap().unwrap();
        id
    };
    run::run_backlog(&env.db, &env.clock, &id).unwrap()
}

/// Run `f` in a write transaction with the ledger, as the daemon does.
fn write<T>(env: &Env, f: impl FnOnce(&Connection, &Ledger<'_>) -> T) -> T {
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let ledger = Ledger::load(&tx, &env.clock).unwrap();
    let out = f(&tx, &ledger);
    tx.commit().unwrap();
    out
}

fn add_rule(env: &Env, text: &str) -> exclude::StoredRule {
    write(env, |tx, l| {
        exclude::add_rule(tx, l, text, "user", false).unwrap()
    })
}

fn num(env: &Env, sql: &str) -> i64 {
    env.db.writer().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn found(env: &Env, word: &str) -> usize {
    let w = env.db.writer();
    search::search(
        &w,
        &Query {
            text: word.into(),
            limit: 500,
            ..Query::default()
        },
    )
    .unwrap()
    .len()
}

fn canvas_records(env: &Env) -> i64 {
    let w = env.db.writer();
    viz::snapshot(&w).unwrap().meta["records"].as_i64().unwrap()
}

fn verify_ok(env: &Env) {
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    assert_eq!(verify::verify(&w, &l, true).unwrap().result(), "ok");
}

/// (seq, entry hash, content hash) of every ledger entry that seals a record.
fn record_seals(env: &Env) -> Vec<(i64, Vec<u8>, Vec<u8>)> {
    let w = env.db.writer();
    let mut st = w
        .prepare("SELECT seq, entry_hash, content_hash FROM ledger_entries WHERE record_id IS NOT NULL ORDER BY seq")
        .unwrap();
    let rows = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

/// The texts of the system entries with this reason, oldest first.
fn system_entries(env: &Env, reason: &str) -> Vec<String> {
    let w = env.db.writer();
    let mut st = w
        .prepare(
            "SELECT p.envelope FROM ledger_entries e JOIN ledger_payloads p ON p.seq = e.seq
              WHERE e.object_type = 'system' AND e.author = 'system' AND e.op = 'add' ORDER BY e.seq",
        )
        .unwrap();
    let rows = st.query_map([], |r| r.get::<_, Vec<u8>>(0)).unwrap();
    rows.map(|b| Envelope::decode(&b.unwrap()).unwrap())
        .filter(|e| e.reason.as_deref() == Some(reason))
        .map(|e| e.text)
        .collect()
}

fn source(env: &Env, kind: &str, label: &str, path: Option<&str>) -> String {
    let w = env.db.writer();
    ensure_source(&w, kind, label, path, T0).unwrap()
}

fn msg(id: &str, speaker: &str, text: &str, at: i64) -> NormMessage {
    NormMessage {
        external_id: id.into(),
        speaker: speaker.into(),
        author: match speaker {
            "user" => "human",
            "other" => "quoted",
            _ => "machine",
        }
        .into(),
        claimed_at_ms: Some(at),
        text: text.into(),
        meta: json!({}),
        ..NormMessage::default()
    }
}

fn store(
    env: &Env,
    source_id: &str,
    kind: &str,
    conv: &NormConversation,
    messages: &[NormMessage],
) -> Stats {
    write(env, |tx, l| {
        store_batch(
            tx,
            l,
            source_id,
            kind,
            kind,
            conv,
            messages,
            Capture::Import,
        )
        .unwrap()
    })
}

fn chunk_all(env: &Env) {
    let tok = Cl100k::new().unwrap();
    let w = env.db.writer();
    loop {
        let s = chunk_pending(&w, &tok, 500).unwrap();
        if s.remaining == 0 || s.records == 0 {
            break;
        }
    }
}

/// Queue, claim and run the job that applies a rule to the existing record.
fn apply_job(env: &Env, rule_id: &str) -> (String, ApplyProgress) {
    let job = {
        let w = env.db.writer();
        let id = exclude::enqueue_apply(&w, rule_id, env.clock.now_ms()).unwrap();
        jobs::claim(&w, "test", env.clock.now_ms())
            .unwrap()
            .unwrap();
        id
    };
    let p = exclude::run_apply_job(&env.db, &env.clock, &job).unwrap();
    (job, p)
}

// ---------------------------------------------------------------------------------------------
// 04 test 42: rules in front of the store
// ---------------------------------------------------------------------------------------------

#[test]
fn t42_keep_out_rule_stores_and_seals_nothing() {
    // the same folder imported without the client's session: what the record must look like
    let plain = with_fixtures();
    backlog(&plain);
    let records = num(&plain, "SELECT count(*) FROM records");
    let entries = num(&plain, "SELECT count(*) FROM ledger_entries");
    let conversations = num(&plain, "SELECT count(*) FROM conversations");

    let env = with_fixtures();
    add_client_session(&env);
    let rule = add_rule(&env, "source:claude_code path:/Users/lena/code/client-x/**");
    assert_eq!(rule.action, "keep-out");
    let stats = backlog(&env);

    assert!(stats.excluded > 0);
    assert_eq!(
        num(&env, "SELECT count(*) FROM records"),
        records,
        "0 records of the client"
    );
    assert_eq!(
        num(&env, "SELECT count(*) FROM ledger_entries"),
        entries + 1,
        "only the entry of the rule itself"
    );
    assert_eq!(
        num(&env, "SELECT count(*) FROM conversations"),
        conversations
    );
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM projects WHERE path LIKE '%client-x%'"
        ),
        0,
        "not even the project"
    );
    assert_eq!(
        num(&env, "SELECT count(*) FROM conversations WHERE title LIKE '%quokka%' OR meta LIKE '%client-x%'"),
        0
    );
    assert_eq!(found(&env, "quokka"), 0);
    let hits = num(&env, "SELECT hits FROM exclusion_rules");
    assert_eq!(hits, i64::try_from(stats.excluded).unwrap());
    assert_eq!(num(&env, "SELECT count(*) FROM exclusion_matches"), 0);
    verify_ok(&env);

    // the ledger knows the rule only by its hash
    let notes = system_entries(&env, "exclusion_rule");
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("action=keep-out"));
    assert!(notes[0].contains("change=added"));
    assert!(notes[0].contains(&format!("rule_sha={}", exclude::rule_sha(&rule.rule))));
    assert!(!notes[0].contains("client-x"));

    // idempotent: a second import stores nothing either
    let again = backlog(&env);
    assert_eq!(again.new, 0);
    assert_eq!(num(&env, "SELECT count(*) FROM records"), records);
}

#[test]
fn t42_seal_only_rule_stores_visible_but_never_for_an_ai() {
    let env = with_fixtures();
    add_client_session(&env);
    let rule = add_rule(
        &env,
        "seal-only: source:claude_code path:/Users/lena/code/client-x/**",
    );
    let stats = backlog(&env);
    assert_eq!(stats.excluded, 0);
    let client =
        "conversation_id IN (SELECT id FROM conversations WHERE external_id LIKE '9c0ffee0%')";
    let n = num(
        &env,
        &format!("SELECT count(*) FROM records WHERE {client}"),
    );
    assert!(n > 0);
    assert_eq!(
        num(
            &env,
            &format!(
                "SELECT count(*) FROM records WHERE {client} AND ai_excluded = 1 AND hidden = 0"
            )
        ),
        n
    );
    assert_eq!(
        num(&env, "SELECT count(*) FROM records WHERE ai_excluded = 1"),
        n
    );
    assert!(found(&env, "quokka") > 0, "visible and searchable");
    // sealed like any other record
    assert_eq!(
        num(
            &env,
            &format!("SELECT count(*) FROM records WHERE {client} AND ledger_seq IS NULL")
        ),
        0
    );
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM exclusion_matches WHERE effect = 'seal_only'"
        ),
        n
    );
    assert_eq!(
        exclude::list_rules(&env.db.writer()).unwrap()[0].hits,
        u64::try_from(n).unwrap()
    );
    // what a later stage may read
    assert_eq!(
        num(
            &env,
            &format!(
                "SELECT count(*) FROM records WHERE {client} AND {}",
                exclude::AI_READABLE_SQL
            )
        ),
        0
    );
    // the chunk step leaves seal-only records alone, so there is nothing for the rule to remove
    chunk_all(&env);
    assert_eq!(
        num(&env, "SELECT count(*) FROM chunks WHERE record_id IN (SELECT id FROM records WHERE ai_excluded = 1)"),
        0
    );
    let (_, p) = apply_job(&env, &rule.id);
    assert!(p.done);
    assert_eq!(p.changed(), 0, "the flags were set at import");
    assert_eq!(p.chunks_removed, 0);
    assert_eq!(
        num(&env, "SELECT count(*) FROM chunks WHERE record_id IN (SELECT id FROM records WHERE ai_excluded = 1)"),
        0
    );
    verify_ok(&env);
}

#[test]
fn t42_hide_rule_stores_sealed_but_hidden() {
    let plain = with_fixtures();
    backlog(&plain);
    let visible = canvas_records(&plain);

    let env = with_fixtures();
    add_client_session(&env);
    add_rule(
        &env,
        "hide: source:claude_code path:/Users/lena/code/client-x/**",
    );
    backlog(&env);
    let n = num(
        &env,
        "SELECT count(*) FROM records WHERE hidden = 1 AND hidden_reason = 'exclusion'",
    );
    assert!(n > 0);
    assert_eq!(
        num(&env, "SELECT count(*) FROM records WHERE hidden = 1"),
        n
    );
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM records WHERE hidden = 1 AND ledger_seq IS NULL"
        ),
        0,
        "hidden records are sealed"
    );
    assert_eq!(
        found(&env, "quokka"),
        0,
        "full-text search does not find them"
    );
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM fts_records WHERE fts_records MATCH 'quokka'"
        ),
        0
    );
    assert_eq!(
        canvas_records(&env),
        visible,
        "the canvas does not show them"
    );
    // nothing hidden gets chunks
    chunk_all(&env);
    assert_eq!(
        num(&env, "SELECT count(*) FROM chunks WHERE record_id IN (SELECT id FROM records WHERE hidden = 1)"),
        0
    );
    verify_ok(&env);
}

// ---------------------------------------------------------------------------------------------
// §10.3: a rule and the records that are already there
// ---------------------------------------------------------------------------------------------

#[test]
fn rule_added_after_import_hides_matching_records_and_a_second_run_is_idle() {
    let env = with_fixtures();
    add_client_session(&env);
    backlog(&env);
    chunk_all(&env);
    assert!(found(&env, "quokka") > 0);
    let seals = record_seals(&env);
    let visible = canvas_records(&env);
    let all = num(&env, "SELECT count(*) FROM records");

    // preview before saving
    let parsed =
        exclude::parse("hide: source:claude_code path:/Users/lena/code/client-x/**").unwrap();
    let pv = exclude::preview(&env.db.writer(), &parsed).unwrap();
    assert!(pv.records > 0 && !pv.approximate);
    assert_eq!(pv.conversations, 1);
    assert_eq!(
        pv.sentence(),
        format!(
            "This rule matches {} existing entries in 1 conversation and will apply to everything new.",
            pv.records
        )
    );
    assert_eq!(
        num(&env, "SELECT count(*) FROM records WHERE hidden = 1"),
        0,
        "a preview changes nothing"
    );

    let rule = write(&env, |tx, l| {
        exclude::add_rule(
            tx,
            l,
            "hide: source:claude_code path:/Users/lena/code/client-x/**",
            "user",
            true,
        )
        .unwrap()
    });
    assert!(rule.retroactive);

    // the job in small batches, stopped after the first one
    let job = {
        let w = env.db.writer();
        let id = exclude::enqueue_apply(&w, &rule.id, T0).unwrap();
        assert_eq!(
            exclude::enqueue_apply(&w, &rule.id, T0).unwrap(),
            id,
            "one job per rule"
        );
        let j = jobs::claim(&w, "test", T0).unwrap().unwrap();
        assert_eq!((j.kind.as_str(), j.priority), ("apply_exclusion", 90));
        id
    };
    let first = exclude::apply_job_steps(&env.db, &env.clock, &job, 3, 1).unwrap();
    assert!(!first.done);
    assert_eq!(first.scanned, 3);
    {
        let w = env.db.writer();
        let j = jobs::get(&w, &job).unwrap();
        assert_eq!(j.status, "running");
        assert_eq!(
            j.checkpoint["last_num"],
            json!(first.last_num),
            "checkpoint in the same transaction"
        );
    }
    // resumed: goes on after the checkpoint and finishes
    let total = exclude::apply_job_steps(&env.db, &env.clock, &job, 3, usize::MAX).unwrap();
    assert!(total.done);
    assert_eq!(total.matched, pv.records);
    assert_eq!(total.hidden, pv.records);
    assert!(total.chunks_removed > 0);
    assert_eq!(total.scanned, u64::try_from(all).unwrap());
    assert_eq!(jobs::get(&env.db.writer(), &job).unwrap().status, "done");

    let hidden = num(
        &env,
        "SELECT count(*) FROM records WHERE hidden = 1 AND hidden_reason = 'exclusion'",
    );
    assert_eq!(u64::try_from(hidden).unwrap(), pv.records);
    assert_eq!(found(&env, "quokka"), 0);
    assert!(canvas_records(&env) < visible);
    assert_eq!(
        num(&env, "SELECT count(*) FROM chunks WHERE record_id IN (SELECT id FROM records WHERE hidden = 1)"),
        0
    );
    // the sealed entries of the records are exactly what they were
    assert_eq!(record_seals(&env), seals);
    verify_ok(&env);

    // a second run finds nothing more to do
    let (_, again) = apply_job(&env, &rule.id);
    assert!(again.done);
    assert_eq!(again.matched, pv.records);
    assert_eq!(again.changed(), 0);
    assert_eq!(again.chunks_removed, 0);
    let listed = exclude::get_rule(&env.db.writer(), &rule.id).unwrap();
    assert_eq!(listed.affected, pv.records);
    assert_eq!(listed.hits, pv.records, "hits are counted once per record");

    // switched off: nothing comes back by itself, then "Bring these entries back"
    write(&env, |tx, l| {
        assert!(
            exclude::bring_back(tx, &rule.id, 100).is_err(),
            "only for a rule that is off"
        );
        let off = exclude::set_enabled(tx, l, &rule.id, false).unwrap();
        assert!(!off.enabled);
    });
    assert_eq!(found(&env, "quokka"), 0);
    let back = write(&env, |tx, _| {
        exclude::bring_back(tx, &rule.id, 10_000).unwrap()
    });
    assert_eq!(back.restored, pv.records);
    assert_eq!(back.remaining, 0);
    assert_eq!(
        num(&env, "SELECT count(*) FROM records WHERE hidden = 1"),
        0
    );
    assert!(
        found(&env, "quokka") > 0,
        "the full-text index has them again"
    );
    assert_eq!(canvas_records(&env), visible);
    assert_eq!(record_seals(&env), seals);

    // every change of the rule is in the ledger, by hash
    let notes = system_entries(&env, "exclusion_rule");
    assert_eq!(notes.len(), 2);
    assert!(notes[0].contains("change=added") && notes[1].contains("change=disabled"));
    assert!(notes.iter().all(|n| !n.contains("client-x")));
    verify_ok(&env);
}

#[test]
fn keep_out_on_what_is_already_sealed_hides_it() {
    let env = with_fixtures();
    backlog(&env);
    let seals = record_seals(&env);
    let machine = num(
        &env,
        "SELECT count(*) FROM records WHERE speaker = 'machine'",
    );
    assert!(machine > 0);
    let rule = write(&env, |tx, l| {
        exclude::add_rule(
            tx,
            l,
            "keep-out: project:atlas speaker:machine",
            "user",
            true,
        )
        .unwrap()
    });
    let (_, p) = apply_job(&env, &rule.id);
    assert_eq!(p.hidden, u64::try_from(machine).unwrap());
    assert_eq!(
        num(&env, "SELECT count(*) FROM records WHERE hidden = 1 AND speaker = 'machine' AND hidden_reason = 'exclusion'"),
        machine
    );
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM records WHERE hidden = 1 AND speaker <> 'machine'"
        ),
        0
    );
    // sealed is sealed: nothing was removed from the record or the ledger
    assert_eq!(record_seals(&env), seals);
    verify_ok(&env);

    // removing the rule with "bring back" restores them and writes the removal into the ledger
    let back = write(&env, |tx, l| {
        exclude::delete_rule(tx, l, &rule.id, true).unwrap()
    });
    assert_eq!(back.restored, u64::try_from(machine).unwrap());
    assert_eq!(
        num(&env, "SELECT count(*) FROM records WHERE hidden = 1"),
        0
    );
    assert_eq!(num(&env, "SELECT count(*) FROM exclusion_rules"), 0);
    let notes = system_entries(&env, "exclusion_rule");
    assert!(notes.last().unwrap().contains("change=removed"));
    verify_ok(&env);
}

#[test]
fn rules_are_validated_before_they_are_stored() {
    let env = bare();
    write(&env, |tx, l| {
        let e = exclude::add_rule(tx, l, "foldr:Journal/**", "user", false).unwrap_err();
        assert_eq!(
            e.to_string(),
            "invalid: Unknown field `foldr` at column 1. Did you mean `folder`?"
        );
        assert!(exclude::add_rule(tx, l, "text~/[/", "user", false).is_err());
        assert!(exclude::add_rule(tx, l, "source:whatsapp", "nobody", false).is_err());
    });
    assert_eq!(
        num(&env, "SELECT count(*) FROM exclusion_rules"),
        0,
        "not stored"
    );
    assert_eq!(system_entries(&env, "exclusion_rule").len(), 0);

    let rule = add_rule(&env, "  source:whatsapp  ");
    assert_eq!(
        (rule.rule.as_str(), rule.kind.as_str()),
        ("source:whatsapp", "source")
    );
    assert_eq!(rule.parsed["conditions"][0]["field"], "source");
    write(&env, |tx, l| {
        assert!(
            exclude::add_rule(tx, l, "source:whatsapp", "user", false).is_err(),
            "twice"
        );
        let changed =
            exclude::update_rule(tx, l, &rule.id, r#"hide: source:telegram chat:"Familie""#)
                .unwrap();
        assert_eq!(
            (changed.action.as_str(), changed.kind.as_str()),
            ("hide", "rule")
        );
        assert!(exclude::update_rule(tx, l, &rule.id, "hide: chatt:x").is_err());
    });
    let notes = system_entries(&env, "exclusion_rule");
    assert_eq!(notes.len(), 2);
    assert!(notes[1].contains("change=changed"));
    assert!(notes[1].contains(&format!(
        "previous_sha={}",
        exclude::rule_sha("source:whatsapp")
    )));
    assert!(
        !notes[1].contains("Familie"),
        "the rule text never reaches the ledger"
    );
    verify_ok(&env);
}

// ---------------------------------------------------------------------------------------------
// S4 on batches of other sources (the examples of §10.2 against the pipeline)
// ---------------------------------------------------------------------------------------------

#[test]
fn keep_out_of_some_messages_keeps_the_conversation_and_counts() {
    let env = bare();
    let src = source(
        &env,
        "claude_code",
        "Claude Code",
        Some("/Users/lena/.claude/projects"),
    );
    let rule = add_rule(&env, r#"keep-out: project:"render-farm" speaker:machine"#);
    let conv = NormConversation {
        external_id: "rf-1".into(),
        project_path: Some("/Users/lena/code/render-farm".into()),
        derived_title: Some("start the render of shot 12".into()),
        meta: json!({}),
        ..NormConversation::default()
    };
    let at = T0 - DAY;
    let stats = store(
        &env,
        &src,
        "claude_code",
        &conv,
        &[
            msg("m1", "user", "start the render of shot 12", at),
            msg(
                "m2",
                "machine",
                "frame 1 of 240 rendered, tile cache warm",
                at + 1000,
            ),
            msg("m3", "assistant", "The render is running.", at + 2000),
            msg("m4", "machine", "frame 240 of 240 rendered", at + 3000),
        ],
    );
    assert_eq!((stats.new, stats.excluded), (2, 2));
    assert_eq!(num(&env, "SELECT count(*) FROM records"), 2);
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM records WHERE speaker = 'machine'"
        ),
        0
    );
    assert_eq!(num(&env, "SELECT message_count FROM conversations"), 2);
    assert_eq!(
        num(
            &env,
            "SELECT position FROM records WHERE external_id = 'm3#0'"
        ),
        1,
        "no gap in the order"
    );
    assert_eq!(
        exclude::get_rule(&env.db.writer(), &rule.id).unwrap().hits,
        2
    );
    assert_eq!(
        num(
            &env,
            "SELECT json_extract(stats, '$.excluded') FROM sources"
        ),
        2
    );
    assert_eq!(found(&env, "frame"), 0);
    // the kept-out words are in no ledger entry
    let w = env.db.writer();
    let mut st = w.prepare("SELECT envelope FROM ledger_payloads").unwrap();
    let texts: Vec<String> = st
        .query_map([], |r| r.get::<_, Vec<u8>>(0))
        .unwrap()
        .map(|b| Envelope::decode(&b.unwrap()).unwrap().text)
        .collect();
    assert!(texts.iter().all(|t| !t.contains("rendered")));
    drop(st);
    drop(w);
    verify_ok(&env);
}

#[test]
fn a_batch_that_is_kept_out_whole_leaves_no_trace_and_titles_do_not_leak() {
    let env = bare();
    let src = source(&env, "whatsapp", "WhatsApp", None);
    add_rule(&env, "source:whatsapp");
    let at = T0 - DAY;
    let chat = NormConversation {
        external_id: "wa-1".into(),
        title: Some("Anna K.".into()),
        meta: json!({"chat": "Anna K."}),
        ..NormConversation::default()
    };
    let entries = num(&env, "SELECT count(*) FROM ledger_entries");
    let stats = store(
        &env,
        &src,
        "whatsapp",
        &chat,
        &[
            msg("1", "user", "bis gleich", at),
            msg("2", "other", "ok!", at + 1000),
        ],
    );
    assert_eq!((stats.new, stats.excluded), (0, 2));
    assert_eq!(
        num(&env, "SELECT count(*) FROM conversations"),
        0,
        "not even the chat name is stored"
    );
    assert_eq!(num(&env, "SELECT count(*) FROM records"), 0);
    assert_eq!(num(&env, "SELECT count(*) FROM ledger_entries"), entries);

    // a text rule: the title a parser derived from a kept-out message is not stored either
    let env = bare();
    let src = source(&env, "chatgpt_export", "ChatGPT export", None);
    add_rule(&env, r"text~/(?i)\bkündigung\b/");
    let conv = NormConversation {
        external_id: "c-1".into(),
        derived_title: Some("Meine Kündigung bei Atlas".into()),
        meta: json!({}),
        ..NormConversation::default()
    };
    let stats = store(
        &env,
        &src,
        "chatgpt_export",
        &conv,
        &[
            msg(
                "1",
                "user",
                "Meine Kündigung bei Atlas: wie formuliere ich das?",
                at,
            ),
            msg("2", "assistant", "Kurz und sachlich.", at + 1000),
            msg(
                "3",
                "user",
                "Danke, und wie melde ich den Umzug?",
                at + 2000,
            ),
        ],
    );
    assert_eq!((stats.new, stats.excluded), (2, 1));
    let title: String = env
        .db
        .writer()
        .query_row("SELECT title FROM conversations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(title, "Danke, und wie melde ich den Umzug?");
}

#[test]
fn hide_a_chat_and_seal_only_a_folder_at_import() {
    let env = bare();
    let at = T0 - DAY;
    // hide: source:telegram chat:"Familie"
    let tg = source(&env, "telegram", "Telegram", None);
    add_rule(&env, r#"hide: source:telegram chat:"Familie""#);
    let family = NormConversation {
        external_id: "tg-family".into(),
        title: Some("Familie".into()),
        meta: json!({"chat": "Familie"}),
        ..NormConversation::default()
    };
    let work = NormConversation {
        external_id: "tg-work".into(),
        title: Some("Atlas Team".into()),
        meta: json!({"chat": "Atlas Team"}),
        ..NormConversation::default()
    };
    let mut m = msg("1", "other", "Abendessen um sieben bei Oma", at);
    m.display_name = Some("Anna K.".into());
    store(&env, &tg, "telegram", &family, &[m]);
    store(
        &env,
        &tg,
        "telegram",
        &work,
        &[msg("w1", "other", "Standup um neun", at)],
    );
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM records WHERE hidden = 1 AND hidden_reason = 'exclusion'"
        ),
        1
    );
    assert_eq!(found(&env, "Abendessen"), 0);
    assert_eq!(found(&env, "Standup"), 1);
    assert_eq!(canvas_records(&env), 1);

    // seal-only: source:obsidian folder:Journal/**  and  tag:#private -tag:#share
    let vault = source(&env, "markdown_vault", "Vault", Some("/Users/lena/vault"));
    add_rule(&env, "seal-only: source:obsidian folder:Journal/**");
    add_rule(&env, "tag:#private -tag:#share");
    let note = |id: &str, path: &str, tags: serde_json::Value| NormConversation {
        external_id: id.into(),
        title: Some(id.into()),
        meta: json!({"path": path, "tags": tags}),
        ..NormConversation::default()
    };
    let one = |id: &str, text: &str| {
        let mut m = msg(id, "user", text, at);
        m.is_file = true;
        m
    };
    let s = store(
        &env,
        &vault,
        "obsidian",
        &note("day", "Journal/2026/day.md", json!([])),
        &[one("d", "Heute war ein ruhiger Tag am See")],
    );
    assert_eq!((s.new, s.excluded), (1, 0));
    let s = store(
        &env,
        &vault,
        "obsidian",
        &note("plan", "Projects/plan.md", json!(["work"])),
        &[one("p", "Der Plan für Atlas steht")],
    );
    assert_eq!((s.new, s.excluded), (1, 0));
    let s = store(
        &env,
        &vault,
        "obsidian",
        &note("secret", "Inbox/secret.md", json!(["#private"])),
        &[one("s", "Das bleibt wirklich unter uns")],
    );
    assert_eq!((s.new, s.excluded), (0, 1));
    let s = store(
        &env,
        &vault,
        "obsidian",
        &note("shared", "Inbox/shared.md", json!(["private", "share"])),
        &[one("x", "Das darf jeder lesen")],
    );
    assert_eq!((s.new, s.excluded), (1, 0));
    assert_eq!(
        num(&env, "SELECT count(*) FROM records r JOIN conversations c ON c.id = r.conversation_id WHERE r.ai_excluded = 1 AND c.external_id = 'day'"),
        1
    );
    assert_eq!(
        num(&env, "SELECT count(*) FROM records WHERE ai_excluded = 1"),
        1
    );
    assert_eq!(found(&env, "ruhiger"), 1, "sealed-only stays searchable");
    assert_eq!(found(&env, "unter"), 0);
    verify_ok(&env);
}

// ---------------------------------------------------------------------------------------------
// 04 test 43: "Not mine" and undo
// ---------------------------------------------------------------------------------------------

/// A conversation with 50 invented records and a second one with 4.
fn two_conversations(env: &Env) -> (String, String, String) {
    let src = source(env, "claude_export", "Claude export", None);
    let at = T0 - 2 * DAY;
    let theirs: Vec<NormMessage> = (0..50)
        .map(|i| {
            msg(
                &format!("t{i}"),
                if i % 2 == 0 { "user" } else { "assistant" },
                &format!("Note {i} about the pelican harbour schedule and its many ferries"),
                at + i * 1000,
            )
        })
        .collect();
    let mine: Vec<NormMessage> = (0..4)
        .map(|i| {
            msg(
                &format!("m{i}"),
                if i % 2 == 0 { "user" } else { "assistant" },
                &format!("Thought {i} about the atlas sync and its merge loop"),
                at + DAY / 2 + i * 1000,
            )
        })
        .collect();
    let conv = |id: &str, title: &str| NormConversation {
        external_id: id.into(),
        title: Some(title.into()),
        meta: json!({}),
        ..NormConversation::default()
    };
    store(
        env,
        &src,
        "claude_export",
        &conv("ext-theirs", "Harbour"),
        &theirs,
    );
    store(
        env,
        &src,
        "claude_export",
        &conv("ext-mine", "Atlas"),
        &mine,
    );
    let id = |ext: &str| -> String {
        env.db
            .writer()
            .query_row(
                "SELECT id FROM conversations WHERE external_id = ?1",
                [ext],
                |r| r.get(0),
            )
            .unwrap()
    };
    (src, id("ext-theirs"), id("ext-mine"))
}

#[test]
fn t43_not_mine_on_a_conversation_then_undo() {
    let env = bare();
    let (src, theirs, _) = two_conversations(&env);
    chunk_all(&env);
    assert_eq!(found(&env, "pelican"), 50);
    assert_eq!(canvas_records(&env), 54);
    let chunks = num(&env, "SELECT count(*) FROM chunks");
    let seals = record_seals(&env);
    let entries = num(&env, "SELECT count(*) FROM ledger_entries");
    let scope = Scope::parse(&theirs).unwrap();

    let marked = write(&env, |tx, l| not_mine::mark(tx, l, &scope, "user").unwrap());
    assert!(!marked.already);
    assert_eq!(
        (marked.records, marked.hidden_records, marked.conversations),
        (50, 50, 1)
    );
    assert!(marked.chunks_removed >= 50);

    // after "Not mine"
    assert_eq!(found(&env, "pelican"), 0, "full-text search: no hits");
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM fts_records WHERE fts_records MATCH 'pelican'"
        ),
        0
    );
    assert_eq!(found(&env, "atlas"), 4);
    assert_eq!(canvas_records(&env), 4);
    assert_eq!(
        num(&env, "SELECT count(*) FROM chunks"),
        chunks - i64::try_from(marked.chunks_removed).unwrap()
    );
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM chunks c JOIN records r ON r.id = c.record_id WHERE r.hidden = 1"
        ),
        0
    );
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM records WHERE hidden = 1 AND hidden_reason = 'not_mine'"
        ),
        50
    );
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM conversations WHERE not_mine = 1 AND not_mine_at IS NOT NULL"
        ),
        1
    );
    // the text stays in the database (this is not Forget)
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM records WHERE text LIKE '%pelican%'"
        ),
        50
    );
    // ledger: one note, the entries of the records unchanged, verification green
    assert_eq!(
        num(&env, "SELECT count(*) FROM ledger_entries"),
        entries + 1
    );
    assert_eq!(record_seals(&env), seals);
    let notes = system_entries(&env, "not_mine");
    assert_eq!(notes.len(), 1);
    let sha = {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(b"ext-theirs"))
    };
    assert_eq!(
        notes[0],
        format!("conversation={sha}\nevent=not_mine\nrecords=50\nscope=conversation")
    );
    assert!(!notes[0].contains("Harbour"));
    verify_ok(&env);
    {
        let w = env.db.writer();
        let m = not_mine::status(&w, &scope).unwrap().unwrap();
        assert_eq!((m.records, m.undone_at), (50, None));
        assert_eq!(m.ledger_seq, Some(marked.ledger_seq));
        assert_eq!(not_mine::list(&w, false).unwrap().len(), 1);
    }
    // marking twice changes nothing
    let twice = write(&env, |tx, l| not_mine::mark(tx, l, &scope, "user").unwrap());
    assert!(twice.already);
    assert_eq!(
        num(&env, "SELECT count(*) FROM ledger_entries"),
        entries + 1
    );

    // the same conversation comes back with new messages: they inherit the mark
    let more = NormConversation {
        external_id: "ext-theirs".into(),
        meta: json!({}),
        ..NormConversation::default()
    };
    let s = store(
        &env,
        &src,
        "claude_export",
        &more,
        &[msg(
            "t50",
            "user",
            "One more pelican note from the harbour",
            T0 - DAY,
        )],
    );
    assert_eq!(s.new, 1);
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM records WHERE hidden_reason = 'not_mine'"
        ),
        51
    );
    assert_eq!(found(&env, "pelican"), 0);

    // undo
    let undone = write(&env, |tx, l| not_mine::undo(tx, l, &scope).unwrap());
    assert_eq!(
        (
            undone.restored_records,
            undone.still_hidden,
            undone.conversations
        ),
        (51, 0, 1)
    );
    assert_eq!(found(&env, "pelican"), 51, "full-text hits are back");
    assert_eq!(canvas_records(&env), 55);
    assert_eq!(
        num(&env, "SELECT count(*) FROM records WHERE hidden = 1"),
        0
    );
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM conversations WHERE not_mine = 1"
        ),
        0
    );
    let notes = system_entries(&env, "tombstone_revoked");
    assert_eq!(notes.len(), 1);
    assert_eq!(
        notes[0],
        format!(
            "conversation={sha}\nevent=not_mine_undone\nrecords=51\nscope=conversation\nundoes_seq={}",
            marked.ledger_seq
        )
    );
    assert_eq!(record_seals(&env)[..seals.len()], seals[..]);
    verify_ok(&env);
    // chunks come back with the next chunk run
    chunk_all(&env);
    assert_eq!(
        num(&env, "SELECT count(*) FROM records r WHERE NOT EXISTS (SELECT 1 FROM chunks c WHERE c.record_id = r.id)"),
        0
    );
    {
        let w = env.db.writer();
        assert!(not_mine::status(&w, &scope).unwrap().is_none());
        assert_eq!(not_mine::list(&w, true).unwrap().len(), 1);
        assert!(not_mine::list(&w, true).unwrap()[0].undo_seq.is_some());
    }
    write(&env, |tx, l| {
        assert!(not_mine::undo(tx, l, &scope).is_err(), "nothing to undo");
    });
}

#[test]
fn not_mine_on_one_message_a_source_and_a_project() {
    let env = bare();
    let (src, theirs, mine) = two_conversations(&env);
    let one: String = env
        .db
        .writer()
        .query_row(
            "SELECT id FROM records WHERE conversation_id = ?1 AND position = 2",
            [&mine],
            |r| r.get(0),
        )
        .unwrap();
    let seq = num(
        &env,
        &format!("SELECT ledger_seq FROM records WHERE id = '{one}'"),
    );

    // "This message isn't mine": one record, the ledger note names its seq
    let m = write(&env, |tx, l| {
        not_mine::mark(tx, l, &Scope::parse(&one).unwrap(), "user").unwrap()
    });
    assert_eq!((m.records, m.hidden_records, m.conversations), (1, 1, 0));
    assert_eq!(found(&env, "atlas"), 3);
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM conversations WHERE not_mine = 1"
        ),
        0
    );
    assert_eq!(
        system_entries(&env, "not_mine")[0],
        format!("event=not_mine\nrecord_seq={seq}\nrecords=1\nscope=record")
    );

    // the whole source: both conversations, and what arrives later
    let s = write(&env, |tx, l| {
        not_mine::mark(tx, l, &Scope::Source(src.clone()), "user").unwrap()
    });
    assert_eq!((s.records, s.hidden_records, s.conversations), (54, 53, 2));
    assert!(system_entries(&env, "not_mine")[1].contains("source=claude_export"));
    assert_eq!(canvas_records(&env), 0);
    let later = NormConversation {
        external_id: "ext-later".into(),
        title: Some("Later".into()),
        meta: json!({}),
        ..NormConversation::default()
    };
    store(
        &env,
        &src,
        "claude_export",
        &later,
        &[msg("l1", "user", "A late heron note", T0 - DAY)],
    );
    assert_eq!(found(&env, "heron"), 0);
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM conversations WHERE not_mine = 1"
        ),
        3
    );

    // one conversation is marked on its own as well: it survives the undo of the source
    write(&env, |tx, l| {
        not_mine::mark(tx, l, &Scope::parse(&theirs).unwrap(), "user").unwrap()
    });
    let u = write(&env, |tx, l| {
        not_mine::undo(tx, l, &Scope::Source(src.clone())).unwrap()
    });
    assert_eq!(
        u.restored_records,
        3 + 1,
        "the rest of 'mine' and the late one"
    );
    assert_eq!(u.still_hidden, 50 + 1);
    assert_eq!(u.conversations, 2);
    assert_eq!(found(&env, "pelican"), 0);
    assert_eq!(
        found(&env, "atlas"),
        3,
        "the single message is still marked"
    );
    assert_eq!(found(&env, "heron"), 1);
    verify_ok(&env);

    // a project
    let cc = source(&env, "claude_code", "Claude Code", None);
    let conv = NormConversation {
        external_id: "p-1".into(),
        project_path: Some("/Users/lena/code/borrowed".into()),
        meta: json!({}),
        ..NormConversation::default()
    };
    store(
        &env,
        &cc,
        "claude_code",
        &conv,
        &[msg(
            "1",
            "user",
            "A borrowed laptop session about kestrels",
            T0 - DAY,
        )],
    );
    let prj: String = env
        .db
        .writer()
        .query_row(
            "SELECT id FROM projects WHERE path LIKE '%borrowed'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let p = write(&env, |tx, l| {
        not_mine::mark(tx, l, &Scope::parse(&prj).unwrap(), "user").unwrap()
    });
    assert_eq!((p.records, p.conversations), (1, 1));
    let note = system_entries(&env, "not_mine").pop().unwrap();
    assert!(note.contains("scope=project") && !note.contains("borrowed"));
    store(
        &env,
        &cc,
        "claude_code",
        &conv,
        &[msg(
            "2",
            "user",
            "More kestrels the next day",
            T0 - DAY + 5000,
        )],
    );
    assert_eq!(
        found(&env, "kestrels"),
        0,
        "new messages of the project arrive hidden"
    );
    verify_ok(&env);
}

#[test]
fn not_mine_and_a_hide_rule_do_not_undo_each_other() {
    let env = bare();
    let (_, theirs, _) = two_conversations(&env);
    let rule = write(&env, |tx, l| {
        exclude::add_rule(tx, l, "hide: title:Harbour speaker:assistant", "user", true).unwrap()
    });
    let (_, p) = apply_job(&env, &rule.id);
    assert_eq!(p.hidden, 25);
    let scope = Scope::parse(&theirs).unwrap();
    write(&env, |tx, l| not_mine::mark(tx, l, &scope, "user").unwrap());
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM records WHERE hidden_reason = 'not_mine'"
        ),
        50
    );
    // undo of "Not mine": what the rule hides stays hidden
    let u = write(&env, |tx, l| not_mine::undo(tx, l, &scope).unwrap());
    assert_eq!((u.restored_records, u.still_hidden), (25, 25));
    assert_eq!(
        num(
            &env,
            "SELECT count(*) FROM records WHERE hidden = 1 AND hidden_reason = 'exclusion'"
        ),
        25
    );
    assert_eq!(found(&env, "pelican"), 25);
    // and the other way round: marked again, the rule's entries brought back
    write(&env, |tx, l| not_mine::mark(tx, l, &scope, "user").unwrap());
    let back = write(&env, |tx, l| {
        exclude::set_enabled(tx, l, &rule.id, false).unwrap();
        exclude::bring_back(tx, &rule.id, 1000).unwrap()
    });
    assert_eq!((back.restored, back.still_hidden), (0, 25));
    assert_eq!(found(&env, "pelican"), 0);
    let u = write(&env, |tx, l| not_mine::undo(tx, l, &scope).unwrap());
    assert_eq!(u.restored_records, 50);
    assert_eq!(found(&env, "pelican"), 50);
    verify_ok(&env);
}

const SOLE: &str = "les_0000000000000000000000SOLE";
const SHARED: &str = "les_00000000000000000000SHARED";

#[test]
fn not_mine_retracts_what_was_derived_only_from_it() {
    let env = bare();
    let (_, theirs, mine) = two_conversations(&env);
    let rec = |conv: &str| -> String {
        env.db
            .writer()
            .query_row(
                "SELECT id FROM records WHERE conversation_id = ?1 ORDER BY position LIMIT 1",
                [conv],
                |r| r.get(0),
            )
            .unwrap()
    };
    let (r_theirs, r_mine) = (rec(&theirs), rec(&mine));
    {
        let w = env.db.writer();
        for (id, title) in [(SOLE, "Only theirs"), (SHARED, "Both")] {
            w.execute(
                "INSERT INTO lessons(id, title, rule, severity, confidence, created_at, updated_at, created_by)
                 VALUES (?1, ?2, 'Check the ferry times first.', 'low', 0.7, ?3, ?3, 'ai')",
                params![id, title, T0],
            )
            .unwrap();
        }
        w.execute(
            "INSERT INTO notes(id, title, slug, body_md, origin, created_at, updated_at, created_by)
             VALUES ('note_0000000000000000000HARBOUR', 'Harbour', 'harbour', 'Ferries.', 'generated', ?1, ?1, 'ai')",
            [T0],
        )
        .unwrap();
        for (kind, id, record) in [
            ("lesson", SOLE, &r_theirs),
            ("lesson", SHARED, &r_theirs),
            ("lesson", SHARED, &r_mine),
            ("note", "note_0000000000000000000HARBOUR", &r_theirs),
        ] {
            w.execute(
                "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![kind, id, record, T0],
            )
            .unwrap();
        }
    }
    let status = |id: &str| -> String {
        env.db
            .writer()
            .query_row("SELECT status FROM lessons WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .unwrap()
    };
    let scope = Scope::parse(&theirs).unwrap();
    let m = write(&env, |tx, l| not_mine::mark(tx, l, &scope, "user").unwrap());
    assert_eq!((m.retracted, m.notes_affected, m.rederive), (1, 1, 1));
    assert_eq!(status(SOLE), "archived");
    assert_eq!(status(SHARED), "active", "it has other evidence");
    assert_eq!(num(&env, "SELECT stale FROM notes"), 1);

    env.db
        .writer()
        .execute("UPDATE notes SET stale = 0", [])
        .unwrap();
    let u = write(&env, |tx, l| not_mine::undo(tx, l, &scope).unwrap());
    assert_eq!((u.restored_derived, u.notes_affected), (1, 1));
    assert_eq!(status(SOLE), "active");
    assert_eq!(
        num(&env, "SELECT stale FROM notes"),
        1,
        "written again with the records back"
    );
}

#[test]
fn the_not_mine_job_marks_and_undoes() {
    let env = bare();
    let (_, theirs, _) = two_conversations(&env);
    let scope = Scope::parse(&theirs).unwrap();
    for (undo, hidden) in [(false, 50), (true, 0)] {
        let job = {
            let w = env.db.writer();
            let id = not_mine::enqueue(&w, &scope, undo, T0).unwrap();
            let j = jobs::claim(&w, "test", T0).unwrap().unwrap();
            assert_eq!((j.kind.as_str(), j.priority), ("not_mine", 90));
            id
        };
        not_mine::run_job(&env.db, &env.clock, &job).unwrap();
        assert_eq!(jobs::get(&env.db.writer(), &job).unwrap().status, "done");
        assert_eq!(
            num(&env, "SELECT count(*) FROM records WHERE hidden = 1"),
            hidden
        );
    }
    verify_ok(&env);
}

#[test]
fn preview_counts_text_rules_on_a_sample() {
    let env = bare();
    two_conversations(&env);
    let w = env.db.writer();
    let rule = exclude::parse(r"seal-only: text~/(?i)\bpelican\b/").unwrap();
    let exact = exclude::preview(&w, &rule).unwrap();
    assert_eq!(
        (exact.records, exact.conversations, exact.approximate),
        (50, 1, false)
    );
    // a sample of 10 of 54 records, scaled up and marked as "about"
    let about = exclude::preview_sampled(&w, &rule, 10).unwrap();
    assert!(about.approximate);
    assert!((30..=70).contains(&about.records), "{about:?}");
    assert!(about.sentence().contains("about "));
    // conditions the database can answer are never sampled
    let rule = exclude::parse("hide: speaker:assistant before:2026-11-30").unwrap();
    let p = exclude::preview_sampled(&w, &rule, 10).unwrap();
    assert_eq!((p.records, p.approximate), (27, false));
    let rule = exclude::parse("hide: speaker:assistant after:2026-11-30").unwrap();
    assert_eq!(exclude::preview(&w, &rule).unwrap().records, 0);
    let rule = exclude::parse("source:whatsapp").unwrap();
    assert_eq!(exclude::preview(&w, &rule).unwrap().records, 0);
}

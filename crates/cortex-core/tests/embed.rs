//! 04 S11 and 03 §9.3: the `embed` step over stored chunks with the fake provider — which chunks get a
//! vector, what is stored, the remote gate, the blocked state, a change of model, and the search.
//! (The Ollama provider and the vector helpers are unit-tested in `embed::ollama` and `embed`.)
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "tests"
)]

use cortex_core::chunks::chunk_pending;
use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::{set_setting, Db};
use cortex_core::embed::{
    self, active_set, compact_to_int8, context_head, dequantize, embed_pending, from_le_bytes,
    normalize, provider_from_settings, purge_retired, rechunk_report, run_job, search, search_text,
    sets, storage_advice, EmbedRun, Embedder, FakeEmbedder, ProviderError, SearchOpts,
};
use cortex_core::ids::new_id;
use cortex_core::ingest::chunk::{Cl100k, Tokens};
use cortex_core::ingest::run;
use cortex_core::jobs;
use cortex_core::ledger::Ledger;
use rusqlite::{params, Connection};
use serde_json::json;
use std::path::Path;

const T0: i64 = 1_796_115_600_000;
const DAY: i64 = 86_400_000;
const SESSION: &str = "9e0d3b7a-1111-4222-8333-444455556666";

/// A tokenizer that needs one token per character.
struct PerChar;
impl Tokens for PerChar {
    fn count(&self, text: &str) -> usize {
        text.chars().count()
    }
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

/// A user message long enough for several chunks.
fn tide_tables() -> String {
    (1..=70)
        .map(|i| {
            format!(
                "Harbour {i}: the tide table lists the spring flood, the neap ebb and the slack water \
                 before the ferry leaves the northern pier at dawn, and pilot number {i} signs it."
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// One more invented session next to the fixtures: two short turns with rare words and a long one.
fn extra_session() -> String {
    let line = |n: u32, role: &str, text: &str| {
        json!({
            "parentUuid": if n == 1 { None } else { Some(format!("9e0d3b7a-u-{:02}", n - 1)) },
            "isSidechain": false, "userType": "external", "cwd": "/Users/lena/code/atlas",
            "sessionId": SESSION, "version": "2.1.300", "gitBranch": "main", "type": role,
            "uuid": format!("9e0d3b7a-u-{n:02}"),
            "timestamp": format!("2026-03-05T09:00:{n:02}.000Z"),
            "message": if role == "user" {
                json!({"role": "user", "content": text})
            } else {
                json!({"id": format!("msg_9{n}"), "model": "claude-test-1", "role": "assistant",
                       "content": [{"type": "text", "text": text}]})
            },
        })
        .to_string()
    };
    [
        line(1, "user", "The lighthouse inventory still needs a quartz barometer and a brass sextant before the autumn storms."),
        line(2, "assistant", "Noted. The quartz barometer goes on the upper gallery shelf."),
        line(3, "user", &tide_tables()),
        line(4, "assistant", "The tide tables are filed under the harbour ledger."),
        json!({"type": "custom-title", "customTitle": "Lighthouse inventory", "sessionId": SESSION}).to_string(),
    ]
    .join("\n")
        + "\n"
}

/// A record with the Claude Code fixtures and the extra session imported and chunked.
fn chunked() -> (tempfile::TempDir, Db, Cl100k, TestClock) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("projects");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ingest/claude_code/projects"),
        &root,
    );
    std::fs::write(
        root.join("-Users-lena-code-atlas/s9_lighthouse.jsonl"),
        extra_session(),
    )
    .unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    let id = {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
        let id = jobs::enqueue(
            &w,
            "import_source",
            &json!({"root": root}),
            jobs::prio::USER_IMPORT,
            Some("import:claude_code"),
            T0,
        )
        .unwrap();
        jobs::claim(&w, "test", T0).unwrap().unwrap();
        id
    };
    run::run_backlog(&db, &clock, &id).unwrap();
    let tok = Cl100k::new().unwrap();
    {
        let w = db.writer();
        let st = chunk_pending(&w, &tok, 10_000).unwrap();
        assert_eq!(st.remaining, 0);
        assert!(
            st.chunks > st.records,
            "the long message has several chunks"
        );
    }
    (dir, db, tok, clock)
}

fn n(conn: &Connection, sql: &str) -> u64 {
    u64::try_from(conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap()).unwrap()
}

/// Chunks the speaker rule lets through: visible, long enough, and not machine output — unless it is
/// an error (the import already marks failed tool results as `error`).
const SPEAKING: &str = "SELECT count(*) FROM chunks c JOIN records r ON r.id = c.record_id \
    WHERE c.token_count >= 4 AND r.is_current = 1 AND r.hidden = 0 \
      AND (r.speaker <> 'machine' OR r.kind IS 'error')";
/// Plain machine output, long enough to embed.
const MACHINE: &str = "SELECT count(*) FROM chunks c JOIN records r ON r.id = c.record_id \
    WHERE c.token_count >= 4 AND r.is_current = 1 AND r.hidden = 0 \
      AND r.speaker = 'machine' AND r.kind IS NOT 'error'";

fn add_space(conn: &Connection, name: &str, access: &str, sealed: bool) -> String {
    let id = new_id("spc");
    conn.execute(
        "INSERT INTO spaces(id, name, slug, color, ai_access, sealed, created_by, created_at) \
         VALUES (?1, ?2, ?2, '#AABBCC', ?3, ?4, 'test', ?5)",
        params![id, name, access, sealed, T0],
    )
    .unwrap();
    id
}

/// Text chunks that belong to no record (as lessons will have them).
fn add_lesson_chunks(conn: &Connection, count: usize) {
    for i in 0..count {
        let text = format!(
            "Lesson {i}: always rebase the feature branch before the nightly build number {i}."
        );
        conn.execute(
            "INSERT INTO chunks(id, owner_type, owner_id, idx, start_char, end_char, text, token_count) \
             VALUES (?1, 'lesson', ?2, 0, 0, ?3, ?4, 16)",
            params![
                new_id("chk"),
                format!("les_{i:04}"),
                i64::try_from(text.chars().count()).unwrap(),
                text
            ],
        )
        .unwrap();
    }
}

/// What the step has to send for every chunk it may embed: head + text, by chunk number.
fn expected_inputs(conn: &Connection, tok: &dyn Tokens) -> Vec<(i64, String)> {
    let mut st = conn
        .prepare(
            "SELECT c.num, substr(r.text, c.start_char + 1, c.end_char - c.start_char), cv.title, r.speaker, p.name \
               FROM chunks c JOIN records r ON r.id = c.record_id \
               LEFT JOIN conversations cv ON cv.id = r.conversation_id \
               LEFT JOIN projects p ON p.id = coalesce(r.project_id, cv.project_id) \
              WHERE c.embed_status = 'done' ORDER BY c.num",
        )
        .unwrap();
    st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    })
    .unwrap()
    .map(|row| {
        let (num, text, title, speaker, project) = row.unwrap();
        let head = context_head(title.as_deref(), Some(&speaker), project.as_deref(), tok);
        (num, format!("{head}{text}"))
    })
    .collect()
}

#[test]
fn without_a_provider_the_work_is_blocked_and_nothing_changes() {
    let (_dir, db, tok, clock) = chunked();
    let pending = n(
        &db.writer(),
        "SELECT count(*) FROM chunks WHERE embed_status = 'pending'",
    );
    assert!(pending > 0);

    let st = embed_pending(&db, &clock, &EmbedRun::new(None, &tok)).unwrap();
    assert_eq!(st.blocked.as_deref(), Some("no_embedding_provider"));
    assert_eq!((st.embedded, st.remaining, st.set_id), (0, pending, None));
    {
        let w = db.writer();
        assert_eq!(
            n(
                &w,
                "SELECT count(*) FROM chunks WHERE embed_status = 'pending'"
            ),
            pending
        );
        assert_eq!(n(&w, "SELECT count(*) FROM embedding_sets"), 0);
        assert_eq!(n(&w, "SELECT count(*) FROM chunk_vectors"), 0);
        assert!(provider_from_settings(&w).unwrap().is_none());
    }

    // as a job: it waits in state blocked with the reason, and runs once a provider is there
    let job = {
        let w = db.writer();
        jobs::enqueue(
            &w,
            "embed",
            &json!({}),
            embed::PRIORITY,
            Some("embed"),
            clock.now_ms(),
        )
        .unwrap();
        jobs::claim(&w, "test", clock.now_ms()).unwrap().unwrap().id
    };
    // exactly as the service will call it: the provider comes from the settings (none here)
    let provider = provider_from_settings(&db.writer()).unwrap();
    run_job(&db, &clock, &job, provider.as_deref(), &tok).unwrap();
    {
        let w = db.writer();
        let j = jobs::get(&w, &job).unwrap();
        assert_eq!(j.status, "blocked");
        assert_eq!(j.error_code.as_deref(), Some("no_embedding_provider"));
        jobs::set_state(&w, &job, "resume").unwrap();
        assert_eq!(
            jobs::claim(&w, "test", clock.now_ms()).unwrap().unwrap().id,
            job
        );
    }
    let fake = FakeEmbedder::new("fake-a", 256);
    let detail = run_job(&db, &clock, &job, Some(&fake), &tok).unwrap();
    let w = db.writer();
    let j = jobs::get(&w, &job).unwrap();
    assert_eq!(j.status, "done");
    assert!((j.progress - 1.0).abs() < f64::EPSILON);
    assert_eq!(detail["embedded"], json!(n(&w, SPEAKING)));
    assert_eq!(detail["remaining"], json!(0));
    assert_eq!(
        n(
            &w,
            "SELECT count(*) FROM chunks WHERE embed_status = 'pending'"
        ),
        0
    );
}

#[test]
fn pending_chunks_get_vectors_by_the_speaker_rule() {
    let (_dir, db, tok, clock) = chunked();
    let (speaking, machine, short) = {
        let w = db.writer();
        (
            n(&w, SPEAKING),
            n(&w, MACHINE),
            n(&w, "SELECT count(*) FROM chunks WHERE token_count < 4"),
        )
    };
    assert!(
        speaking > 5 && machine > 0,
        "{speaking} speaking, {machine} machine chunks"
    );

    let fake =
        FakeEmbedder::new("fake-a", 256).with_prefixes("search_document: ", "search_query: ");
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    assert_eq!(st.embedded, speaking);
    assert_eq!(st.todo, speaking);
    assert_eq!(st.skipped_machine, machine);
    assert_eq!(
        (st.failed, st.held_local, st.held_outbound, st.remaining),
        (0, 0, 0, 0)
    );
    assert!(st.exhausted && !st.switched && st.blocked.is_none() && st.provider_error.is_none());

    let w = db.writer();
    // the set: active at once, named after provider and model
    let set = active_set(&w).unwrap().unwrap();
    assert_eq!(st.set_id, Some(set.id));
    assert_eq!(
        (set.provider.as_str(), set.model.as_str(), set.dim),
        ("fake", "fake-a", 256)
    );
    assert_eq!(set.doc_prefix.as_deref(), Some("search_document: "));
    assert_eq!(set.query_prefix.as_deref(), Some("search_query: "));
    assert_eq!(u64::try_from(set.chunk_count).unwrap(), speaking);
    assert_eq!(sets(&w).unwrap().len(), 1);

    // statuses: done for what speaks, skipped for machine output and for too short chunks
    assert_eq!(
        n(
            &w,
            "SELECT count(*) FROM chunks WHERE embed_status = 'done'"
        ),
        speaking
    );
    assert_eq!(
        n(
            &w,
            "SELECT count(*) FROM chunks WHERE embed_status = 'skipped'"
        ),
        machine + short
    );
    assert_eq!(
        n(
            &w,
            "SELECT count(*) FROM chunks WHERE embed_status IN ('pending', 'failed')"
        ),
        0
    );
    assert_eq!(
        n(&w, "SELECT count(*) FROM chunks c JOIN records r ON r.id = c.record_id \
               WHERE r.speaker = 'machine' AND r.kind IS NOT 'error' AND c.embed_status <> 'skipped'"),
        0
    );
    // … except machine errors, which the import already knows
    let errors = n(&w, "SELECT count(*) FROM chunks c JOIN records r ON r.id = c.record_id \
                        WHERE r.speaker = 'machine' AND r.kind = 'error' AND c.embed_status = 'done'");
    assert!(errors >= 1);
    assert_eq!(
        n(&w, &format!("SELECT count(*) FROM chunks WHERE embed_status = 'done' AND embedded_set IS NOT {}", set.id)),
        0
    );
    assert_eq!(n(&w, "SELECT count(*) FROM chunk_vectors"), speaking);

    // what was sent: prefix + head + chunk text, nothing of it stored with the chunk
    let expected = expected_inputs(&w, &tok);
    assert_eq!(u64::try_from(expected.len()).unwrap(), speaking);
    let inputs: Vec<String> = fake.calls().into_iter().flatten().collect();
    assert_eq!(
        inputs,
        expected
            .iter()
            .map(|(_, input)| format!("search_document: {input}"))
            .collect::<Vec<_>>()
    );
    assert!(
        inputs
            .iter()
            .any(|s| s.starts_with("search_document: Lighthouse inventory · user · ")),
        "{:?}",
        inputs
            .iter()
            .map(|s| s.lines().next().unwrap_or_default().to_string())
            .collect::<Vec<_>>()
    );
    assert!(inputs
        .iter()
        .any(|s| s.contains("Atlas sync merge bug · assistant")));
    for s in &inputs {
        let head = s
            .strip_prefix("search_document: ")
            .unwrap()
            .lines()
            .next()
            .unwrap();
        assert!(tok.count(&format!("{head}\n")) <= 40, "{head}");
    }
    assert_eq!(
        n(
            &w,
            "SELECT count(*) FROM chunks WHERE record_id IS NOT NULL AND text IS NOT NULL"
        ),
        0
    );

    // stored bytes: little-endian f32 of the unit vector, and the int8 form next to it
    for (num, input) in &expected {
        let (f32_bytes, i8_bytes, scale): (Vec<u8>, Vec<u8>, f64) = w
            .query_row(
                "SELECT v_f32, v_i8, scale FROM chunk_vectors WHERE set_id = ?1 AND chunk_num = ?2",
                params![set.id, num],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        let mut want = fake.vector(&format!("search_document: {input}"));
        assert!(normalize(&mut want));
        assert_eq!(f32_bytes.len(), 256 * 4);
        assert_eq!(f32_bytes[..4], want[0].to_le_bytes());
        let stored = from_le_bytes(&f32_bytes).unwrap();
        assert_eq!(stored, want);
        let length: f32 = stored.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((length - 1.0).abs() < 1e-5);
        assert_eq!(i8_bytes.len(), 256);
        #[allow(clippy::cast_possible_truncation, reason = "test")]
        let approx = dequantize(&i8_bytes, scale as f32);
        assert!(embed::cosine(&approx, &want) > 0.99);
    }

    // a second run has nothing to do and calls nobody
    drop(w);
    let calls = fake.calls().len();
    let again = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    assert_eq!(
        (
            again.embedded,
            again.todo,
            again.skipped_machine,
            again.batches
        ),
        (0, 0, 0, 0)
    );
    assert_eq!(fake.calls().len(), calls);
}

#[test]
fn machine_output_is_embedded_for_errors_or_when_the_setting_is_on() {
    let (_dir, db, tok, clock) = chunked();
    let fake = FakeEmbedder::new("fake-a", 256);
    let first = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    let machine = first.skipped_machine;
    assert!(machine >= 2, "{machine}");

    // the pre-classification finds out that one machine record is an error
    let error_record: String = {
        let w = db.writer();
        let id: String = w
            .query_row(
                "SELECT r.id FROM records r JOIN chunks c ON c.record_id = r.id \
                  WHERE r.speaker = 'machine' AND r.kind IS NOT 'error' AND c.token_count >= 4 \
                    AND r.is_current = 1 AND r.hidden = 0 LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        w.execute("UPDATE records SET kind = 'error' WHERE id = ?1", [&id])
            .unwrap();
        id
    };
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    let of_error = {
        let w = db.writer();
        u64::try_from(
            w.query_row(
                "SELECT count(*) FROM chunks WHERE record_id = ?1 AND embed_status = 'done'",
                [&error_record],
                |r| r.get::<_, i64>(0),
            )
            .unwrap(),
        )
        .unwrap()
    };
    assert!(of_error >= 1);
    assert_eq!(
        (st.requeued, st.embedded, st.skipped_machine),
        (of_error, of_error, 0)
    );

    // the setting brings in the rest
    {
        let w = db.writer();
        set_setting(&w, "embed_machine_output", &json!(true), clock.now_ms()).unwrap();
    }
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    assert_eq!(st.requeued, machine - of_error);
    assert_eq!(st.embedded, machine - of_error);
    let w = db.writer();
    assert_eq!(
        n(
            &w,
            "SELECT count(*) FROM chunks WHERE embed_status = 'skipped' AND token_count >= 4"
        ),
        0
    );
    // too short stays skipped whatever the setting says
    assert_eq!(
        n(
            &w,
            "SELECT count(*) FROM chunks WHERE token_count < 4 AND embed_status <> 'skipped'"
        ),
        0
    );

    // switched off again: nothing new is skipped that is already done
    set_setting(&w, "embed_machine_output", &json!(false), clock.now_ms()).unwrap();
    drop(w);
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    assert_eq!((st.skipped_machine, st.requeued, st.embedded), (0, 0, 0));
}

#[test]
fn batches_hold_64_chunks_and_a_run_can_stop_and_go_on() {
    let (_dir, db, tok, clock) = chunked();
    let speaking = {
        let w = db.writer();
        add_lesson_chunks(&w, 200);
        // a text without a single word has no direction
        w.execute(
            "INSERT INTO chunks(id, owner_type, owner_id, idx, start_char, end_char, text, token_count) \
             VALUES (?1, 'lesson', 'les_void', 0, 0, 9, '… !!! ---', 6)",
            [new_id("chk")],
        )
        .unwrap();
        n(&w, SPEAKING)
    };
    let total = speaking + 201;
    let fake = FakeEmbedder::new("fake-a", 256);

    let mut run = EmbedRun::new(Some(&fake), &tok);
    run.max_batches = 1;
    let st = embed_pending(&db, &clock, &run).unwrap();
    assert_eq!((st.batches, st.embedded, st.todo), (1, 64, total));
    assert!(!st.exhausted);
    assert_eq!(st.remaining, total - 64);

    // the hook between batches can stop the run
    let stop_after_two = |s: &cortex_core::embed::EmbedStats| Ok(s.batches < 2);
    let mut run = EmbedRun::new(Some(&fake), &tok);
    run.between = Some(&stop_after_two);
    let st = embed_pending(&db, &clock, &run).unwrap();
    assert!(st.stopped && !st.exhausted);
    assert_eq!((st.batches, st.embedded), (2, 128));

    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    assert!(st.exhausted && !st.stopped);
    assert_eq!(st.embedded + st.failed, total - 64 - 128);
    assert_eq!((st.failed, st.remaining), (1, 0));

    let sizes: Vec<usize> = fake.calls().iter().map(Vec::len).collect();
    assert!(sizes.iter().all(|s| *s <= 64), "{sizes:?}");
    assert_eq!(
        sizes.iter().filter(|s| **s == 64).count(),
        sizes.len() - 1,
        "{sizes:?}"
    );
    assert_eq!(u64::try_from(sizes.iter().sum::<usize>()).unwrap(), total);

    let w = db.writer();
    assert_eq!(n(&w, "SELECT count(*) FROM chunk_vectors"), total - 1);
    assert_eq!(
        n(
            &w,
            "SELECT count(*) FROM chunks WHERE owner_id = 'les_void' AND embed_status = 'failed'"
        ),
        1
    );
    // chunks without a record are sent without a head
    assert!(fake
        .calls()
        .iter()
        .flatten()
        .any(|s| s.starts_with("Lesson 0: always rebase")));
    assert_eq!(
        u64::try_from(active_set(&w).unwrap().unwrap().chunk_count).unwrap(),
        total - 1
    );
}

#[test]
fn a_provider_that_fails_leaves_the_chunks_pending() {
    let (_dir, db, tok, clock) = chunked();
    let fake = FakeEmbedder::new("fake-a", 256);
    fake.fail_with(Some(ProviderError::transient("Ollama is not reachable")));
    let job = {
        let w = db.writer();
        jobs::enqueue(
            &w,
            "embed",
            &json!({}),
            embed::PRIORITY,
            Some("embed"),
            clock.now_ms(),
        )
        .unwrap();
        jobs::claim(&w, "test", clock.now_ms()).unwrap().unwrap().id
    };
    let detail = run_job(&db, &clock, &job, Some(&fake), &tok).unwrap();
    assert_eq!(detail["provider_error"]["transient"], json!(true));
    assert_eq!(detail["embedded"], json!(0));
    {
        let w = db.writer();
        let j = jobs::get(&w, &job).unwrap();
        assert_eq!(j.status, "retry_wait");
        assert_eq!(j.error_code.as_deref(), Some("E_EMBED_PROVIDER"));
        assert_eq!(n(&w, "SELECT count(*) FROM chunk_vectors"), 0);
        assert_eq!(
            n(
                &w,
                "SELECT count(*) FROM chunks WHERE embed_status = 'pending'"
            ),
            n(&w, SPEAKING)
        );
    }
    // a wrong set-up waits for the human instead of retrying
    fake.fail_with(Some(ProviderError::permanent(
        "Ollama answered 404: model not found",
    )));
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    assert_eq!(st.provider_error.map(|e| e.transient), Some(false));
    assert!(!st.exhausted);
    // healed: everything arrives
    fake.fail_with(None);
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    assert_eq!((st.remaining, st.provider_error), (0, None));
    assert!(st.embedded > 0);
}

#[test]
fn a_remote_provider_only_sees_spaces_open_to_all_ai() {
    let (_dir, db, tok, clock) = chunked();
    let remote = FakeEmbedder::new("fake-a", 256).remote();
    let allow = |_: &str| true;
    let speaking = n(&db.writer(), SPEAKING);

    // without the second check step nothing is sent at all
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&remote), &tok)).unwrap();
    assert_eq!(st.blocked.as_deref(), Some("no_outbound_check"));
    assert_eq!(remote.calls().len(), 0);

    // records without a space count as local_only
    let mut run = EmbedRun::new(Some(&remote), &tok);
    run.outbound = Some(&allow);
    let st = embed_pending(&db, &clock, &run).unwrap();
    assert_eq!(
        (st.embedded, st.todo, st.remaining, st.held_local),
        (0, 0, 0, speaking)
    );
    assert_eq!(remote.calls().len(), 0);
    assert_eq!(n(&db.writer(), "SELECT count(*) FROM chunk_vectors"), 0);

    // sort the record: the lighthouse session into an open space, the merge bug into a local one,
    // the sub-agent session into a sealed one; one lighthouse record is in a sealed category
    let (open, lighthouse_open) = {
        let w = db.writer();
        let open = add_space(&w, "Business", "all", false);
        let local = add_space(&w, "Medical", "local_only", false);
        let closed = add_space(&w, "Diary", "all", true);
        let none = add_space(&w, "Private", "none", false);
        let in_title = |space: &str, title: &str| {
            w.execute(
                "UPDATE records SET space_id = ?1 WHERE conversation_id IN \
                   (SELECT id FROM conversations WHERE title = ?2)",
                params![space, title],
            )
            .unwrap()
        };
        assert!(in_title(&open, "Lighthouse inventory") >= 4);
        assert!(in_title(&local, "Atlas sync merge bug") >= 2);
        let rest = w
            .execute(
                "UPDATE records SET space_id = ?1 WHERE space_id IS NULL AND num % 2 = 0",
                [&closed],
            )
            .unwrap();
        assert!(rest > 0);
        w.execute(
            "UPDATE records SET space_id = ?1 WHERE space_id IS NULL AND num % 3 = 0",
            [&none],
        )
        .unwrap();
        w.execute(
            "UPDATE records SET sealed_category = 'health' WHERE text LIKE 'Noted. The quartz barometer%'",
            [],
        )
        .unwrap();
        let lighthouse_open = n(
            &w,
            &format!(
                "SELECT count(*) FROM chunks c JOIN records r ON r.id = c.record_id \
                  WHERE r.space_id = '{open}' AND r.sealed_category IS NULL AND r.speaker <> 'machine' \
                    AND c.token_count >= 4"
            ),
        );
        (open, lighthouse_open)
    };
    assert!(lighthouse_open >= 3);

    // the second check step keeps one text here
    let no_sextant = |text: &str| !text.contains("sextant");
    let mut run = EmbedRun::new(Some(&remote), &tok);
    run.outbound = Some(&no_sextant);
    let st = embed_pending(&db, &clock, &run).unwrap();
    assert_eq!(st.embedded, lighthouse_open - 1);
    assert_eq!((st.held_outbound, st.remaining), (1, 1));
    assert_eq!(st.held_local, speaking - lighthouse_open);
    let sent: Vec<String> = remote.calls().into_iter().flatten().collect();
    assert_eq!(u64::try_from(sent.len()).unwrap(), lighthouse_open - 1);
    assert!(
        sent.iter()
            .all(|s| s.starts_with("Lighthouse inventory · ")),
        "{sent:?}"
    );
    assert!(!sent
        .iter()
        .any(|s| s.contains("sextant") || s.contains("Noted.")));
    {
        let w = db.writer();
        assert_eq!(
            n(
                &w,
                &format!(
                    "SELECT count(*) FROM chunk_vectors v JOIN chunks c ON c.num = v.chunk_num \
                   JOIN records r ON r.id = c.record_id \
                  WHERE r.space_id IS NOT '{open}' OR r.sealed_category IS NOT NULL"
                )
            ),
            0
        );
        // what was held is still pending, not failed or skipped
        assert_eq!(
            n(
                &w,
                "SELECT count(*) FROM chunks WHERE embed_status = 'pending'"
            ),
            speaking - st.embedded
        );
    }

    // the same model on this Mac may see everything
    let local = FakeEmbedder::new("fake-a", 256);
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&local), &tok)).unwrap();
    assert_eq!(
        (st.embedded, st.held_local, st.remaining),
        (speaking - (lighthouse_open - 1), 0, 0)
    );
    assert_eq!(sets(&db.writer()).unwrap().len(), 1);
}

#[test]
fn a_new_model_fills_a_new_set_and_takes_over_when_it_is_complete() {
    let (_dir, db, tok, clock) = chunked();
    let total = {
        let w = db.writer();
        add_lesson_chunks(&w, 100);
        n(&w, SPEAKING) + 100
    };
    let old = FakeEmbedder::new("fake-a", 256);
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&old), &tok)).unwrap();
    assert_eq!(st.embedded, total);
    let old_set = active_set(&db.writer()).unwrap().unwrap();

    // the tokenizer of the new model: do the chunks still fit? (nothing is changed)
    {
        let w = db.writer();
        let same = rechunk_report(&w, &tok).unwrap();
        assert_eq!((same.affected(), same.chunks_over), (0, 0));
        assert_eq!(
            same.chunks,
            n(
                &w,
                "SELECT count(*) FROM chunks WHERE record_id IS NOT NULL"
            )
        );
        // a tokenizer that needs one token per character: the chunks of the long message are too big
        let wide = rechunk_report(&w, &PerChar).unwrap();
        let long_chunks = n(&w, "SELECT count(*) FROM chunks WHERE record_id IS NOT NULL AND end_char - start_char > 920");
        assert!(long_chunks >= 2);
        assert_eq!(wide.chunks_over, long_chunks);
        assert_eq!(
            wide.affected(),
            1,
            "all of them belong to the one long record"
        );
        assert_eq!(
            n(
                &w,
                "SELECT count(*) FROM chunks WHERE embed_status = 'done'"
            ),
            total
        );
    }

    // first batch of the new model: a building set, search stays on the old one
    let new = FakeEmbedder::new("fake-b", 384);
    let mut run = EmbedRun::new(Some(&new), &tok);
    run.max_batches = 1;
    let st = embed_pending(&db, &clock, &run).unwrap();
    assert_eq!(
        (st.embedded, st.todo, st.remaining),
        (64, total, total - 64)
    );
    assert!(!st.switched);
    {
        let w = db.writer();
        let all = sets(&w).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].status.as_str(), all[1].status.as_str()),
            ("active", "building")
        );
        assert_eq!(
            (all[1].model.as_str(), all[1].dim, all[1].chunk_count),
            ("fake-b", 384, 64)
        );
        assert_eq!(active_set(&w).unwrap().unwrap().id, old_set.id);
        assert_eq!(
            n(
                &w,
                &format!(
                    "SELECT count(*) FROM chunk_vectors WHERE set_id = {}",
                    old_set.id
                )
            ),
            total
        );
        let opts = SearchOpts::default();
        assert!(search_text(&w, &new, "quartz barometer", &opts)
            .unwrap()
            .is_none());
        let hits = search_text(&w, &old, "quartz barometer", &opts)
            .unwrap()
            .unwrap();
        assert_eq!(u64::try_from(hits.len()).unwrap(), 50.min(total));
        // every chunk is still done; nothing went back to pending
        assert_eq!(
            n(
                &w,
                "SELECT count(*) FROM chunks WHERE embed_status = 'done'"
            ),
            total
        );
    }

    // the rest: complete, so the sets change places; the old vectors stay for now
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&new), &tok)).unwrap();
    assert_eq!((st.embedded, st.remaining), (total - 64, 0));
    assert!(st.switched && st.exhausted);
    let new_set = {
        let w = db.writer();
        let all = sets(&w).unwrap();
        assert_eq!(
            (all[0].status.as_str(), all[1].status.as_str()),
            ("retired", "active")
        );
        let new_set = active_set(&w).unwrap().unwrap();
        assert_eq!(
            (
                new_set.model.as_str(),
                u64::try_from(new_set.chunk_count).unwrap()
            ),
            ("fake-b", total)
        );
        assert_eq!(
            n(
                &w,
                &format!(
                    "SELECT count(*) FROM chunk_vectors WHERE set_id = {}",
                    old_set.id
                )
            ),
            total
        );
        assert_eq!(
            n(
                &w,
                &format!(
                    "SELECT count(*) FROM chunk_vectors WHERE set_id = {}",
                    new_set.id
                )
            ),
            total
        );
        assert_eq!(
            n(
                &w,
                &format!(
                    "SELECT count(*) FROM chunks WHERE embed_status = 'done' AND embedded_set = {}",
                    new_set.id
                )
            ),
            total
        );
        assert_eq!(
            n(&w, &format!("SELECT count(*) FROM chunk_vectors WHERE set_id = {} AND length(v_f32) = 384 * 4 AND length(v_i8) = 384", new_set.id)),
            total
        );
        let opts = SearchOpts::default();
        assert!(search_text(&w, &old, "quartz barometer", &opts)
            .unwrap()
            .is_none());
        let hits = search_text(&w, &new, "quartz barometer brass sextant", &opts)
            .unwrap()
            .unwrap();
        assert!(hits[0].score > hits[1].score);
        let first: String = w
            .query_row(
                "SELECT text FROM records WHERE id = ?1",
                [&hits[0].owner_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(first.contains("brass sextant"), "{first}");
        new_set
    };

    // nothing more to do with the new model
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&new), &tok)).unwrap();
    assert_eq!((st.embedded, st.todo, st.switched), (0, 0, false));

    // the old vectors go seven days after the change
    let w = db.writer();
    assert_eq!(purge_retired(&w, clock.now_ms() + 6 * DAY).unwrap(), 0);
    assert_eq!(
        purge_retired(&w, clock.now_ms() + 7 * DAY + 1000).unwrap(),
        total
    );
    assert_eq!(
        n(
            &w,
            &format!(
                "SELECT count(*) FROM chunk_vectors WHERE set_id = {}",
                old_set.id
            )
        ),
        0
    );
    assert_eq!(
        n(
            &w,
            &format!(
                "SELECT count(*) FROM chunk_vectors WHERE set_id = {}",
                new_set.id
            )
        ),
        total
    );
    assert_eq!(sets(&w).unwrap()[0].chunk_count, 0);
}

#[test]
fn a_half_built_set_is_given_up_when_the_model_changes_again() {
    let (_dir, db, tok, clock) = chunked();
    let total = {
        let w = db.writer();
        add_lesson_chunks(&w, 100);
        n(&w, SPEAKING) + 100
    };
    let a = FakeEmbedder::new("fake-a", 256);
    let b = FakeEmbedder::new("fake-b", 384);
    let c = FakeEmbedder::new("fake-c", 512);
    embed_pending(&db, &clock, &EmbedRun::new(Some(&a), &tok)).unwrap();
    let mut one = EmbedRun::new(Some(&b), &tok);
    one.max_batches = 1;
    embed_pending(&db, &clock, &one).unwrap();

    // a third model before the second is complete
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&c), &tok)).unwrap();
    assert_eq!((st.embedded, st.remaining), (total, 0));
    assert!(st.switched);
    let w = db.writer();
    let all = sets(&w).unwrap();
    assert_eq!(
        all.iter()
            .map(|s| (s.model.as_str(), s.status.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("fake-a", "retired"),
            ("fake-b", "retired"),
            ("fake-c", "active")
        ]
    );
    assert_eq!(
        n(
            &w,
            &format!(
                "SELECT count(*) FROM chunks WHERE embedded_set = {}",
                all[2].id
            )
        ),
        total
    );

    // going back to the first model starts a fresh set (its old vectors may be gone by then)
    drop(w);
    let mut one = EmbedRun::new(Some(&a), &tok);
    one.max_batches = 1;
    let st = embed_pending(&db, &clock, &one).unwrap();
    assert_eq!(st.embedded, 64);
    let w = db.writer();
    let all = sets(&w).unwrap();
    assert_eq!(all.len(), 4);
    assert_eq!(
        (all[3].model.as_str(), all[3].status.as_str()),
        ("fake-a", "building")
    );
    assert_eq!(active_set(&w).unwrap().unwrap().model, "fake-c");
}

#[test]
fn search_finds_the_chunk_with_the_words_of_the_query_first() {
    let (_dir, db, tok, clock) = chunked();
    let fake =
        FakeEmbedder::new("fake-a", 1024).with_prefixes("search_document: ", "search_query: ");
    {
        let w = db.writer();
        add_lesson_chunks(&w, 5);
    }
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    let total = st.embedded;
    let w = db.writer();
    let set = active_set(&w).unwrap().unwrap();
    let text_of = |owner: &str| -> String {
        w.query_row("SELECT text FROM records WHERE id = ?1", [owner], |r| {
            r.get(0)
        })
        .unwrap()
    };

    let hits = search_text(
        &w,
        &fake,
        "quartz barometer and brass sextant",
        &SearchOpts::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(u64::try_from(hits.len()).unwrap(), total.min(50));
    assert_eq!(hits[0].owner_type, "record");
    assert!(text_of(&hits[0].owner_id).starts_with("The lighthouse inventory still needs"));
    assert!(hits[1..3].iter().any(|h| h.owner_type == "record"
        && text_of(&h.owner_id).starts_with("Noted. The quartz barometer")));
    assert!(hits[0].chunk_id.starts_with("chk_") && hits[0].space_id.is_none());
    assert!(hits.windows(2).all(|p| p[0].score >= p[1].score));
    assert!(hits[0].score > 0.3 && hits[0].score <= 1.0);

    let hits = search_text(
        &w,
        &fake,
        "why does sync drop the last row",
        &SearchOpts::default(),
    )
    .unwrap()
    .unwrap();
    assert!(text_of(&hits[0].owner_id).starts_with("Why does sync drop the last row"));

    // k and the similarity floor
    let top3 = SearchOpts {
        k: 3,
        ..SearchOpts::default()
    };
    let hits = search_text(
        &w,
        &fake,
        "rebase the feature branch before the nightly build",
        &top3,
    )
    .unwrap()
    .unwrap();
    assert_eq!(hits.len(), 3);
    assert!(hits.iter().all(|h| h.owner_type == "lesson"));
    let floor = SearchOpts {
        min_sim: Some(0.35),
        ..SearchOpts::default()
    };
    let hits = search_text(&w, &fake, "quartz barometer and brass sextant", &floor)
        .unwrap()
        .unwrap();
    assert!((1..5).contains(&hits.len()), "{}", hits.len());
    assert!(hits.iter().all(|h| h.score >= 0.35));
    let none = SearchOpts {
        k: 0,
        ..SearchOpts::default()
    };
    assert_eq!(
        search_text(&w, &fake, "quartz", &none)
            .unwrap()
            .unwrap()
            .len(),
        0
    );

    // only one kind of owner
    let lessons = SearchOpts {
        owner_type: Some("lesson"),
        ..SearchOpts::default()
    };
    let hits = search_text(&w, &fake, "quartz barometer", &lessons)
        .unwrap()
        .unwrap();
    assert_eq!(hits.len(), 5);

    // the space filter is applied before ranking
    let space = add_space(&w, "Business", "all", false);
    w.execute(
        "UPDATE records SET space_id = ?1 WHERE conversation_id IN \
           (SELECT id FROM conversations WHERE title = 'Lighthouse inventory')",
        [&space],
    )
    .unwrap();
    let only = [space.as_str()];
    let in_space = SearchOpts {
        k: 2,
        spaces: Some(&only),
        ..SearchOpts::default()
    };
    let hits = search_text(&w, &fake, "why does sync drop the last row", &in_space)
        .unwrap()
        .unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits
        .iter()
        .all(|h| h.space_id.as_deref() == Some(space.as_str())));
    let unsorted = [""];
    let outside = SearchOpts {
        spaces: Some(&unsorted),
        ..SearchOpts::default()
    };
    let hits = search_text(&w, &fake, "quartz barometer and brass sextant", &outside)
        .unwrap()
        .unwrap();
    assert!(hits.len() > 1);
    assert!(hits.iter().all(|h| h.space_id.is_none()));
    assert!(hits
        .iter()
        .all(|h| h.owner_type != "record" || !text_of(&h.owner_id).contains("quartz")));

    // a hidden record is not found any more
    w.execute(
        "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE text LIKE 'The lighthouse inventory still needs%'",
        [],
    )
    .unwrap();
    let hits = search_text(
        &w,
        &fake,
        "quartz barometer and brass sextant",
        &SearchOpts::default(),
    )
    .unwrap()
    .unwrap();
    assert!(text_of(&hits[0].owner_id).starts_with("Noted. The quartz barometer"));

    // the plain function: a vector of the wrong length is refused, one without direction finds nothing
    assert!(search(&w, &set, &[1.0; 8], &SearchOpts::default()).is_err());
    assert_eq!(
        search(&w, &set, &[0.0; 1024], &SearchOpts::default())
            .unwrap()
            .len(),
        0
    );
    // a provider that fails means: no vector channel
    fake.fail_with(Some(ProviderError::transient("down")));
    assert!(search_text(&w, &fake, "quartz", &SearchOpts::default())
        .unwrap()
        .is_none());
}

#[test]
fn int8_storage_keeps_no_f32_and_search_still_works() {
    let (_dir, db, tok, clock) = chunked();
    let fake = FakeEmbedder::new("fake-a", 256);
    let first_hit = |w: &Connection| -> String {
        let hits = search_text(
            w,
            &fake,
            "quartz barometer and brass sextant",
            &SearchOpts::default(),
        )
        .unwrap()
        .unwrap();
        w.query_row(
            "SELECT text FROM records WHERE id = ?1",
            [&hits[0].owner_id],
            |r| r.get(0),
        )
        .unwrap()
    };

    // default: both forms
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    let total = st.embedded;
    {
        let w = db.writer();
        let advice = storage_advice(&w).unwrap();
        assert_eq!((advice.vectors, advice.with_f32), (total, total));
        assert!(!advice.int8_only && !advice.suggest_int8);
        assert!(first_hit(&w).starts_with("The lighthouse inventory still needs"));

        // the human chooses int8: the f32 form goes, search stays
        set_setting(&w, "embedding_storage", &json!("int8"), clock.now_ms()).unwrap();
        assert_eq!(compact_to_int8(&w).unwrap(), total);
        assert_eq!(compact_to_int8(&w).unwrap(), 0);
        let advice = storage_advice(&w).unwrap();
        assert_eq!((advice.vectors, advice.with_f32), (total, 0));
        assert!(advice.int8_only && !advice.suggest_int8);
        assert!(first_hit(&w).starts_with("The lighthouse inventory still needs"));
        add_lesson_chunks(&w, 3);
    }

    // new vectors are stored without f32 from now on
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    assert_eq!(st.embedded, 3);
    let w = db.writer();
    assert_eq!(
        n(
            &w,
            "SELECT count(*) FROM chunk_vectors WHERE v_f32 IS NULL AND length(v_i8) = 256"
        ),
        total + 3
    );
    assert!(first_hit(&w).starts_with("The lighthouse inventory still needs"));
}

/// A provider that pauses the job the moment it is called — which only works because the database is
/// free during the call.
struct Pausing<'a> {
    inner: FakeEmbedder,
    db: &'a Db,
    job: String,
}

impl Embedder for Pausing<'_> {
    fn provider(&self) -> &str {
        self.inner.provider()
    }
    fn model(&self) -> &str {
        self.inner.model()
    }
    fn dim(&self) -> usize {
        self.inner.dim()
    }
    fn is_remote(&self) -> bool {
        false
    }
    fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, ProviderError> {
        let w = self.db.writer();
        let _ = jobs::set_state(&w, &self.job, "pause");
        drop(w);
        self.inner.embed(inputs)
    }
}

#[test]
fn a_paused_job_stops_after_its_batch_and_goes_on_later() {
    let (_dir, db, tok, clock) = chunked();
    let total = {
        let w = db.writer();
        add_lesson_chunks(&w, 100);
        n(&w, SPEAKING) + 100
    };
    let job = {
        let w = db.writer();
        jobs::enqueue(
            &w,
            "embed",
            &json!({}),
            embed::PRIORITY,
            Some("embed"),
            clock.now_ms(),
        )
        .unwrap();
        jobs::claim(&w, "test", clock.now_ms()).unwrap().unwrap().id
    };
    let pausing = Pausing {
        inner: FakeEmbedder::new("fake-a", 256),
        db: &db,
        job: job.clone(),
    };
    let detail = run_job(&db, &clock, &job, Some(&pausing), &tok).unwrap();
    assert_eq!(detail["stopped"], json!(true));
    assert_eq!(detail["embedded"], json!(64));
    assert_eq!(detail["remaining"], json!(total - 64));
    {
        let w = db.writer();
        assert_eq!(jobs::get(&w, &job).unwrap().status, "paused");
        assert_eq!(n(&w, "SELECT count(*) FROM chunk_vectors"), 64);
        jobs::set_state(&w, &job, "resume").unwrap();
        jobs::claim(&w, "test", clock.now_ms()).unwrap().unwrap();
    }
    let fake = FakeEmbedder::new("fake-a", 256);
    let detail = run_job(&db, &clock, &job, Some(&fake), &tok).unwrap();
    assert_eq!(detail["embedded"], json!(total - 64));
    let w = db.writer();
    let j = jobs::get(&w, &job).unwrap();
    assert_eq!(j.status, "done");
    assert_eq!(j.progress_detail["remaining"], json!(0));
    assert_eq!(n(&w, "SELECT count(*) FROM chunk_vectors"), total);
}

#[test]
fn hidden_and_excluded_records_get_no_vector() {
    let (_dir, db, tok, clock) = chunked();
    let (speaking, kept_out) = {
        let w = db.writer();
        let speaking = n(&w, SPEAKING);
        let hidden = w
            .execute(
                "UPDATE records SET hidden = 1, hidden_reason = 'not_mine' WHERE conversation_id IN \
                   (SELECT id FROM conversations WHERE title = 'Atlas sync merge bug')",
                [],
            )
            .unwrap();
        assert!(hidden > 0);
        w.execute(
            "UPDATE records SET ai_excluded = 1 WHERE text LIKE 'The tide tables are filed%'",
            [],
        )
        .unwrap();
        let kept_out = n(
            &w,
            "SELECT count(*) FROM chunks c JOIN records r ON r.id = c.record_id \
              WHERE c.token_count >= 4 AND (r.speaker <> 'machine' OR r.kind IS 'error') \
                AND (r.hidden = 1 OR r.ai_excluded = 1)",
        );
        (speaking, kept_out)
    };
    assert!(kept_out >= 2);
    let fake = FakeEmbedder::new("fake-a", 256);
    let st = embed_pending(&db, &clock, &EmbedRun::new(Some(&fake), &tok)).unwrap();
    assert_eq!(st.embedded, speaking - kept_out);
    let w = db.writer();
    assert_eq!(
        n(
            &w,
            "SELECT count(*) FROM chunk_vectors v JOIN chunks c ON c.num = v.chunk_num \
                 JOIN records r ON r.id = c.record_id WHERE r.hidden = 1 OR r.ai_excluded = 1"
        ),
        0
    );
    assert!(!fake
        .calls()
        .iter()
        .flatten()
        .any(|s| s.contains("tide tables are filed")));
}

#[test]
fn the_provider_comes_from_the_settings_and_is_never_guessed() {
    let (_dir, db, _tok, clock) = chunked();
    let w = db.writer();
    let set = |v: serde_json::Value| {
        set_setting(&w, embed::step::PROVIDER_SETTING, &v, clock.now_ms()).unwrap();
    };
    assert!(provider_from_settings(&w).unwrap().is_none());
    set(json!({"kind": "none"}));
    assert!(provider_from_settings(&w).unwrap().is_none());
    set(json!({"kind": "something-else", "model": "x"}));
    assert!(provider_from_settings(&w).unwrap().is_none());

    set(json!({"kind": "ollama", "model": "nomic-embed-text"}));
    let p = provider_from_settings(&w).unwrap().unwrap();
    assert_eq!(
        (p.provider(), p.model(), p.dim(), p.is_remote()),
        ("ollama", "nomic-embed-text", 768, false)
    );
    assert_eq!(p.doc_prefix(), Some("search_document: "));

    set(json!({"kind": "ollama", "model": "bge-m3", "url": "http://192.168.1.20:11434"}));
    let p = provider_from_settings(&w).unwrap().unwrap();
    assert_eq!((p.dim(), p.is_remote(), p.doc_prefix()), (1024, true, None));

    set(json!({"kind": "ollama", "model": "unknown-model"}));
    assert!(provider_from_settings(&w).is_err());
    set(json!({"kind": "ollama", "model": "unknown-model", "dim": 512}));
    assert_eq!(provider_from_settings(&w).unwrap().unwrap().dim(), 512);
}

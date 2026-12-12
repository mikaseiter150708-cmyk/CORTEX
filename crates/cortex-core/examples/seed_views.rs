//! Fills a development record with invented rows for the pages Navigator → Spaces and Lab →
//! Directions (screenshots, trying the pages by hand). Everything is made up: the person "Lena",
//! her projects and her sentences exist only here. Never run it on a real record: it needs
//! `CORTEX_HOME` to be set and the key in a file (`CORTEX_KEY_SOURCE=file`).
//!
//! `CORTEX_HOME=target/t-home cargo run -p cortex-core --example seed_views`

use cortex_core::clock::{Clock, SystemClock};
use cortex_core::directions::store::{self, OutcomeDraft};
use cortex_core::ids::new_id;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::keys::KeySource;
use cortex_core::ledger::Ledger;
use cortex_core::spaces_view::{self, NewSpace};
use cortex_core::{record, Error, Record, Result};
use rusqlite::{params, Connection};

const DAY: i64 = 86_400_000;

/// One invented conversation: its records are stored the way an importer stores them.
fn talk(
    conn: &Connection,
    ledger: &Ledger<'_>,
    ext: &str,
    title: &str,
    days_ago: i64,
    lines: &[(&str, &str)],
) -> Result<(String, Vec<String>)> {
    let now = ledger.clock.now_ms();
    let source = record::ensure_source(conn, "claude_code", "Claude Code", None, now)?;
    let messages: Vec<NormMessage> = lines
        .iter()
        .zip(0i64..)
        .map(|((speaker, text), i)| NormMessage {
            external_id: format!("{ext}-{i}"),
            speaker: (*speaker).to_string(),
            author: if *speaker == "user" {
                "human"
            } else {
                "machine"
            }
            .to_string(),
            claimed_at_ms: Some(now - days_ago * DAY + i * 60_000),
            text: (*text).to_string(),
            ..NormMessage::default()
        })
        .collect();
    let conversation = NormConversation {
        external_id: ext.to_string(),
        title: Some(title.to_string()),
        ..NormConversation::default()
    };
    let stored = ingest::store_batch(
        conn,
        ledger,
        &source,
        "claude_code",
        "claude_code",
        &conversation,
        &messages,
        Capture::Import,
    )?;
    let id: String = conn.query_row(
        "SELECT id FROM conversations WHERE external_id = ?1",
        [ext],
        |r| r.get(0),
    )?;
    Ok((id, stored.ids))
}

/// A direction as the detection step stores it; the quote is the whole record.
#[allow(clippy::too_many_arguments, reason = "one argument per column")]
fn direction(
    conn: &Connection,
    statement: &str,
    kind: &str,
    record: &str,
    space: &str,
    project: Option<&str>,
    confidence: f64,
    now: i64,
) -> Result<String> {
    let id = new_id("dir");
    let (seq, chars): (i64, i64) = conn.query_row(
        "SELECT ledger_seq, char_count FROM records WHERE id = ?1",
        [record],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    conn.execute(
        "INSERT INTO directions(id, statement, kind, space_id, project_id, first_seq, first_record_id, status, \
           last_seen, created_at, updated_at, created_by, author, confidence) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'open', ?8, ?8, ?8, 'ai', 'human', ?9)",
        params![id, statement, kind, space, project, seq, record, now, confidence],
    )?;
    conn.execute(
        "INSERT INTO provenance(object_type, object_id, record_id, quote_start, quote_end, created_at) \
         VALUES ('direction', ?1, ?2, 0, ?3, ?4)",
        params![id, record, chars.max(1), now],
    )?;
    Ok(id)
}

#[allow(clippy::too_many_arguments, reason = "one argument per column")]
fn dead_end(
    conn: &Connection,
    statement: &str,
    reason: &str,
    kind: &str,
    record: &str,
    direction: Option<&str>,
    space: &str,
    now: i64,
) -> Result<()> {
    let id = new_id("dead");
    let (seq, chars): (i64, i64) = conn.query_row(
        "SELECT ledger_seq, char_count FROM records WHERE id = ?1",
        [record],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    conn.execute(
        "INSERT INTO dead_ends(id, statement, reason, direction_id, space_id, first_seq, created_at, updated_at, \
           created_by, kind, confidence) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, 'ai', ?8, 0.9)",
        params![id, statement, reason, direction, space, seq, now, kind],
    )?;
    conn.execute(
        "INSERT INTO provenance(object_type, object_id, record_id, quote_start, quote_end, created_at) \
         VALUES ('dead_end', ?1, ?2, 0, ?3, ?4)",
        params![id, record, chars.max(1), now],
    )?;
    Ok(())
}

fn outcome(
    conn: &Connection,
    ledger: &Ledger<'_>,
    direction: &str,
    result: &str,
    summary: &str,
) -> Result<()> {
    let draft = OutcomeDraft {
        direction_id: direction.to_string(),
        result: result.to_string(),
        summary: summary.to_string(),
        confidence: 1.0,
        evidence: Vec::new(),
    };
    store::record_outcome(
        conn,
        ledger,
        &draft,
        "user",
        "app",
        None,
        ledger.clock.now_ms(),
    )?;
    Ok(())
}

fn space(conn: &Connection, now: i64, name: &str, description: &str) -> Result<String> {
    let v = spaces_view::create(
        conn,
        now,
        &NewSpace {
            name: name.into(),
            description: Some(description.into()),
            ..NewSpace::default()
        },
    )?;
    Ok(v["id"].as_str().unwrap_or_default().to_string())
}

#[allow(clippy::too_many_lines, reason = "one list of invented rows")]
fn main() -> Result<()> {
    if std::env::var_os("CORTEX_HOME").is_none() {
        return Err(Error::Invalid(
            "set CORTEX_HOME to a development record".into(),
        ));
    }
    let clock = SystemClock;
    let rec = Record::open(None, &KeySource::File, &clock)?;
    let mut w = rec.db.writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let ledger = Ledger::load(&tx, &clock)?;
    let now = clock.now_ms();

    let business = space(&tx, now, "Business", "Unifolio: offers, pricing, clients")?;
    let writing = space(&tx, now, "Writing", "Thesis, essays, the blog")?;
    let building = space(&tx, now, "Building", "Code, tools, the home server")?;
    space(&tx, now, "Medical", "Knee rehab, appointments")?;

    let (c1, r1) = talk(
        &tx,
        &ledger,
        "seed-pricing",
        "Pricing call prep",
        52,
        &[
            ("user", "What if pricing were per seat instead of per project?"),
            ("assistant", "Per seat is easier to compare. A studio with five people would pay five seats."),
            ("user", "I think small studios churn because the first invoice comes too early."),
            ("user", "We tried a free tier in spring, it did not work: support cost more than it brought in."),
            ("user", "Next week I will call the three oldest clients and ask what they would pay."),
        ],
    )?;
    let (c2, r2) = talk(
        &tx,
        &ledger,
        "seed-thesis",
        "Thesis plan",
        208,
        &[
            (
                "user",
                "Could interviews replace the survey for chapter four?",
            ),
            (
                "assistant",
                "Eight interviews would give you depth; a survey gives you breadth.",
            ),
            (
                "user",
                "The survey for the thesis won't get enough answers, I drop it.",
            ),
            (
                "user",
                "Idea: publish the reading notes as a small weekly letter.",
            ),
        ],
    )?;
    let (c3, r3) = talk(
        &tx,
        &ledger,
        "seed-sync",
        "Sync prototype",
        17,
        &[
            (
                "user",
                "What if the notes came out directly as canvas files?",
            ),
            (
                "user",
                "I tried loading the embedding model directly in Rust, it crashes on Intel Macs.",
            ),
            (
                "user",
                "Maybe we should keep one vector clock per device and merge on wake.",
            ),
            (
                "assistant",
                "One clock per device works if devices never share an id.",
            ),
            ("user", "Why does the merge queue stall after a long sleep?"),
        ],
    )?;
    talk(
        &tx,
        &ledger,
        "seed-misc",
        "Odds and ends",
        3,
        &[
            ("user", "Remind me to renew the domain."),
            ("assistant", "Noted for the first of the month."),
        ],
    )?;
    spaces_view::move_to(
        &tx,
        now,
        "conversation",
        &c1,
        Some(&business),
        spaces_view::Opening::Confirmed,
    )?;
    spaces_view::move_to(
        &tx,
        now,
        "conversation",
        &c2,
        Some(&writing),
        spaces_view::Opening::Confirmed,
    )?;
    spaces_view::move_to(
        &tx,
        now,
        "conversation",
        &c3,
        Some(&building),
        spaces_view::Opening::Confirmed,
    )?;

    let seat = direction(
        &tx,
        "What if pricing were per seat instead of per project?",
        "hypothesis",
        &r1[0],
        &business,
        None,
        0.9,
        now,
    )?;
    direction(
        &tx,
        "Small studios churn because the first invoice comes too early.",
        "hypothesis",
        &r1[2],
        &business,
        None,
        0.82,
        now,
    )?;
    let calls = direction(
        &tx,
        "Call the three oldest clients and ask what they would pay.",
        "plan",
        &r1[4],
        &business,
        None,
        0.88,
        now,
    )?;
    let interviews = direction(
        &tx,
        "Could interviews replace the survey for chapter four?",
        "question",
        &r2[0],
        &writing,
        None,
        0.85,
        now,
    )?;
    direction(
        &tx,
        "Publish the reading notes as a small weekly letter.",
        "idea",
        &r2[3],
        &writing,
        None,
        0.35,
        now,
    )?;
    let canvas = direction(
        &tx,
        "Export the notes directly as canvas files.",
        "idea",
        &r3[0],
        &building,
        None,
        0.86,
        now,
    )?;
    let clocks = direction(
        &tx,
        "Keep one vector clock per device and merge on wake.",
        "idea",
        &r3[2],
        &building,
        None,
        0.84,
        now,
    )?;
    direction(
        &tx,
        "Why does the merge queue stall after a long sleep?",
        "question",
        &r3[4],
        &building,
        None,
        0.35,
        now,
    )?;

    dead_end(
        &tx,
        "A free tier for Unifolio",
        "Support cost more than the tier brought in.",
        "failed_attempt",
        &r1[3],
        Some(&seat),
        &business,
        now,
    )?;
    dead_end(
        &tx,
        "Survey for the thesis",
        "It won't get enough answers.",
        "abandoned_plan",
        &r2[2],
        None,
        &writing,
        now,
    )?;
    dead_end(
        &tx,
        "Loading the embedding model directly in Rust",
        "It crashes on Intel Macs.",
        "failed_attempt",
        &r3[1],
        None,
        &building,
        now,
    )?;

    outcome(
        &tx,
        &ledger,
        &seat,
        "implemented",
        "Two clients moved to seats as a trial.",
    )?;
    outcome(
        &tx,
        &ledger,
        &seat,
        "confirmed",
        "All three trial clients stayed on the per-seat offer.",
    )?;
    outcome(
        &tx,
        &ledger,
        &calls,
        "implemented",
        "Called all three. Two would pay more for seats.",
    )?;
    outcome(
        &tx,
        &ledger,
        &interviews,
        "confirmed",
        "The advisor accepted eight interviews.",
    )?;
    outcome(
        &tx,
        &ledger,
        &canvas,
        "dropped",
        "Nobody asked for it after the first week.",
    )?;
    outcome(
        &tx,
        &ledger,
        &clocks,
        "disproved",
        "Two devices shared an id after a restore.",
    )?;
    tx.commit()?;
    Ok(())
}

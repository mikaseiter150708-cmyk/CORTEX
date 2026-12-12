//! A living demo state for the phase-6 "alive" windows (rework L, D-087), on a development record
//! with the demo corpus (debug builds only, through `POST /api/p6l/demo`). Invented rows, written so
//! that the real code paths do the rest:
//!
//! * three new lessons, one older rule broken yesterday, a weak old rule that the consolidation
//!   archives (with its undo), AI reads that delivered lessons, two open conflicts, two quiet ideas
//!   (the forgotten ideas);
//! * a topic with a pause of more than 90 days (a comeback in Looking back);
//! * the Git and e-mail sources switched on (each switch an entry in the ledger), an invented repository
//!   with four commits of today and a mailbox with a DKIM-signed sent mail (key made here), read by
//!   the real importers — the Day view's tracks;
//! * a person (invented) who co-signs that mail's entry with an Ed25519 key made here;
//! * three quick captures (the documents track);
//! * AI use of today for the energy tiles;
//! * one invented app on the memory proxy, switched on, with today's numbers.
//!
//! Every invented name is marked as such; no model is called. The route then runs the No-AI
//! consolidation (bridges, archive, brief), the No-AI field classifier and the Range detectors.
#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::similar_names,
    clippy::doc_markdown,
    reason = "one invented day written out in order"
)]

use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ingest::{store_batch, Capture, NormConversation, NormMessage};
use crate::ledger::Ledger;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const DAY: i64 = 86_400_000;
const HOUR: i64 = 3_600_000;

/// Setting that marks a record as seeded (a second call does nothing).
pub const SEEDED: &str = "alive_demo.seeded_at";

/// The invented person's address (the "own" address of the mail and git imports).
pub const OWN: &str = "lena@atlas.example";

/// Local midnight of `now` in the record's zone.
fn day_start(conn: &Connection, now: i64) -> Result<i64> {
    let tz = crate::alive::tz_of(conn);
    let z = jiff::Timestamp::from_millisecond(now)
        .map_err(|e| Error::Invalid(e.to_string()))?
        .to_zoned_datetime(tz);
    Ok(z.start_of_day()
        .map_err(|e| Error::Invalid(e.to_string()))?
        .timestamp()
        .as_millisecond())
}

/// A time of today, `h` hours after midnight, never later than a minute before `now`.
fn today_at(start: i64, now: i64, h: f64) -> i64 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "hours of one day in milliseconds"
    )]
    let t = start + (h * HOUR as f64) as i64;
    t.min(now - 60_000)
}

fn rfc2822(conn: &Connection, at: i64) -> String {
    let tz = crate::alive::tz_of(conn);
    jiff::Timestamp::from_millisecond(at)
        .map(|t| {
            t.to_zoned_datetime(tz)
                .strftime("%a, %d %b %Y %H:%M:%S %z")
                .to_string()
        })
        .unwrap_or_default()
}

/// The invented repository with four commits of today (git runs with no global or system config).
fn repo(dir: &Path, conn: &Connection, times: &[i64]) -> Result<()> {
    if dir.join(".git").exists() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let git = |args: &[&str], at: Option<i64>| -> Result<()> {
        let mut c = Command::new("git");
        c.args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Lena (invented)")
            .env("GIT_AUTHOR_EMAIL", OWN)
            .env("GIT_COMMITTER_NAME", "Lena (invented)")
            .env("GIT_COMMITTER_EMAIL", OWN);
        if let Some(t) = at {
            let d = rfc2822(conn, t);
            c.env("GIT_AUTHOR_DATE", &d).env("GIT_COMMITTER_DATE", &d);
        }
        let out = c.output()?;
        if !out.status.success() {
            return Err(Error::Invalid(format!(
                "git {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr)
            )));
        }
        Ok(())
    };
    git(&["init", "-q", "-b", "main"], None)?;
    let steps = [
        (
            "src/places.ts",
            "export const places = []\n",
            "Load the places from the server",
        ),
        (
            "src/Map.tsx",
            "export function Map() { return null }\n",
            "Show the places as pins on the map",
        ),
        (
            "src/offline.ts",
            "export const queue: string[] = []\n",
            "Keep edits in a queue while offline",
        ),
        (
            "README.md",
            "# atlas-web (invented demo)\n",
            "Write down how the offline queue works",
        ),
    ];
    for ((file, body, msg), at) in steps.iter().zip(times) {
        let p = dir.join(file);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&p, body)?;
        git(&["add", file], None)?;
        git(&["commit", "-q", "-m", msg], Some(*at))?;
    }
    Ok(())
}

fn conversation(
    conn: &Connection,
    ledger: &Ledger<'_>,
    source: &str,
    kind: &str,
    family: &str,
    key: &str,
    title: &str,
    turns: &[(&str, &str, i64)],
) -> Result<String> {
    let conv = NormConversation {
        external_id: key.into(),
        title: Some(title.into()),
        meta: json!({"demo": true}),
        ..NormConversation::default()
    };
    let msgs: Vec<NormMessage> = turns
        .iter()
        .enumerate()
        .map(|(i, (who, text, at))| NormMessage {
            external_id: format!("{key}-{i}"),
            speaker: if *who == "user" { "user" } else { "assistant" }.into(),
            author: if *who == "user" { "human" } else { "machine" }.into(),
            claimed_at_ms: Some(*at),
            text: (*text).into(),
            ..NormMessage::default()
        })
        .collect();
    store_batch(
        conn,
        ledger,
        source,
        kind,
        family,
        &conv,
        &msgs,
        Capture::Import,
    )?;
    Ok(conn
        .query_row(
            "SELECT conversation_id FROM records WHERE source_id = ?1 AND external_id = ?2",
            params![source, format!("{key}-0#0")],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten()
        .unwrap_or_default())
}

/// Write the invented rows. `root`: the record's folder (the invented repository and the mail
/// archive go below it). Must run in a write transaction.
pub fn seed(conn: &Connection, ledger: &Ledger<'_>, root: &Path) -> Result<Value> {
    let now = ledger.clock.now_ms();
    if crate::db::get_setting(conn, SEEDED)?.is_some() {
        return Ok(json!({"seeded": false, "note": "the demo state is already there"}));
    }
    crate::db::set_setting(conn, SEEDED, &json!(now), now)?;
    let start = day_start(conn, now)?;
    let at = |h: f64| today_at(start, now, h);
    let mut out = json!({});

    // ---- lessons, reads, conflicts, ideas (the brief)
    let lessons = [
        (
            "Run a migration on a copy of the database first.",
            "high",
            2,
        ),
        (
            "Ask before starting a render that runs longer than ten minutes.",
            "med",
            1,
        ),
        (
            "Keep the offline queue's order when the network comes back.",
            "med",
            1,
        ),
    ];
    let mut ids = Vec::new();
    for (i, (rule, sev, n)) in lessons.iter().enumerate() {
        let id = new_id("les");
        conn.execute(
            "INSERT INTO lessons(id, title, rule, severity, confidence, times_corrected, created_at, updated_at, created_by) \
             VALUES (?1, ?2, ?2, ?3, 0.8, ?4, ?5, ?5, 'ai')",
            params![id, rule, sev, n, now - (3 + i64::try_from(i).unwrap_or(0)) * HOUR],
        )?;
        ids.push(id);
    }
    // an older rule, broken once before and delivered today without being broken again
    let old = new_id("les");
    conn.execute(
        "INSERT INTO lessons(id, title, rule, severity, confidence, times_violated, created_at, updated_at, created_by) \
         VALUES (?1, ?2, ?2, 'high', 0.9, 1, ?3, ?3, 'ai')",
        params![old, "Never push to main on a Friday evening.", now - 40 * DAY],
    )?;
    let broken = new_id("les");
    conn.execute(
        "INSERT INTO lessons(id, title, rule, severity, confidence, created_at, updated_at, created_by) \
         VALUES (?1, ?2, ?2, 'med', 0.8, ?3, ?3, 'ai')",
        params![broken, "Write the test before changing the parser.", now - 20 * DAY],
    )?;
    conn.execute(
        "INSERT INTO lesson_events(lesson_id, event, client, at) VALUES (?1, 'violated', 'codex', ?2)",
        params![broken, now - 5 * HOUR],
    )?;
    // a weak, never used rule: the consolidation archives it (and Settings → Memory can undo it)
    let weak = new_id("les");
    conn.execute(
        "INSERT INTO lessons(id, title, rule, severity, confidence, created_at, updated_at, created_by) \
         VALUES (?1, ?2, ?2, 'low', 0.4, ?3, ?3, 'ai')",
        params![weak, "Prefer tabs over spaces in old shell scripts.", now - 900 * DAY],
    )?;
    // 23 reads by three AIs in the last hours; the lessons went with them
    for (k, client) in ["claude-code"; 14]
        .iter()
        .chain(["codex"; 6].iter())
        .chain(["cursor"; 3].iter())
        .enumerate()
    {
        let rid = new_id("rcl");
        let k64 = i64::try_from(k).unwrap_or(0);
        conn.execute(
            "INSERT INTO recall_log(id, client, channel, tool, latency_ms, created_at, session_id) \
             VALUES (?1, ?2, 'mcp', 'recall', 40, ?3, ?4)",
            params![rid, client, now - (k64 + 1) * 9 * 60_000, format!("demo-session-{}", k64 / 4)],
        )?;
        let lesson = if k % 3 == 0 {
            &old
        } else {
            &ids[k % ids.len()]
        };
        conn.execute(
            "INSERT INTO recall_items(recall_id, rank, object_type, object_id, section, score, tokens) \
             VALUES (?1, 0, 'lesson', ?2, 'LESSONS', 0.9, 30)",
            params![rid, lesson],
        )?;
    }
    for (a, b) in [
        (
            "The sync runs every 5 minutes.",
            "The sync runs every 15 minutes.",
        ),
        (
            "The poster run is 4,000 copies.",
            "The poster run is 2,500 copies.",
        ),
    ] {
        conn.execute(
            "INSERT INTO inbox_items(id, kind, payload_json, created_at) VALUES (?1, 'conflict', ?2, ?3)",
            params![new_id("inb"), json!({"a": a, "b": b, "demo": true}).to_string(), now - 2 * HOUR],
        )?;
    }
    let first_seq: i64 = conn.query_row("SELECT min(seq) FROM ledger_entries", [], |r| r.get(0))?;
    for (statement, quiet) in [
        ("A local proxy could give every app the same memory.", 150),
        ("Print the yearly review as a small booklet.", 220),
    ] {
        conn.execute(
            "INSERT INTO directions(id, statement, kind, first_seq, strength, created_at, updated_at, created_by, last_seen) \
             VALUES (?1, ?2, 'idea', ?3, 0.7, ?4, ?4, 'ai', ?4)",
            params![new_id("dir"), statement, first_seq, now - quiet * DAY],
        )?;
    }

    // ---- thoughts far apart in time that share their words: the No-AI bridges of the night
    for (a, c) in [
        (
            "Bees remember landmarks to find the shortest route between flowers.",
            "Delivery vans could remember landmarks to find the shortest route between stops.",
        ),
        (
            "The printer wants the poster proofs on matte paper one week early.",
            "The app store wants the screenshot proofs on matte backgrounds one week early.",
        ),
        (
            "Sourdough starter sleeps in the cool cellar next to the old cider barrels.",
            "The backup server could sleep in the cool cellar next to the old cider barrels.",
        ),
    ] {
        for (text, age) in [(a, 210), (c, 6)] {
            conn.execute(
                "INSERT INTO directions(id, statement, kind, first_seq, strength, created_at, updated_at, created_by, last_seen) \
                 VALUES (?1, ?2, 'idea', ?3, 0.8, ?4, ?4, 'ai', ?5)",
                params![new_id("dir"), text, first_seq, now - age * DAY, now - 3 * DAY],
            )?;
        }
    }

    // ---- a comeback (Looking back): a topic, a pause of seven months, the topic again
    let src = crate::record::ensure_source(
        conn,
        "claude_code",
        "Claude Code",
        Some("/demo/pottery"),
        now,
    )?;
    let prj = new_id("prj");
    conn.execute(
        "INSERT INTO projects(id, name, slug, status, created_by, created_at) VALUES (?1, 'pottery', 'pottery-demo', 'active', 'user', ?2)",
        params![prj, now],
    )?;
    let ms = |y: i32, m: i8, d: i8| -> i64 {
        jiff::civil::date(i16::try_from(y).unwrap_or(2026), m, d)
            .at(10, 0, 0, 0)
            .to_zoned_datetime(crate::alive::tz_of(conn))
            .map_or(now, |z| z.timestamp().as_millisecond())
    };
    // a topic of its own before the corpus starts (December to February, twelve thoughts a month):
    // it stops at once when the corpus begins (a break), and comes back in October (a comeback)
    let fld = new_id("fld");
    conn.execute(
        "INSERT INTO folders(id, name, origin, created_by, created_at, updated_at) VALUES (?1, 'Pottery', 'user', 'user', ?2, ?2)",
        params![fld, now],
    )?;
    let lines = [
        "The kiln needs a slower ramp above 600 degrees.",
        "Glaze test: the blue cracks when the walls are thin.",
        "Bisque firing went well, no cracks this time.",
        "Wedging the clay longer keeps the air bubbles out.",
        "The new wheel head wobbles a little at high speed.",
        "Celadon looks grey under the studio lights.",
        "Trim the foot ring before the clay gets leather hard.",
        "A wider bowl needs a thicker base.",
        "Wax resist on the rim keeps the glaze from running.",
        "The second firing took nine hours this time.",
        "Reclaim the trimmings in a bucket with water.",
        "Write down every glaze recipe with its firing.",
    ];
    let months: [(i32, i8, usize); 4] =
        [(2025, 12, 12), (2026, 1, 12), (2026, 2, 12), (2026, 10, 4)];
    for (y, m, n) in months {
        let turns: Vec<(&str, &str, i64)> = (0..n)
            .map(|k| {
                let text = if y == 2026 && m == 10 {
                    [
                        "Back at the wheel: the clay is too dry after the long break.",
                        "The slow ramp from February still works.",
                        "New glaze test, thicker walls this time.",
                        "Pottery again on Sundays, it clears the head.",
                    ][k % 4]
                } else {
                    lines[k % lines.len()]
                };
                let d = i8::try_from(2 + 2 * k).unwrap_or(1).min(27);
                ("user", text, ms(y, m, d))
            })
            .collect();
        let c = conversation(
            conn,
            ledger,
            &src,
            "claude_code",
            "assistant",
            &format!("demo-pottery-{y}-{m}"),
            "Pottery notes (invented)",
            &turns,
        )?;
        conn.execute(
            "UPDATE records SET project_id = ?1 WHERE conversation_id = ?2",
            params![prj, c],
        )?;
        conn.execute(
            "INSERT INTO folder_membership(folder_id, object_type, object_id, is_primary, created_by, created_at) \
             VALUES (?1, 'conversation', ?2, 1, 'user', ?3)",
            params![fld, c, now],
        )?;
    }

    // ---- activity: Git and e-mail switched on (ledger entries), read by the real importers
    super::activity::set_enabled(conn, ledger, "git", true)?;
    super::activity::set_enabled(conn, ledger, "email", true)?;
    let repo_dir = root.join("demo").join("atlas-web");
    repo(&repo_dir, conn, &[at(9.2), at(11.6), at(14.1), at(16.4)])?;
    let g = super::activity::git::import(conn, ledger, &repo_dir, &[OWN.to_string()], &[])?;
    out["git"] = serde_json::to_value(&g).unwrap_or(Value::Null);

    let (der, txt) =
        cortex_verify::witness::dkim::test_keys(1024).map_err(|e| Error::Invalid(e.to_string()))?;
    let sent = format!(
        "From: Lena <{OWN}>\r\nTo: ann@print.example\r\nSubject: Poster print run\r\nDate: {}\r\nMessage-ID: <demo-sent-1@atlas.example>\r\n\r\nHello Ann, the run is 4,000 copies, matt paper.\r\n",
        rfc2822(conn, at(10.3))
    );
    let signed = cortex_verify::witness::dkim::sign(
        sent.as_bytes(),
        "atlas.example",
        "demo",
        &["from", "to", "subject", "date", "message-id"],
        &der,
    )
    .map_err(|e| Error::Invalid(e.to_string()))?;
    super::activity::mail::archive_key(conn, "atlas.example", "demo", &txt, now)?;
    let reply = format!(
        "From: Ann K <ann@print.example>\r\nTo: {OWN}\r\nSubject: Re: Poster print run\r\nDate: {}\r\nMessage-ID: <demo-reply-1@print.example>\r\n\r\nThanks, 4,000 on matt paper is fine.\r\n",
        rfc2822(conn, at(11.0))
    );
    let later = format!(
        "From: Lena <{OWN}>\r\nTo: ben@studio.example\r\nSubject: Map pins\r\nDate: {}\r\nMessage-ID: <demo-sent-2@atlas.example>\r\n\r\nBen, the pins load from the server now. Can you check the colours?\r\n",
        rfc2822(conn, at(15.2))
    );
    let own = vec![OWN.to_string()];
    let archive = root.join("witness").join("mail");
    let m = super::activity::mail::import_raw(
        conn,
        ledger,
        "demo/Mail (invented)",
        &[signed, reply.into_bytes(), later.into_bytes()],
        &super::activity::mail::MailImport {
            mailbox: Path::new("demo/Mail (invented)"),
            files: &[],
            own: &own,
            received_body: false,
            archive: Some(&archive),
        },
    )?;
    out["mail"] = serde_json::to_value(&m).unwrap_or(Value::Null);

    // ---- a co-signature on the signed mail's entry (an invented person, a key made here)
    let seq: i64 = conn.query_row(
        "SELECT r.ledger_seq FROM records r JOIN sources s ON s.id = r.source_id \
          WHERE s.kind = 'email' AND r.external_id = 'demo-sent-1@atlas.example#0'",
        [],
        |r| r.get(0),
    )?;
    let seed_bytes: [u8; 32] = {
        use sha2::Digest as _;
        sha2::Sha256::digest(format!("demo-witness-{now}").as_bytes()).into()
    };
    let pk = cortex_verify::witness::ed25519::public_key(&seed_bytes)
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let person = crate::witness::add_person(
        conn,
        "Mara K. (invented)",
        &hex::encode(pk),
        "met in person",
        now,
    )?;
    let hash: Vec<u8> = conn.query_row(
        "SELECT entry_hash FROM ledger_entries WHERE seq = ?1",
        [seq],
        |r| r.get(0),
    )?;
    let sig = cortex_verify::witness::ed25519::sign(&seed_bytes, &hash)
        .map_err(|e| Error::Invalid(e.to_string()))?;
    crate::witness::cosign(conn, seq, &person, &hex::encode(sig), now)?;
    out["witnessed_seq"] = json!(seq);

    // ---- a short chat and three quick captures of today (chats and documents tracks)
    let chat_src = crate::record::ensure_source(
        conn,
        "claude_code",
        "Claude Code",
        Some("/demo/atlas-web"),
        now,
    )?;
    conversation(
        conn,
        ledger,
        &chat_src,
        "claude_code",
        "assistant",
        "demo-today-chat",
        "Offline queue (invented)",
        &[
            ("user", "Why do edits get lost when the train goes into a tunnel?", at(8.7)),
            ("assistant", "The queue is cleared before the server confirms. Keep it until the answer arrives.", at(8.75)),
            ("user", "Then the order must stay the same when we send them again.", at(13.4)),
            ("assistant", "Yes: send them one by one, oldest first.", at(13.45)),
        ],
    )?;
    for line in [
        "Call the printer about the matt paper",
        "Idea: a small booklet of the year's notes",
        "Pins look crowded at zoom 12",
    ] {
        crate::alive::capture::capture(conn, ledger, None, line)?;
    }

    // ---- AI use of today (the energy tiles)
    let acc = |provider: &str, billing: &str| -> Result<String> {
        let id = new_id("acc");
        conn.execute(
            "INSERT INTO ai_accounts(id, provider, billing, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, provider, billing, now],
        )?;
        Ok(id)
    };
    let google = acc("google", "metered")?;
    let anthropic = acc("anthropic", "metered")?;
    let local = acc("ollama", "free_local")?;
    for (k, (a, model, ms)) in [
        (&google, "gemini-2.5-flash", 0),
        (&google, "gemini-2.5-flash", 0),
        (&anthropic, "claude-sonnet", 0),
        (&anthropic, "claude-sonnet", 0),
        (&anthropic, "claude-sonnet", 0),
        (&local, "qwen2.5:7b", 42_000),
    ]
    .iter()
    .enumerate()
    {
        conn.execute(
            "INSERT INTO ai_usage(account_id, step, model, tokens_in, tokens_out, cost_usd, at, duration_ms) \
             VALUES (?1, 'ask', ?2, 1800, 400, 0.01, ?3, ?4)",
            params![a, model, now - (i64::try_from(k).unwrap_or(0) + 1) * 20 * 60_000, ms],
        )?;
    }

    // ---- one invented app on the memory proxy
    {
        use sha2::Digest as _;
        let key_hash = sha2::Sha256::digest(format!("demo-proxy-{now}").as_bytes()).to_vec();
        conn.execute(
            "INSERT OR IGNORE INTO proxy_apps(slug, name, key_hash, upstream_kind, upstream_base, enabled, inject, store, created_at) \
             VALUES ('notes-app', 'Notes app (invented)', ?1, 'openai_compatible', 'http://127.0.0.1:11434/v1', 1, 1, 1, ?2)",
            params![key_hash, now],
        )?;
        let app: i64 = conn.query_row(
            "SELECT id FROM proxy_apps WHERE slug = 'notes-app'",
            [],
            |r| r.get(0),
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO proxy_stats(app_id, day, requests, injected, tokens_injected, recall_p50_ms, recall_p95_ms) \
             VALUES (?1, date('now'), 12, 9, 5400, 38, 91)",
            params![app],
        )?;
        crate::db::set_setting(conn, "proxy.enabled", &json!(true), now)?;
    }
    out["seeded"] = json!(true);
    Ok(out)
}

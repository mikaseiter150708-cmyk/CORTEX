//! Fills a **new** development record with an invented person's work for the screenshots and films
//! of phase 8: Studio (a selection about a sync design), Research (decisions and a dead end the web
//! runs into) and the Reader (three saved articles with highlights, margin notes and a Daily Review).
//! Everything is made up: "Noor", the app "Fieldbook" and every sentence exist only here; the web
//! pages are the invented fixtures of `scripts/fixtures/p8web` (`.example` domains, RFC 2606).
//! The record is written on a clock that starts 70 days ago. It refuses a record that already has
//! entries, and never runs without `CORTEX_HOME` and the key in a file (`CORTEX_KEY_SOURCE=file`).
//!
//! `CORTEX_HOME=<invented home> CORTEX_KEY_SOURCE=file CORTEX_WEB_FIXTURES=scripts/fixtures/p8web \
//!  cargo run -p cortex-core --example seed_p8_reader` (`CORTEX_SEED_NO_PROFILE=1`: no test profile;
//! the caller makes it through the service).
#![allow(clippy::too_many_lines, reason = "one demo record, written in order")]

use cortex_core::clock::{Clock, SystemClock, TestClock};
use cortex_core::ingest::chunk::Tokens;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::keys::KeySource;
use cortex_core::ledger::Ledger;
use cortex_core::research::web::FixtureWeb;
use cortex_core::selection::Selection;
use cortex_core::{reader, record, research, studio, Error, Record, Result};
use rusqlite::{params, Connection};
use serde_json::json;
use std::io::Write as _;

const DAY: i64 = 86_400_000;

struct Words;
impl Tokens for Words {
    fn count(&self, text: &str) -> usize {
        text.split_whitespace().count()
    }
}

fn write<T>(
    rec: &Record,
    clock: &dyn Clock,
    f: impl FnOnce(&Connection, &Ledger<'_>) -> Result<T>,
) -> Result<T> {
    let mut w = rec.db.writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let ledger = Ledger::load(&tx, clock)?;
    let out = f(&tx, &ledger)?;
    drop(ledger);
    tx.commit()?;
    Ok(out)
}

/// (days ago, conversation key, title, lines as (speaker, text))
type Conv = (
    i64,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

const CONVS: [Conv; 6] = [
    (
        62,
        "fieldbook-sync",
        "Fieldbook: sync design",
        &[
            ("user", "Fieldbook has to work for days without a signal, so every note lives on the device first."),
            ("assistant", "Then the device database is the truth and the sync server only relays changes between devices."),
            ("user", "We decided to use SQLite on each device; the sync server never needs to read the notes."),
            ("assistant", "With SQLite on the device, a sync server built on Postgres would only add a second database to run."),
            ("user", "The sync server relays encrypted changes, so a stolen server holds nothing readable."),
            ("user", "How much does the hosting of the sync server cost per month for 500 researchers?"),
        ],
    ),
    (
        51,
        "fieldbook-desktop",
        "Fieldbook: desktop shell",
        &[
            ("user", "We tried Electron for the desktop app first."),
            ("assistant", "The Electron build is 180 MB and idles at 600 MB of memory on a field laptop."),
            ("user", "Electron for the desktop app is a dead end for us: the laptops in the field are old."),
            ("user", "We decided on Tauri 2 for the desktop app because the bundle stays under 10 MB."),
            ("assistant", "Tauri uses the system web view, so we have to test on the oldest macOS we support."),
        ],
    ),
    (
        31,
        "fieldbook-lapland",
        "Fieldbook: field test in Lapland",
        &[
            ("user", "Six days without a signal in Lapland and Fieldbook never lost a note."),
            ("user", "Two people edited the same reindeer count offline and the merged note confused everyone."),
            ("assistant", "The merge kept both edits, but the note did not say which device wrote which line."),
            ("user", "Next time the app must show who changed what after a merge, in plain words."),
            ("user", "Battery died twice; the write-ahead log saved every note both times."),
        ],
    ),
    (
        17,
        "fieldbook-merge",
        "Fieldbook: explaining merges",
        &[
            ("user", "Explaining a merged note matters more than the merge algorithm itself."),
            ("user", "A merged note should show both versions side by side until someone confirms it."),
            ("assistant", "For the body of a note a CRDT fits; for the title, last writer wins is enough."),
            ("user", "Do we need conflict-free merging for photos, or only for text?"),
        ],
    ),
    (
        9,
        "fieldbook-desktop-size",
        "Fieldbook: memory on old laptops",
        &[
            ("user", "The Tauri build idles at 70 MB on the oldest field laptop, a tenth of the Electron build."),
            ("user", "Small downloads matter in the field: researchers update over a phone hotspot."),
            ("user", "How much memory the desktop app needs at idle decides whether it runs on the old field laptops."),
        ],
    ),
    (
        4,
        "fieldbook-onboarding",
        "Fieldbook: onboarding",
        &[
            ("user", "New researchers should see a sample notebook before their first trip."),
            ("user", "Which notes should sync first after a long trip, the newest or the most edited?"),
            ("assistant", "The newest notes first, then the ones with open merges, so nothing waits on a confirmation."),
        ],
    ),
];

/// (days ago, page in `scripts/fixtures/p8web`, the words to highlight with an optional margin note)
type Saved = (
    i64,
    &'static str,
    &'static [(&'static str, Option<&'static str>)],
);

const SAVED: [Saved; 3] = [
    (
        44,
        "https://fieldnotes.example/local-first",
        &[
            ("works offline and stays fast when the network does not", Some("This is the whole pitch of Fieldbook in one line.")),
            ("a sync server only relays encrypted changes between your devices, it never needs to read them", None),
            ("The hardest part is not the algorithm but explaining a merged result to the person who sees it the next morning.", Some("Lapland proved this.")),
            ("the data already lives in a file the person can copy, inspect and keep for decades", None),
        ],
    ),
    (
        27,
        "https://byteatlas.example/crdt-gently",
        &[
            ("every change carries enough history to be applied in any order, so the merge never needs a central lock", None),
            ("a long document can carry more bookkeeping than words", Some("Check the size of our note bodies after a year.")),
            ("conflict-free merging for a few fields only, such as the body of a note, and plain last-writer-wins for the rest", None),
        ],
    ),
    (
        16,
        "https://shellkernel.example/desktop-cost",
        &[
            ("A desktop framework decides how much memory your app needs before it has done anything useful for the person.", None),
            ("Frameworks that use the system web view, such as Tauri, start in a fraction of the time and ship bundles under 10 MB.", None),
            ("a team has to test on the oldest version it supports", Some("Add the 2019 MacBook to the test rack.")),
        ],
    ),
];

fn conversations(rec: &Record, clock: &TestClock, now: i64) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    for (ago, key, title, lines) in CONVS {
        clock.set(now - ago * DAY + 3_600_000);
        let start = now - ago * DAY;
        let id = write(rec, clock, |c, l| {
            let src =
                record::ensure_source(c, "claude_code", "Claude Code", None, l.clock.now_ms())?;
            let messages: Vec<NormMessage> = lines
                .iter()
                .zip(0i64..)
                .map(|((speaker, text), i)| NormMessage {
                    external_id: format!("{key}-{i}"),
                    speaker: (*speaker).to_string(),
                    author: if *speaker == "user" {
                        "human"
                    } else {
                        "machine"
                    }
                    .to_string(),
                    claimed_at_ms: Some(start + i * 90_000),
                    text: (*text).to_string(),
                    ..NormMessage::default()
                })
                .collect();
            let st = ingest::store_batch(
                c,
                l,
                &src,
                "claude_code",
                "claude_code",
                &NormConversation {
                    external_id: key.into(),
                    title: Some(title.into()),
                    project_path: Some("/Users/noor/code/fieldbook".into()),
                    ..NormConversation::default()
                },
                &messages,
                Capture::Import,
            )?;
            let conv: String = c.query_row(
                "SELECT conversation_id FROM records WHERE id = ?1",
                [&st.ids[0]],
                |r| r.get(0),
            )?;
            Ok(conv)
        })?;
        ids.push(id);
    }
    Ok(ids)
}

fn record_like(c: &Connection, like: &str) -> Result<String> {
    Ok(c.query_row(
        "SELECT id FROM records WHERE text LIKE ?1 ORDER BY num LIMIT 1",
        [like],
        |r| r.get(0),
    )?)
}

/// The person's decisions and the dead end, each with its evidence entry.
fn decisions(rec: &Record, clock: &TestClock, now: i64) -> Result<()> {
    clock.set(now - 50 * DAY);
    write(rec, clock, |c, _| {
        let sync = record_like(c, "We decided to use SQLite on each device%")?;
        let shell = record_like(c, "We decided on Tauri 2%")?;
        let dead_rec = record_like(c, "Electron for the desktop app is a dead end%")?;
        let rows = [
            (
                "Sync database",
                "Use SQLite on each device; the sync server only relays encrypted changes.",
                "The device is the truth; a server database would be a second thing to run.",
                r#"[{"option":"Postgres","why_not":"a second database on the server"}]"#,
                now - 62 * DAY,
                sync,
            ),
            (
                "Desktop framework",
                "Use Tauri 2 for the desktop app, not Electron.",
                "The bundle stays under 10 MB and idles at a tenth of the memory.",
                r#"[{"option":"Electron","why_not":"180 MB bundle, 600 MB idle"}]"#,
                now - 51 * DAY,
                shell,
            ),
        ];
        for (title, decision, why, alts, at, ev) in rows {
            let id = cortex_core::ids::new_id("dec");
            c.execute(
                "INSERT INTO decisions(id, title, decision, reasoning, alternatives, decided_at, scope, created_at, updated_at, created_by) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'global', ?6, ?6, 'user')",
                params![id, title, decision, why, alts, at],
            )?;
            c.execute(
                "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('decision', ?1, ?2, ?3)",
                params![id, ev, at],
            )?;
        }
        let seq: i64 = c.query_row(
            "SELECT ledger_seq FROM records WHERE id = ?1",
            [&dead_rec],
            |r| r.get(0),
        )?;
        let dead = format!("dead_{}", &cortex_core::ids::new_id("x")[2..]);
        c.execute(
            "INSERT INTO dead_ends(id, statement, reason, first_seq, created_at, updated_at, created_by, kind) \
             VALUES (?1, 'Electron for the desktop app', '180 MB bundle and 600 MB idle memory on the old field laptops; dropped after the first build.', ?2, ?3, ?3, 'user', 'rejected_option')",
            params![dead, seq, now - 51 * DAY],
        )?;
        c.execute(
            "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('dead_end', ?1, ?2, ?3)",
            params![dead, dead_rec, now - 51 * DAY],
        )?;
        Ok(())
    })
}

/// The three articles, saved and highlighted at their own dates.
fn reading(rec: &Record, clock: &TestClock, web: &FixtureWeb, now: i64) -> Result<()> {
    use cortex_core::research::web::WebSearch as _;
    for (ago, url, marks) in SAVED {
        clock.set(now - ago * DAY);
        let page = web
            .fetch(url, clock.now_ms())
            .map_err(|e| Error::Invalid(format!("{url}: {e:?}")))?;
        let item = write(rec, clock, |c, l| {
            reader::save_html(c, l, &page.html, Some(url), l.clock.now_ms())
        })?;
        let article = reader::article(&*rec.db.reader()?, &item.id)?;
        for (k, (words, note)) in marks.iter().enumerate() {
            clock.set(now - ago * DAY + (i64::try_from(k).unwrap_or(0) + 1) * 600_000);
            let Some(p) = article.paragraphs.iter().find(|p| p.text.contains(words)) else {
                return Err(Error::Invalid(format!("no paragraph holds {words:?}")));
            };
            let byte = p.text.find(words).unwrap_or(0);
            let start = p.text[..byte].chars().count();
            let end = start + words.chars().count();
            let h = write(rec, clock, |c, l| {
                reader::add_highlight(c, l, &item.id, &p.record_id, start, end, l.clock.now_ms())
            })?;
            if let Some(n) = note {
                write(rec, clock, |c, l| {
                    reader::add_note(c, l, &h.id, n, l.clock.now_ms())
                })?;
            }
        }
        // read to the end: the reading position is kept
        reader::set_progress(&rec.db.writer(), &item.id, 1.0, 0, clock.now_ms())?;
    }
    Ok(())
}

fn studio_outputs(rec: &Record, clock: &TestClock, now: i64) -> Result<()> {
    clock.set(now - DAY);
    let home = rec.home.root().to_path_buf();
    let sel = Selection::Search {
        query: "sync".into(),
        filters: None,
    };
    for (format, options) in [
        ("timeline", json!({})),
        ("mindmap", json!({})),
        ("outline", json!({"slides": 8})),
        ("report", json!({"length": "1 page"})),
    ] {
        write(rec, clock, |c, l| {
            let deps = studio::Deps {
                ledger: Some(l),
                home: Some(&home),
                ..studio::Deps::default()
            };
            studio::run(
                c,
                &studio::Request {
                    format: format.into(),
                    selection: sel.clone(),
                    options,
                },
                &deps,
                "human",
                l.clock.now_ms(),
            )
        })?;
    }
    Ok(())
}

fn research_runs(rec: &Record, clock: &TestClock, web: &FixtureWeb, now: i64) -> Result<()> {
    clock.set(now - 2 * DAY);
    let env = cortex_core::recall::Env {
        now_ms: clock.now_ms(),
        caches: None,
        embedder: None,
        tokens: &Words,
    };
    let w = rec.db.writer();
    research::run(
        &w,
        &env,
        &research::Request {
            question: "Which database should the sync server of Fieldbook use?".into(),
            depth: research::Depth::Quick,
            selection: None,
            web: true,
            client: None,
        },
        Some(web),
        None,
        "human",
        clock.now_ms(),
    )?;
    Ok(())
}

/// The invented record's own test profile (as `seed_predictions` does): user `demo` with a password
/// made here at random and kept only in the invented home (`demo-password.txt`, 0600).
fn test_profile(rec: &Record) -> Result<()> {
    use rand::RngCore as _;
    let mut b = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut b);
    let password = format!("demo-{}", hex::encode(b));
    let mk = cortex_core::keys::master_key(&rec.home, &rec.keys)?;
    cortex_core::lock::create(
        rec.home.root(),
        &mk,
        "demo",
        &password,
        false,
        SystemClock.now_ms(),
    )?;
    cortex_core::lock::apply(
        rec.home.root(),
        &cortex_core::lock::Change {
            login_at_start: Some(false),
            ..cortex_core::lock::Change::default()
        },
    )?;
    let pw = rec.home.root().join("demo-password.txt");
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        o.mode(0o600);
    }
    let mut f = o.open(&pw)?;
    cortex_sys::rights::private_file(&pw)?;
    f.write_all(password.as_bytes())?;
    Ok(())
}

fn main() -> Result<()> {
    if std::env::var_os("CORTEX_HOME").is_none() {
        return Err(Error::Invalid(
            "set CORTEX_HOME to an invented development record".into(),
        ));
    }
    let fixtures = std::env::var_os("CORTEX_WEB_FIXTURES").ok_or_else(|| {
        Error::Invalid("set CORTEX_WEB_FIXTURES to scripts/fixtures/p8web".into())
    })?;
    let web = FixtureWeb::from_dir(std::path::Path::new(&fixtures))?;
    let now = SystemClock.now_ms();
    let clock = TestClock::new(now - 70 * DAY, 1_000);
    let rec = Record::open(None, &KeySource::File, &clock)?;
    let entries: i64 =
        rec.db
            .reader()?
            .query_row("SELECT count(*) FROM ledger_entries", [], |r| r.get(0))?;
    if entries > 1 {
        return Err(Error::Invalid(
            "this record already has entries; use a new invented home".into(),
        ));
    }
    conversations(&rec, &clock, now)?;
    decisions(&rec, &clock, now)?;
    reading(&rec, &clock, &web, now)?;
    {
        let w = rec.db.writer();
        cortex_core::db::set_setting(&w, research::web::SETTING_ON, &json!(true), now)?;
        cortex_core::db::set_setting(&w, reader::review::COUNT_SETTING, &json!(5), now)?;
    }
    studio_outputs(&rec, &clock, now)?;
    research_runs(&rec, &clock, &web, now)?;
    clock.set(now - 60_000);
    // the one-record shots (scripts/p8_one_record.sh) make the demo profile through the service's
    // `/api/lock/create`, as a person does; this seed then leaves it out
    if std::env::var_os("CORTEX_SEED_NO_PROFILE").is_none() {
        test_profile(&rec)?;
    }
    let n: i64 = rec
        .db
        .reader()?
        .query_row("SELECT count(*) FROM highlights", [], |r| r.get(0))?;
    let _ = writeln!(
        std::io::stdout(),
        "seeded the phase-8 demo record; {n} highlights"
    );
    Ok(())
}

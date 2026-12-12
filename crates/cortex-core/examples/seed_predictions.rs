//! Fills a **new** development record with invented hypotheses that have a check date (spec 24),
//! for the screenshots of Lab → Directions (filter Due, the count with its base, the check line and
//! arc) and of the Inbox ("Did it hold?", "Add a check date?"). Everything is made up: the person
//! "Lena" and her sentences exist only here. The record is written on a clock that starts 70 days
//! ago, so commitments, answers and check dates lie in the past as they would after weeks of use.
//! It refuses a record that already has entries, and never runs without `CORTEX_HOME` and the key
//! in a file (`CORTEX_KEY_SOURCE=file`).
//!
//! `CORTEX_HOME=<invented home> CORTEX_KEY_SOURCE=file cargo run -p cortex-core --example seed_predictions`

use cortex_core::clock::{Clock, SystemClock, TestClock};
use cortex_core::directions::predict::{self, NewPrediction};
use cortex_core::directions::{self, Deps};
use cortex_core::ingest::chunk::Tokens;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::keys::KeySource;
use cortex_core::ledger::Ledger;
use cortex_core::{jobs, record, Error, Record, Result};
use rusqlite::Connection;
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
    tx.commit()?;
    Ok(out)
}

/// `YYYY-MM-DD` of a moment, in the ledger's zone.
fn ymd(rec: &Record, clock: &dyn Clock, ms: i64) -> Result<String> {
    let r = rec.db.reader()?;
    Ok(Ledger::load(&r, clock)?.day(ms))
}

/// (days before today it was sealed, statement, holds if, check date in days from today, %,
/// the person's answer on the day after the check date)
type Plan = (
    i64,
    &'static str,
    &'static str,
    i64,
    Option<u8>,
    Option<(&'static str, Option<&'static str>)>,
);

const PLANS: [Plan; 9] = [
    (
        60,
        "The pricing page converts better with per-seat prices",
        "At least 8 % of trials convert in the first month",
        -20,
        Some(60),
        Some(("held", Some("9 % in October, 11 % in November."))),
    ),
    (
        58,
        "Three of the oldest clients stay on the new plan",
        "All three renew before the end of the quarter",
        -18,
        Some(70),
        Some(("held", None)),
    ),
    (
        55,
        "The thesis interviews are done before the holidays",
        "Eight interviews recorded and transcribed",
        -12,
        Some(40),
        Some((
            "failed",
            Some("Only five interviews; two people cancelled."),
        )),
    ),
    (
        50,
        "Small studios churn because the first invoice comes too early",
        "Churn of studios under five people halves with a 30-day delay",
        -10,
        None,
        Some(("void", Some("We dropped the small-studio plan."))),
    ),
    (
        45,
        "The home server runs a month without a restart",
        "Uptime of 30 days in the router log",
        -2,
        Some(80),
        None,
    ),
    (
        42,
        "The survey gets 200 complete answers",
        "200 complete answers by the deadline",
        0,
        Some(35),
        None,
    ),
    (
        30,
        "The beta ships to ten outside users",
        "Ten people outside the team run it on their own Macs",
        6,
        Some(65),
        None,
    ),
    (
        20,
        "The knee holds a 10 km run without pain",
        "A 10 km run with pain below 2 of 10 the day after",
        11,
        Some(50),
        None,
    ),
    (
        10,
        "The new chapter outline survives the supervisor meeting",
        "No chapter is moved or cut in the meeting",
        45,
        Some(55),
        None,
    ),
];

/// The commitments and the person's answers, in the order of time (the ledger only moves forward).
fn commitments(rec: &Record, clock: &TestClock, now: i64) -> Result<()> {
    // (moment, plan index, true = the answer)
    let mut events: Vec<(i64, usize, bool)> = Vec::new();
    for (i, p) in PLANS.iter().enumerate() {
        events.push((now - p.0 * DAY, i, false));
        if p.5.is_some() {
            events.push((now + (p.3 + 1) * DAY, i, true));
        }
    }
    events.sort_unstable();
    let mut ids: Vec<Option<String>> = vec![None; PLANS.len()];
    for (at, i, answer) in events {
        clock.set(at);
        let (_, statement, holds, by, pct, reply) = PLANS[i];
        if !answer {
            let check_by = ymd(rec, clock, now + by * DAY)?;
            let (id, _) = write(rec, clock, |c, l| {
                predict::commit(
                    c,
                    l,
                    &NewPrediction {
                        prediction: statement.into(),
                        criterion: holds.into(),
                        check_by,
                        percent: pct,
                        ..NewPrediction::default()
                    },
                )
            })?;
            ids[i] = Some(id);
            continue;
        }
        let (Some(id), Some((action, sentence))) = (ids[i].clone(), reply) else {
            continue;
        };
        write(rec, clock, |c, l| {
            predict::ask_due(c, l)?;
            let card: String = c.query_row(
                "SELECT id FROM inbox_items WHERE kind = ?1 AND object_id = ?2 AND status = 'open'",
                [predict::INBOX_DUE, id.as_str()],
                |r| r.get(0),
            )?;
            predict::answer(c, l, &card, action, sentence)?;
            Ok(())
        })?;
    }
    Ok(())
}

/// The invented record's own test profile (as `scripts/learn_demo.mjs` does): user `demo` with a
/// password made here at random and kept only in the invented home (`demo-password.txt`, 0600),
/// sign-in at start off, so the page opens without the sign-in window.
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

    // a conversation of the person, so the extractor finds a hypothesis with a time reference
    write(&rec, &clock, |c, l| {
        let src = record::ensure_source(c, "claude_code", "Claude Code", None, l.clock.now_ms())?;
        let lines = [
            (
                "user",
                "My guess is the reading letter reaches 500 subscribers by March.",
            ),
            ("assistant", "That needs about 40 new readers a week."),
            ("user", "I suspect the onboarding mail is why people stay."),
        ];
        let messages: Vec<NormMessage> = lines
            .iter()
            .zip(0i64..)
            .map(|((speaker, text), i)| NormMessage {
                external_id: format!("seed-letter-{i}"),
                speaker: (*speaker).to_string(),
                author: if *speaker == "user" {
                    "human"
                } else {
                    "machine"
                }
                .to_string(),
                claimed_at_ms: Some(now - 69 * DAY + i * 60_000),
                text: (*text).to_string(),
                ..NormMessage::default()
            })
            .collect();
        ingest::store_batch(
            c,
            l,
            &src,
            "claude_code",
            "claude_code",
            &NormConversation {
                external_id: "seed-letter".into(),
                title: Some("Reading letter".into()),
                ..NormConversation::default()
            },
            &messages,
            Capture::Import,
        )?;
        Ok(())
    })?;
    clock.set(now - 40 * DAY);
    {
        let w = rec.db.writer();
        let job = jobs::enqueue(
            &w,
            directions::STEP_DIRECTIONS,
            &serde_json::json!({}),
            25,
            None,
            clock.now_ms(),
        )?;
        jobs::claim(&w, "seed", clock.now_ms())?;
        drop(w);
        directions::run_directions_job(&rec.db, &clock, &job, &Deps::no_ai(&Words))?;
    }

    commitments(&rec, &clock, now)?;
    // today: the ones whose date has come wait in the Inbox
    clock.set(now - 60_000);
    let asked = write(&rec, &clock, predict::ask_due)?;
    test_profile(&rec)?;
    let _ = writeln!(std::io::stdout(), "seeded; {} due cards today", asked.len());
    Ok(())
}

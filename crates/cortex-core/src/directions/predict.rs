//! Check dates for hypotheses (spec 24, D-076): a person may give a hypothesis a **check date** and
//! a **criterion**. Nothing new is sealed: the commitment is an ordinary record of the person
//! (`op = add`, `author = human`, `payload_type = record`, `kind = idea`, `source_kind = manual`)
//! whose text has fixed lines,
//!
//! ```text
//! Prediction: <statement>
//! Holds if: <criterion, one sentence>
//! Check by: YYYY-MM-DD
//! Probability: NN %
//! ```
//!
//! (the last line optional). The four derived columns of `directions` (`commit_seq`, `resolve_by`,
//! `criterion`, `probability`) are parsed **only** from that sealed text, never set by hand or by a
//! model ([`apply`]). An amend of the record changes nothing here: the first sealed version counts.
//!
//! On the check date (ledger time zone) the Inbox asks "Did it hold?" ([`ask_due`]); the answers
//! `Held · Failed · Void` are ordinary outcomes (`op = outcome`, `detected_by = user`, `void` is
//! stored as `dropped`). `failed` also writes one dead end with the person's sentence as its
//! reason. A direction with a commitment never gets an automatic outcome (the J9 exception): a
//! model, an agent or the word lists only put the same question into the Inbox.
//!
//! The count of [`counts`] is honest by construction: always with its base (`12 checked · 7 held
//! · 3 failed · 2 void · 9 open`), only outcomes the person gave, and it never goes to an AI
//! (recall, notes, publish, proof and marketplace do not read it).

use crate::directions::store::{self, OutcomeDraft, Recorded, STATEMENT_CHARS};
use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::inbox::{self, Dedupe, NewItem};
use crate::ingest::{self, Capture, NormConversation, NormMessage};
use crate::ledger::{ledger_day, Ledger};
use crate::prefs::Evidence;
use jiff::civil::Date;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::sync::LazyLock;

/// The first line of a commitment.
pub const LINE_PREDICTION: &str = "Prediction: ";
/// The criterion line.
pub const LINE_HOLDS: &str = "Holds if: ";
/// The check date line.
pub const LINE_CHECK: &str = "Check by: ";
/// The optional probability line.
pub const LINE_PROBABILITY: &str = "Probability: ";
/// Inbox kind "Add a check date?": a hypothesis with a time reference (spec 24 §4.2).
pub const INBOX_SUGGEST: &str = "prediction_suggest";
/// Inbox kind "Did it hold?": the check date has come, or something may have resolved it (§5).
pub const INBOX_DUE: &str = "prediction_due";
/// The filter `Due`: check date within this many days, or past (§6).
pub const DUE_DAYS: i64 = 14;
/// `source_kind` of the commitment record (§2).
pub const SOURCE_KIND: &str = "manual";
/// The results of "Did it hold?" with the status each one sets and the word of 05 §13.2 it is
/// recorded as. `void` is stored as `dropped` (only the four results of the envelope exist).
pub const ANSWERS: [(&str, &str, &str); 3] = [
    ("held", "held", "confirmed"),
    ("failed", "failed", "disproved"),
    ("void", "dropped", "dropped"),
];

/// What a commitment says, as parsed from (or composed for) its sealed text.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Commitment {
    /// The statement.
    pub prediction: String,
    /// When it holds, one sentence.
    pub criterion: String,
    /// `YYYY-MM-DD` in the ledger time zone.
    pub resolve_by: String,
    /// Whole percent, 1 to 99.
    pub percent: Option<u8>,
}

impl Commitment {
    /// The probability as stored (`0.01` … `0.99`).
    #[must_use]
    pub fn probability(&self) -> Option<f64> {
        self.percent.map(|p| f64::from(p) / 100.0)
    }

    /// The fixed lines of §2.
    #[must_use]
    pub fn compose(&self) -> String {
        let mut out = format!(
            "{LINE_PREDICTION}{}\n{LINE_HOLDS}{}\n{LINE_CHECK}{}",
            self.prediction, self.criterion, self.resolve_by
        );
        if let Some(p) = self.percent {
            let _ = write!(out, "\n{LINE_PROBABILITY}{p} %");
        }
        out
    }
}

/// A one-line value: trimmed, no line break inside.
fn one_line(v: &str) -> Option<&str> {
    let v = v.trim();
    (!v.is_empty() && !v.contains('\n')).then_some(v)
}

/// `YYYY-MM-DD` and a real date.
fn date_of(v: &str) -> Option<Date> {
    let v = v.trim();
    if v.len() != 10 || v.as_bytes()[4] != b'-' || v.as_bytes()[7] != b'-' {
        return None;
    }
    v.parse::<Date>().ok()
}

/// `NN %` (or `NN%`), 1 to 99.
fn percent_of(v: &str) -> Option<u8> {
    let n = v.trim().strip_suffix('%')?.trim_end();
    if n.is_empty() || n.len() > 2 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let p: u8 = n.parse().ok()?;
    (1..=99).contains(&p).then_some(p)
}

/// Read a sealed text as a commitment: exactly the lines of §2 in their order, the last one
/// optional. Anything else — a text without `Check by`, a line more, a date that does not exist —
/// is no commitment, and no column is set.
#[must_use]
pub fn parse(text: &str) -> Option<Commitment> {
    let lines: Vec<&str> = text.trim_end().split('\n').collect();
    if !(3..=4).contains(&lines.len()) {
        return None;
    }
    let prediction = one_line(lines[0].strip_prefix(LINE_PREDICTION)?)?;
    let criterion = one_line(lines[1].strip_prefix(LINE_HOLDS)?)?;
    let date = date_of(lines[2].strip_prefix(LINE_CHECK)?)?;
    let percent = match lines.get(3) {
        Some(l) => Some(percent_of(l.strip_prefix(LINE_PROBABILITY)?)?),
        None => None,
    };
    Some(Commitment {
        prediction: prediction.to_string(),
        criterion: criterion.to_string(),
        resolve_by: date.to_string(),
        percent,
    })
}

// ------------------------------------------------------------------------------------------------
// time references ("by June", "bis Q2")
// ------------------------------------------------------------------------------------------------

const MONTHS: [(&str, i8); 30] = [
    ("january", 1),
    ("januar", 1),
    ("jan", 1),
    ("february", 2),
    ("februar", 2),
    ("feb", 2),
    ("march", 3),
    ("märz", 3),
    ("maerz", 3),
    ("april", 4),
    ("may", 5),
    ("mai", 5),
    ("june", 6),
    ("juni", 6),
    ("july", 7),
    ("juli", 7),
    ("august", 8),
    ("aug", 8),
    ("september", 9),
    ("sept", 9),
    ("sep", 9),
    ("october", 10),
    ("oktober", 10),
    ("oct", 10),
    ("okt", 10),
    ("november", 11),
    ("nov", 11),
    ("december", 12),
    ("dezember", 12),
    ("dec", 12),
];

static TIME_REF: LazyLock<Option<regex::Regex>> = LazyLock::new(|| {
    let months = MONTHS.map(|m| m.0).join("|");
    regex::Regex::new(&format!(
        r"(?ix)
        \b(?:by|until|till|before|bis(?:\s+zum|\s+ende|\s+end[e]?)?|vor|in)\s+(?:the\s+end\s+of\s+|end\s+of\s+|ende\s+)?
        (?:
            (?P<iso>\d{{4}}-\d{{2}}-\d{{2}})
          | q(?P<q>[1-4])(?:\s*/?\s*(?P<qy>\d{{4}}))?
          | (?P<month>{months})\b(?:\s+(?P<my>\d{{4}}))?
          | (?P<thisyear>this\s+year|the\s+year|dieses\s+jahr(?:es)?|des\s+jahres|jahresende)
          | (?P<nextweek>next\s+week|nächster?\s+woche|naechste\s+woche)
          | (?P<nextmonth>next\s+month|nächsten\s+monat|naechsten\s+monat)
          | (?P<nextyear>next\s+year|nächstes\s+jahr|naechstes\s+jahr)
          | (?P<n>\d{{1,3}})\s+(?P<unit>days?|weeks?|months?|tagen|wochen|monaten)
          | (?P<year>20\d{{2}})\b
        )"
    ))
    .ok()
});

fn last_of_month(y: i16, m: i8) -> Option<Date> {
    Date::new(y, m, 1).ok().map(Date::last_of_month)
}

/// The hedge that makes a sentence a guess ("My guess is", "I think that", "Ich glaube, dass").
static HEDGE: LazyLock<Option<regex::Regex>> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?ix)^\s*(?:
            my\s+(?:guess|bet|hunch)\s+is(?:\s+that)?
          | i\s+(?:think|believe|guess|bet|expect|suspect|reckon)(?:\s+that)?
          | i'?m\s+(?:fairly\s+|pretty\s+|quite\s+)?(?:sure|confident)(?:\s+that)?
          | probably | maybe | perhaps
          | ich\s+(?:glaube|denke|vermute|wette|schätze)(?:\s*,)?(?:\s+dass)?
          | wahrscheinlich | vermutlich | vielleicht
        )[\s,:]+",
    )
    .ok()
});

const MONTH_ABBR: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A day in the house format of 09 §6.0: "31 Mar 2027".
#[must_use]
pub fn day_label(d: Date) -> String {
    let m = usize::try_from(d.month() - 1).unwrap_or(0);
    format!("{} {} {}", d.day(), MONTH_ABBR[m.min(11)], d.year())
}

/// A first "Holds if" for a suggested check date (spec 24 §4.2): the claim itself, without the hedge
/// that made it a guess and without its time words, as a condition one can look up on the day:
/// "My guess is the beta ships by June" → "The beta ships on or before 30 Jun 2027." The person
/// edits it before anything is sealed (D-098; the statement repeated word for word told nothing).
#[must_use]
pub fn criterion_of(statement: &str, time_words: &str, date: Date) -> String {
    let mut core = statement.trim().to_string();
    if let Some(re) = HEDGE.as_ref() {
        core = re.replace(&core, "").into_owned();
    }
    if !time_words.is_empty() {
        if let Some(i) = core.to_lowercase().find(&time_words.to_lowercase()) {
            if core.is_char_boundary(i) && core.is_char_boundary(i + time_words.len()) {
                core.replace_range(i..i + time_words.len(), "");
            }
        }
    }
    let core = core
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(['.', '!', '?', ',', ';'])
        .trim()
        .to_string();
    let mut chars = core.chars();
    let core = match chars.next() {
        Some(f) => f.to_uppercase().chain(chars).collect::<String>(),
        None => return format!("It happened on or before {}.", day_label(date)),
    };
    format!("{core} on or before {}.", day_label(date))
}

/// A time reference in a hypothesis ("by June", "by Q2", "bis Ende 2027", "in 3 weeks") as the
/// last day it allows, seen from the day it was said. `None`: no reference, or one that lies
/// before that day.
#[must_use]
pub fn time_reference(text: &str, said: Date) -> Option<(Date, String)> {
    let re = TIME_REF.as_ref()?;
    for c in re.captures_iter(text) {
        let found = c.get(0).map(|m| m.as_str().trim().to_string())?;
        let num = |k: &str| c.name(k).and_then(|m| m.as_str().parse::<i64>().ok());
        let year = |k: &str| num(k).and_then(|y| i16::try_from(y).ok());
        let next = |d: Option<Date>, given: bool| -> Option<Date> {
            let d = d?;
            if d >= said || given {
                Some(d)
            } else {
                last_of_month(d.year() + 1, d.month())
            }
        };
        let date = if let Some(iso) = c.name("iso") {
            date_of(iso.as_str())
        } else if let Some(q) = num("q") {
            let m = i8::try_from(q * 3).ok()?;
            next(
                last_of_month(year("qy").unwrap_or(said.year()), m),
                c.name("qy").is_some(),
            )
        } else if let Some(name) = c.name("month") {
            let lower = name.as_str().to_lowercase();
            let m = MONTHS.iter().find(|x| x.0 == lower).map(|x| x.1)?;
            next(
                last_of_month(year("my").unwrap_or(said.year()), m),
                c.name("my").is_some(),
            )
        } else if c.name("thisyear").is_some() {
            last_of_month(said.year(), 12)
        } else if c.name("nextweek").is_some() {
            said.checked_add(jiff::Span::new().days(7)).ok()
        } else if c.name("nextmonth").is_some() {
            said.checked_add(jiff::Span::new().months(1))
                .ok()
                .map(Date::last_of_month)
        } else if c.name("nextyear").is_some() {
            last_of_month(said.year() + 1, 12)
        } else if let (Some(n), Some(unit)) = (num("n"), c.name("unit")) {
            let u = unit.as_str().to_lowercase();
            let span = if u.starts_with("day") || u.starts_with("tag") {
                jiff::Span::new().try_days(n).ok()?
            } else if u.starts_with("week") || u.starts_with("woch") {
                jiff::Span::new().try_weeks(n).ok()?
            } else {
                jiff::Span::new().try_months(n).ok()?
            };
            said.checked_add(span).ok()
        } else if let Some(y) = year("year") {
            last_of_month(y, 12)
        } else {
            None
        };
        if let Some(d) = date.filter(|d| *d > said) {
            return Some((d, found));
        }
    }
    None
}

// ------------------------------------------------------------------------------------------------
// columns
// ------------------------------------------------------------------------------------------------

/// Does this direction carry a commitment?
pub fn committed(conn: &Connection, direction_id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM directions WHERE id = ?1 AND commit_seq IS NOT NULL")?
        .exists([direction_id])?)
}

/// The sealed text of a ledger entry: the record written **at** this seq, i.e. its first version
/// (an amend is a later record with its own seq).
fn sealed_text(conn: &Connection, seq: i64) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT r.id, r.text FROM records r JOIN ledger_entries e ON e.seq = r.ledger_seq \
              WHERE r.ledger_seq = ?1 AND e.op = 'add' AND e.author = 'human' AND e.forgotten_at IS NULL",
            [seq],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Set the four columns of a direction from the sealed text at `commit_seq` (spec 24 §3). The
/// checks SQLite cannot add to the table are made here: only a hypothesis carries them, and
/// `resolve_by` and `criterion` only together with `commit_seq`. Returns what was parsed.
pub fn apply(
    conn: &Connection,
    direction_id: &str,
    commit_seq: i64,
    now: i64,
) -> Result<Commitment> {
    let kind: Option<String> = conn
        .query_row(
            "SELECT kind FROM directions WHERE id = ?1",
            [direction_id],
            |r| r.get(0),
        )
        .optional()?;
    match kind.as_deref() {
        None => return Err(Error::NotFound(direction_id.to_string())),
        Some("hypothesis") => {}
        Some(other) => {
            return Err(Error::Invalid(format!(
                "only a hypothesis takes a check date, this is a {other}"
            )))
        }
    }
    let (_, text) = sealed_text(conn, commit_seq)?.ok_or_else(|| {
        Error::Invalid(format!("entry #{commit_seq} is no sealed entry of yours"))
    })?;
    let c = parse(&text).ok_or_else(|| {
        Error::Invalid(format!(
            "entry #{commit_seq} is not written as a prediction (Prediction / Holds if / Check by)"
        ))
    })?;
    conn.execute(
        "UPDATE directions SET commit_seq = ?2, resolve_by = ?3, criterion = ?4, probability = ?5, updated_at = ?6 \
          WHERE id = ?1",
        params![
            direction_id,
            commit_seq,
            c.resolve_by,
            c.criterion,
            c.probability(),
            now
        ],
    )?;
    Ok(c)
}

/// Parse every commitment again from its sealed text (the columns are derived; a rebuild, a
/// restored backup or another device comes to the same values). Returns how many were read.
pub fn rederive(conn: &Connection, now: i64) -> Result<usize> {
    let rows: Vec<(String, i64)> = conn
        .prepare("SELECT id, commit_seq FROM directions WHERE commit_seq IS NOT NULL ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut n = 0;
    for (id, seq) in rows {
        apply(conn, &id, seq, now)?;
        n += 1;
    }
    Ok(n)
}

// ------------------------------------------------------------------------------------------------
// committing
// ------------------------------------------------------------------------------------------------

/// A commitment the person makes ("Add a direction" with a check date, or "Add a check date?").
#[derive(Debug, Clone, Default)]
pub struct NewPrediction {
    /// The statement, one line, at most 240 characters.
    pub prediction: String,
    /// When it holds, one sentence.
    pub criterion: String,
    /// `YYYY-MM-DD`, after today in the ledger time zone.
    pub check_by: String,
    /// Whole percent 1–99.
    pub percent: Option<u8>,
    /// `spc_…` of a new direction.
    pub space: Option<String>,
    /// `prj_…` of a new direction.
    pub project: Option<String>,
    /// The hypothesis this commits (an accepted "Add a check date?"); `None` makes a new one.
    pub direction: Option<String>,
}

fn checked(new: &NewPrediction, today: &str) -> Result<Commitment> {
    let field = |v: &str, name: &str| -> Result<String> {
        let v = one_line(v).ok_or_else(|| Error::Invalid(format!("{name} is empty")))?;
        if v.chars().count() > STATEMENT_CHARS {
            return Err(Error::Invalid(format!(
                "{name} is longer than {STATEMENT_CHARS} characters"
            )));
        }
        Ok(v.to_string())
    };
    let prediction = field(&new.prediction.replace('\n', " "), "the prediction")?;
    let criterion = field(&new.criterion.replace('\n', " "), "Holds if")?;
    let date = date_of(&new.check_by)
        .ok_or_else(|| Error::Invalid("Check by needs a date as YYYY-MM-DD".into()))?;
    if date.to_string().as_str() <= today {
        return Err(Error::Invalid(
            "Check by must be a day after today".to_string(),
        ));
    }
    if let Some(p) = new.percent {
        if !(1..=99).contains(&p) {
            return Err(Error::Invalid(
                "Probability is a whole percent from 1 to 99".into(),
            ));
        }
    }
    Ok(Commitment {
        prediction,
        criterion,
        resolve_by: date.to_string(),
        percent: new.percent,
    })
}

fn must_exist(conn: &Connection, table: &str, id: &str) -> Result<()> {
    let found: bool = conn.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)"),
        [id],
        |r| r.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(Error::NotFound(id.to_string()))
    }
}

/// The hypothesis an accepted "Add a check date?" commits: open, without a check date.
fn open_hypothesis(conn: &Connection, d: &str) -> Result<()> {
    let row: Option<(String, String, Option<i64>)> = conn
        .query_row(
            "SELECT kind, status, commit_seq FROM directions WHERE id = ?1",
            [d],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    match row {
        None => Err(Error::NotFound(d.to_string())),
        Some((kind, _, _)) if kind != "hypothesis" => Err(Error::Invalid(format!(
            "only a hypothesis takes a check date, this is a {kind}"
        ))),
        Some((_, _, Some(_))) => Err(Error::Invalid(
            "this hypothesis already has a check date".into(),
        )),
        Some((_, status, None)) if status != "open" => Err(Error::Invalid(format!(
            "this hypothesis is already {status}"
        ))),
        Some(_) => Ok(()),
    }
}

/// Seal a commitment as the person's own record and set the columns from what was sealed. Must
/// run inside `BEGIN IMMEDIATE`. Returns the direction id and the ledger seq of the record.
pub fn commit(
    conn: &Connection,
    ledger: &Ledger<'_>,
    new: &NewPrediction,
) -> Result<(String, i64)> {
    let now = ledger.clock.now_ms();
    let c = checked(new, &ledger.day(now))?;
    if let Some(d) = &new.direction {
        open_hypothesis(conn, d)?;
    }
    if let Some(s) = &new.space {
        must_exist(conn, "spaces", s)?;
    }
    if let Some(p) = &new.project {
        must_exist(conn, "projects", p)?;
    }
    let src = crate::record::ensure_source(conn, SOURCE_KIND, "Predictions", None, now)?;
    let msg = NormMessage {
        external_id: new_id("pre"),
        speaker: "user".into(),
        author: "human".into(),
        text: c.compose(),
        // the record kinds of 03 know no hypothesis; a commitment is sealed as an idea (§2)
        kind_hint: Some("idea".into()),
        meta: json!({"client": "app", "via": "commit_prediction"}),
        ..Default::default()
    };
    let conversation = NormConversation {
        external_id: "predictions".into(),
        title: Some("Predictions".into()),
        ..Default::default()
    };
    let stored = ingest::store_batch(
        conn,
        ledger,
        &src,
        SOURCE_KIND,
        "capture",
        &conversation,
        &[msg],
        Capture::Live,
    )?;
    let record = stored.ids.first().cloned().ok_or_else(|| {
        Error::Invalid("this text is kept out of your record by one of your rules".into())
    })?;
    let (text, seq): (String, i64) = conn.query_row(
        "SELECT text, ledger_seq FROM records WHERE id = ?1",
        [&record],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    // the columns come from what was sealed (secrets already replaced), never from the input
    let sealed = parse(&text).ok_or_else(|| {
        Error::Invalid("the sealed text could not be read back as a prediction".into())
    })?;
    let quote_end = LINE_PREDICTION.chars().count() + sealed.prediction.chars().count();
    let id = if let Some(d) = &new.direction {
        d.clone()
    } else {
        let id = new_id("dir");
        conn.execute(
            "INSERT INTO directions(id, statement, kind, space_id, project_id, first_seq, first_record_id, status, last_seen,
                                    strength, created_at, updated_at, created_by, author, confidence)
             VALUES (?1, ?2, 'hypothesis', ?3, ?4, ?5, ?6, 'open', ?7, 0.5, ?7, ?7, 'user', 'human', 1.0)",
            params![id, sealed.prediction, new.space, new.project, seq, record, now],
        )?;
        id
    };
    conn.execute(
        "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, quote_start, quote_end, weight, created_at)
         VALUES ('direction', ?1, ?2, ?3, ?4, 1, ?5)",
        params![
            id,
            record,
            i64::try_from(LINE_PREDICTION.chars().count()).unwrap_or(0),
            i64::try_from(quote_end).unwrap_or(i64::MAX),
            now
        ],
    )?;
    conn.execute(
        "UPDATE directions SET last_seen = max(coalesce(last_seen, 0), ?2) WHERE id = ?1",
        params![id, now],
    )?;
    apply(conn, &id, seq, now)?;
    if let Some(space) = &new.space {
        crate::spaces_view::move_to(
            conn,
            now,
            "record",
            &record,
            Some(space),
            crate::spaces_view::Opening::Refused,
        )?;
    }
    Ok((id, seq))
}

// ------------------------------------------------------------------------------------------------
// the Inbox: "Add a check date?" and "Did it hold?"
// ------------------------------------------------------------------------------------------------

/// "Add a check date?" (spec 24 §4.2): the extractor found a hypothesis with a time reference.
/// The card is filled in and editable; nothing is committed until the person answers it. Asked
/// once per hypothesis. Returns the id of a new card.
pub fn suggest(
    conn: &Connection,
    tz: &jiff::tz::TimeZone,
    direction_id: &str,
    e: &Evidence,
    now: i64,
) -> Result<Option<String>> {
    let row: Option<(String, String, String, Option<i64>)> = conn
        .query_row(
            "SELECT statement, kind, status, commit_seq FROM directions WHERE id = ?1",
            [direction_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((statement, kind, status, None)) = row else {
        return Ok(None);
    };
    if kind != "hypothesis" || status != "open" {
        return Ok(None);
    }
    let found: Option<(String, i64)> = conn
        .query_row(
            "SELECT text, created_at FROM records WHERE id = ?1 AND hidden = 0",
            [&e.record_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((text, said_at)) = found else {
        return Ok(None);
    };
    let quote = crate::lessons::text::char_slice(&text, e.quote_start, e.quote_end);
    let said: Date = ledger_day(tz, said_at)
        .parse()
        .map_err(|_| Error::Invalid("the day of the entry could not be read".into()))?;
    let Some((date, words)) =
        time_reference(&quote, said).or_else(|| time_reference(&statement, said))
    else {
        return Ok(None);
    };
    // not in the past of today: a date that has gone by is no prediction any more
    let today: Date = ledger_day(tz, now)
        .parse()
        .map_err(|_| Error::Invalid("today could not be read".into()))?;
    if date <= today {
        return Ok(None);
    }
    let payload = json!({
        "title": "Add a check date?",
        "statement": statement,
        "record": e.record_id,
        "quote_start": e.quote_start, "quote_end": e.quote_end,
        "time_words": words,
        "suggestion": {"prediction": statement, "holds_if": criterion_of(&statement, &words, date), "check_by": date.to_string(),
                       "probability": Value::Null},
    });
    let key = format!("suggest:{direction_id}");
    let added = inbox::add(
        conn,
        &NewItem {
            kind: INBOX_SUGGEST,
            object_type: Some("direction"),
            object_id: Some(direction_id),
            key: Some(&key),
            payload: &payload,
            priority: 0,
            dedupe: Dedupe::Ever,
        },
        now,
    )?;
    Ok(added.is_new().then(|| added.id().to_string()))
}

/// Is the direction still waiting for the person's result?
fn unresolved(conn: &Connection, direction_id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT 1 FROM directions d WHERE d.id = ?1 AND d.commit_seq IS NOT NULL AND {OPEN}"
        ))?
        .exists([direction_id])?)
}

/// "Did it hold?" before the check date, because a record may be about it (J9, a model or an
/// agent): the person is asked, nothing is recorded. One card per direction and record.
pub fn ask_early(
    conn: &Connection,
    direction_id: &str,
    e: &Evidence,
    suggested: Option<&str>,
    confidence: Option<f32>,
    now: i64,
) -> Result<Option<String>> {
    if !unresolved(conn, direction_id)? {
        return Ok(None);
    }
    let key = format!("record:{direction_id}:{}", e.record_id);
    let payload = json!({
        "title": "Did it hold?", "record": e.record_id, "quote_start": e.quote_start,
        "quote_end": e.quote_end, "suggested": suggested,
        "confidence": confidence.map(|c| (f64::from(c) * 1000.0).round() / 1000.0),
    });
    let added = inbox::add(
        conn,
        &NewItem {
            kind: INBOX_DUE,
            object_type: Some("direction"),
            object_id: Some(direction_id),
            key: Some(&key),
            payload: &payload,
            priority: 1,
            dedupe: Dedupe::Ever,
        },
        now,
    )?;
    Ok(added.is_new().then(|| added.id().to_string()))
}

/// The check date has come (ledger time zone): one "Did it hold?" per waiting prediction, asked
/// once. Run by the service's heartbeat. Returns the new cards.
pub fn ask_due(conn: &Connection, ledger: &Ledger<'_>) -> Result<Vec<String>> {
    let now = ledger.clock.now_ms();
    let today = ledger.day(now);
    let due: Vec<String> = conn
        .prepare(&format!(
            "SELECT d.id FROM directions d WHERE d.commit_seq IS NOT NULL AND d.resolve_by <= ?1 AND {OPEN} \
              ORDER BY d.resolve_by, d.id"
        ))?
        .query_map([&today], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for id in due {
        let key = format!("due:{id}");
        let payload = json!({"title": "Did it hold?"});
        let added = inbox::add(
            conn,
            &NewItem {
                kind: INBOX_DUE,
                object_type: Some("direction"),
                object_id: Some(&id),
                key: Some(&key),
                payload: &payload,
                priority: 2,
                dedupe: Dedupe::Ever,
            },
            now,
        )?;
        if added.is_new() {
            out.push(added.id().to_string());
        }
    }
    Ok(out)
}

/// What a card about a prediction shows (statement, criterion, dates), read from the direction
/// as it is now. `Null` when the direction is gone.
pub fn facts(conn: &Connection, direction_id: &str) -> Result<Value> {
    let row = conn
        .query_row(
            "SELECT d.statement, d.criterion, d.resolve_by, d.probability, d.commit_seq, e.sealed_at, d.status
               FROM directions d LEFT JOIN ledger_entries e ON e.seq = d.commit_seq WHERE d.id = ?1",
            [direction_id],
            |r| {
                Ok(json!({
                    "id": direction_id,
                    "statement": r.get::<_, String>(0)?,
                    "criterion": r.get::<_, Option<String>>(1)?,
                    "check_by": r.get::<_, Option<String>>(2)?,
                    "probability": r.get::<_, Option<f64>>(3)?,
                    "commit_seq": r.get::<_, Option<i64>>(4)?,
                    "committed_at": r.get::<_, Option<i64>>(5)?,
                    "status": r.get::<_, String>(6)?,
                }))
            },
        )
        .optional()?;
    Ok(row.unwrap_or(Value::Null))
}

/// The kinds of card this module answers (with the ledger).
#[must_use]
pub fn answers_card(kind: &str) -> bool {
    kind == INBOX_SUGGEST || kind == INBOX_DUE
}

fn open_card(conn: &Connection, id: &str, now: i64) -> Result<(String, String, Value)> {
    let card = inbox::get(conn, id)?;
    let open = card.status == "open"
        || (card.status == "snoozed" && card.snoozed_until.unwrap_or(0) <= now);
    if !open {
        return Err(Error::Invalid(format!(
            "inbox card {id} is already {}",
            card.status
        )));
    }
    if !answers_card(&card.kind) {
        return Err(Error::Invalid(format!("card {id} is no prediction card")));
    }
    let object = card
        .object_id
        .ok_or_else(|| Error::Invalid(format!("card {id} names no direction")))?;
    Ok((card.kind, object, card.payload))
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// "Add check date": seal the commitment from the card's fields (edited, or as suggested).
fn answer_suggest(
    conn: &Connection,
    ledger: &Ledger<'_>,
    direction: &str,
    payload: &Value,
    action: &str,
    value: Option<&str>,
) -> Result<Value> {
    if action != "commit" {
        return Err(Error::Invalid(format!(
            "this card has no answer \"{action}\""
        )));
    }
    let edited: Value = match value.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => serde_json::from_str(v)
            .map_err(|_| Error::Invalid("the fields of the answer are not JSON".into()))?,
        None => Value::Null,
    };
    let s = payload.get("suggestion").cloned().unwrap_or(Value::Null);
    let pick = |k: &str| {
        opt_str(&edited, k)
            .or_else(|| opt_str(&s, k))
            .unwrap_or_default()
    };
    let percent = match edited.get("probability").or_else(|| s.get("probability")) {
        Some(Value::Number(n)) => Some(
            n.as_u64()
                .and_then(|p| u8::try_from(p).ok())
                .ok_or_else(|| Error::Invalid("Probability is a whole percent".into()))?,
        ),
        Some(Value::String(t)) if !t.trim().is_empty() => Some(
            percent_of(&format!("{}%", t.trim().trim_end_matches('%'))).ok_or_else(|| {
                Error::Invalid("Probability is a whole percent from 1 to 99".into())
            })?,
        ),
        _ => None,
    };
    let (_, seq) = commit(
        conn,
        ledger,
        &NewPrediction {
            prediction: pick("prediction"),
            criterion: pick("holds_if"),
            check_by: pick("check_by"),
            percent,
            direction: Some(direction.to_string()),
            ..NewPrediction::default()
        },
    )?;
    Ok(
        json!({"action": "commit", "label": "Check date added", "value": value, "by": "person",
              "sealed_seq": seq, "undo": Value::Null}),
    )
}

/// `held` / `failed` / `void`: an ordinary outcome of the person, and for `failed` its dead end.
fn answer_due(
    conn: &Connection,
    ledger: &Ledger<'_>,
    card: &str,
    direction: &str,
    payload: &Value,
    action: &str,
    value: Option<&str>,
) -> Result<Value> {
    let now = ledger.clock.now_ms();
    let Some((_, status, result)) = ANSWERS.iter().find(|a| a.0 == action) else {
        return Err(Error::Invalid(format!(
            "this card has no answer \"{action}\""
        )));
    };
    if !unresolved(conn, direction)? {
        return Err(Error::Invalid(
            "this prediction already has a result".into(),
        ));
    }
    let sentence = value.map(str::trim).unwrap_or_default().to_string();
    if sentence.chars().count() > STATEMENT_CHARS {
        return Err(Error::Invalid(format!(
            "the sentence is longer than {STATEMENT_CHARS} characters"
        )));
    }
    let mut evidence = Vec::new();
    if let Some(rec) = opt_str(payload, "record") {
        let chars: Option<i64> = conn
            .query_row(
                "SELECT char_count FROM records WHERE id = ?1",
                [&rec],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(n) = chars {
            evidence.push(Evidence {
                record_id: rec,
                quote_start: 0,
                quote_end: usize::try_from(n).unwrap_or(0).max(1),
            });
        }
    }
    let draft = OutcomeDraft {
        direction_id: direction.to_string(),
        result: (*result).to_string(),
        summary: sentence.clone(),
        confidence: 1.0,
        evidence,
    };
    let seq = match store::record_outcome(conn, ledger, &draft, "user", "app", None, now)? {
        Recorded::Sealed { seq, .. } => i64::try_from(seq).unwrap_or(i64::MAX),
        Recorded::Skipped { why } => {
            return Err(Error::Invalid(format!(
                "the result was not recorded: {why}"
            )))
        }
    };
    crate::directions_view::mark(conn, "direction", direction, "status", Some(status), now)?;
    let dead = if action == "failed" {
        Some(dead_end(conn, direction, &sentence, seq, now)?)
    } else {
        None
    };
    // the other questions about this prediction have their answer
    conn.execute(
        "UPDATE inbox_items SET status = 'dismissed', resolved_at = ?3, snoozed_until = NULL \
          WHERE kind = ?1 AND object_type = 'direction' AND object_id = ?2 AND id <> ?4 \
            AND status IN ('open','snoozed')",
        params![INBOX_DUE, direction, now, card],
    )?;
    let label = match action {
        "held" => "Held",
        "failed" => "Failed",
        _ => "Void",
    };
    Ok(
        json!({"action": action, "label": label, "value": value, "by": "person", "sealed_seq": seq,
              "undo": {"reopen": direction, "dead_end": dead}}),
    )
}

/// Answer a card of this module (the person, in the app or their terminal). Must run inside
/// `BEGIN IMMEDIATE`: "Add check date" seals the commitment, `held` / `failed` / `void` seal an
/// outcome. `value` is the person's sentence (Did it hold?) or the edited fields as JSON
/// (`prediction`, `holds_if`, `check_by`, `probability`). Returns the resolution stored.
pub fn answer(
    conn: &Connection,
    ledger: &Ledger<'_>,
    card: &str,
    action: &str,
    value: Option<&str>,
) -> Result<Value> {
    let now = ledger.clock.now_ms();
    let (kind, direction, payload) = open_card(conn, card, now)?;
    let resolution = if kind == INBOX_SUGGEST {
        answer_suggest(conn, ledger, &direction, &payload, action, value)?
    } else {
        answer_due(conn, ledger, card, &direction, &payload, action, value)?
    };
    inbox::resolve(conn, card, &resolution, now)?;
    Ok(resolution)
}

/// The dead end of a prediction that failed: its statement, the person's sentence as the reason
/// (or "Did not hold by {date}: {criterion}"), dated by the outcome entry.
fn dead_end(
    conn: &Connection,
    direction: &str,
    sentence: &str,
    outcome_seq: i64,
    now: i64,
) -> Result<String> {
    let (statement, criterion, by, record): (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = conn.query_row(
        "SELECT d.statement, d.criterion, d.resolve_by, r.id FROM directions d \
               LEFT JOIN records r ON r.ledger_seq = d.commit_seq WHERE d.id = ?1",
        [direction],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let reason = if sentence.is_empty() {
        format!(
            "Did not hold by {}: {}",
            by.unwrap_or_default(),
            criterion.unwrap_or_default()
        )
    } else {
        sentence.to_string()
    };
    let id = new_id("dead");
    conn.execute(
        "INSERT INTO dead_ends(id, statement, reason, direction_id, space_id, project_id, first_seq, created_at,
                               updated_at, created_by, kind, confidence)
         SELECT ?1, ?2, ?3, d.id, d.space_id, d.project_id, ?4, ?5, ?5, 'user', 'disproved_hypothesis', 1.0
           FROM directions d WHERE d.id = ?6",
        params![
            id,
            crate::lessons::text::clip(&statement, STATEMENT_CHARS),
            crate::lessons::text::clip(&reason, store::REASON_CHARS),
            outcome_seq,
            now,
            direction
        ],
    )?;
    if let Some(rec) = record {
        conn.execute(
            "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, weight, created_at)
             VALUES ('dead_end', ?1, ?2, 1, ?3)",
            params![id, rec, now],
        )?;
    }
    Ok(id)
}

/// Take an answer back. A result: the prediction is open again (its outcome stays as a dated
/// entry, like "Reopen"), the dead end it wrote goes, the card opens. A sealed commitment cannot be
/// taken back.
pub fn undo(conn: &Connection, card: &str, now: i64) -> Result<()> {
    let c = inbox::get(conn, card)?;
    if c.kind == INBOX_SUGGEST && c.status == "resolved" {
        return Err(Error::Invalid(
            "a sealed prediction stays sealed; record an outcome or amend the entry instead".into(),
        ));
    }
    if c.status == "resolved" {
        let u = c
            .resolution
            .as_ref()
            .and_then(|r| r.get("undo"))
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(d) = u.get("dead_end").and_then(Value::as_str) {
            conn.execute("DELETE FROM dead_ends WHERE id = ?1", [d])?;
        }
        if let Some(dir) = u.get("reopen").and_then(Value::as_str) {
            conn.execute(
                "UPDATE directions SET status = 'open', outcome_seq = NULL, updated_at = ?2 WHERE id = ?1",
                params![dir, now],
            )?;
            crate::directions_view::mark(conn, "direction", dir, "status", Some("open"), now)?;
        }
    }
    inbox::undo(conn, card)?;
    Ok(())
}

// ------------------------------------------------------------------------------------------------
// the count
// ------------------------------------------------------------------------------------------------

/// SQL of "still waiting for the person's result", over `directions d`: no outcome of the person
/// set the status to held, failed or dropped.
pub const OPEN: &str =
    "NOT (d.status IN ('held','failed','dropped') AND EXISTS (SELECT 1 FROM outcomes o \
     WHERE o.direction_id = d.id AND o.ledger_seq = d.outcome_seq AND o.detected_by = 'user'))";

/// The count of spec 24 §6, always with its base: every committed hypothesis is exactly one of
/// held, failed, void (stored `dropped`) or open; `checked` is the sum of the first three.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    /// Held + failed + void.
    pub checked: i64,
    /// The person said it held.
    pub held: i64,
    /// The person said it failed.
    pub failed: i64,
    /// The person said it was void.
    pub void: i64,
    /// Not answered yet (an outcome of a model or an agent does not count).
    pub open: i64,
    /// Every committed hypothesis: `checked + open`.
    pub total: i64,
}

impl Counts {
    /// `12 checked · 7 held · 3 failed · 2 void · 9 open` — a number never stands without its base.
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "{} checked · {} held · {} failed · {} void · {} open",
            self.checked, self.held, self.failed, self.void, self.open
        )
    }
}

/// Count the committed hypotheses that pass `where_sql` (over `directions d`, `1 = 1` for all).
pub fn counts(
    conn: &Connection,
    where_sql: &str,
    args: &[rusqlite::types::Value],
) -> Result<Counts> {
    let sql = format!(
        "SELECT CASE WHEN {OPEN} THEN 'open' ELSE d.status END, count(*) FROM directions d \
          WHERE d.commit_seq IS NOT NULL AND ({where_sql}) GROUP BY 1"
    );
    let mut c = Counts::default();
    let mut st = conn.prepare(&sql)?;
    let mut rows = st.query(rusqlite::params_from_iter(args.iter()))?;
    while let Some(r) = rows.next()? {
        let (what, n): (String, i64) = (r.get(0)?, r.get(1)?);
        match what.as_str() {
            "held" => c.held += n,
            "failed" => c.failed += n,
            "dropped" => c.void += n,
            _ => c.open += n,
        }
    }
    c.checked = c.held + c.failed + c.void;
    c.total = c.checked + c.open;
    Ok(c)
}

/// The last day the filter `Due` reaches: today + 14 days.
#[must_use]
pub fn due_until(today: &str) -> String {
    today
        .parse::<Date>()
        .ok()
        .and_then(|d| d.checked_add(jiff::Span::new().days(DUE_DAYS)).ok())
        .map_or_else(|| today.to_string(), |d| d.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn the_fixed_lines_are_read_and_nothing_else() {
        let c = Commitment {
            prediction: "The beta ships".into(),
            criterion: "Ten outside users run it".into(),
            resolve_by: "2027-06-30".into(),
            percent: Some(70),
        };
        let text = c.compose();
        assert_eq!(
            text,
            "Prediction: The beta ships\nHolds if: Ten outside users run it\nCheck by: 2027-06-30\nProbability: 70 %"
        );
        assert_eq!(parse(&text), Some(c.clone()));
        assert_eq!(c.probability(), Some(0.7));
        let three = "Prediction: a\nHolds if: b\nCheck by: 2027-01-31";
        assert_eq!(parse(three).unwrap().percent, None);
        assert_eq!(
            parse(&format!("{three}\nProbability: 5%")).unwrap().percent,
            Some(5)
        );
        for bad in [
            "Prediction: a\nHolds if: b",                       // no Check by
            "I think the beta ships by June",                   // free text
            "Prediction: a\nHolds if: b\nCheck by: 2027-02-30", // no such day
            "Prediction: a\nHolds if: b\nCheck by: 27-02-01",   // not YYYY-MM-DD
            "Prediction: a\nHolds if: b\nCheck by: 2027-02-01\nProbability: 100 %",
            "Prediction: a\nHolds if: b\nCheck by: 2027-02-01\nProbability: 0 %",
            "Prediction: a\nHolds if: b\nCheck by: 2027-02-01\nProbability: 50 %\nmore",
            "Holds if: b\nPrediction: a\nCheck by: 2027-02-01", // order
            "Prediction: \nHolds if: b\nCheck by: 2027-02-01",  // empty
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_suggested_criterion_is_the_claim_without_hedge_or_time_words() {
        let june = d("2027-06-30");
        assert_eq!(
            criterion_of("My guess is the beta ships by June", "by June", june),
            "The beta ships on or before 30 Jun 2027."
        );
        assert_eq!(
            criterion_of(
                "I think that ten outside users run it by Q2.",
                "by Q2",
                june
            ),
            "Ten outside users run it on or before 30 Jun 2027."
        );
        assert_eq!(
            criterion_of(
                "Ich glaube, dass der Export bis Juni steht",
                "bis Juni",
                june
            ),
            "Der Export steht on or before 30 Jun 2027."
        );
        // never the statement word for word, never empty
        let s = "My guess is the beta ships by June";
        assert_ne!(criterion_of(s, "by June", june), s);
        assert_eq!(
            criterion_of("My guess is by June", "by June", june),
            "It happened on or before 30 Jun 2027."
        );
        assert_eq!(day_label(d("2027-03-31")), "31 Mar 2027");
    }

    #[test]
    fn time_references_become_the_last_day_they_allow() {
        let said = d("2026-12-03");
        let t = |s: &str| time_reference(s, said).map(|x| x.0.to_string());
        assert_eq!(
            t("I think the beta ships by June").as_deref(),
            Some("2027-06-30")
        );
        assert_eq!(
            t("my guess is we hit 1k users by Q2").as_deref(),
            Some("2027-06-30")
        );
        assert_eq!(t("by Q4 2026 it works").as_deref(), Some("2026-12-31"));
        assert_eq!(
            t("ich glaube, dass es bis Juni klappt").as_deref(),
            Some("2027-06-30")
        );
        assert_eq!(
            t("bis Ende 2027 ist das Standard").as_deref(),
            Some("2027-12-31")
        );
        assert_eq!(t("by the end of the year").as_deref(), Some("2026-12-31"));
        assert_eq!(
            t("by 2027-03-15 at the latest").as_deref(),
            Some("2027-03-15")
        );
        assert_eq!(t("in 3 weeks we know").as_deref(), Some("2026-12-24"));
        assert_eq!(t("by next month").as_deref(), Some("2027-01-31"));
        assert_eq!(t("I suspect the cache is the reason"), None);
        assert_eq!(t("may be the reason"), None);
        // a date that lies before the day it was said is no reference
        assert_eq!(t("by 2025-01-01"), None);
    }

    #[test]
    fn the_line_always_has_its_base() {
        let c = Counts {
            checked: 12,
            held: 7,
            failed: 3,
            void: 2,
            open: 9,
            total: 21,
        };
        assert_eq!(c.line(), "12 checked · 7 held · 3 failed · 2 void · 9 open");
        assert_eq!(due_until("2026-12-25"), "2027-01-08");
    }
}

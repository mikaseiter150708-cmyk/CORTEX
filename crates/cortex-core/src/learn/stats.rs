//! Learning statistics in the CORTEX look (15 A6): today (studied, time, retention), the forecast
//! of the next 30 days, the review calendar, the interval distribution, retention per deck, study
//! time per day, the streak (no pressure: no red, no warnings), a plain-text answer like the
//! ANSWERS ("You remember 91 % of what you review. Weakest deck: …"), and the knowledge stability
//! of the brain's points — the forgetting map.
//!
//! Every number is one SQL aggregate; the tests hold each against a reference query.

use super::Env;
use crate::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Today.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Today {
    /// Cards answered today (scheduled and cram).
    pub studied: i64,
    /// Seconds spent.
    pub seconds: i64,
    /// Share of review answers today that were not Again (`None` without reviews).
    pub retention: Option<f64>,
    /// New cards learned today.
    pub new: i64,
}

/// Retention of one deck.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DeckRetention {
    /// Top-level deck.
    pub deck: String,
    /// Review answers in the period.
    pub reviews: i64,
    /// Share not Again.
    pub retention: f64,
}

/// The whole statistics page.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Stats {
    /// Period in days (7, 30, 365).
    pub period_days: i64,
    /// Today.
    pub today: Today,
    /// Retention over the period (review answers not Again).
    pub retention: Option<f64>,
    /// Review answers in the period.
    pub reviews: i64,
    /// Due per day for the next 30 days (day 0 includes overdue cards).
    pub forecast: Vec<i64>,
    /// Answers per local day (`YYYY-MM-DD` → count) over the last 365 days.
    pub calendar: BTreeMap<String, i64>,
    /// Review cards by interval: `<1w`, `1w–1m`, `1–3m`, `3–6m`, `6m–1y`, `>1y`.
    pub intervals: Vec<(String, i64)>,
    /// Retention per top-level deck, weakest first.
    pub decks: Vec<DeckRetention>,
    /// Minutes of study per day over the last 30 days (oldest first).
    pub minutes: Vec<f64>,
    /// Days in a row with at least one answer, ending today (or yesterday).
    pub streak: i64,
    /// Card counts by state.
    pub states: BTreeMap<String, i64>,
    /// The plain-text answer.
    pub text: String,
}

fn date_of(day: i64) -> String {
    let (y, m, d) = super::sched::civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The statistics of the last `period_days` days.
#[allow(clippy::too_many_lines, reason = "one page of numbers")]
pub fn stats(conn: &Connection, env: &Env, period_days: i64) -> Result<Stats> {
    let period_days = period_days.clamp(1, 3650);
    let today0 = env.today_start();
    let since = env.days.start_of(env.today() - period_days + 1);
    let (studied, ms, new): (i64, i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(duration_ms), 0), coalesce(sum(state_before = 'new'), 0)
         FROM reviews WHERE kind IN ('scheduled','cram') AND reviewed_at >= ?1",
        [today0],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let share = |from: i64| -> Result<(i64, Option<f64>)> {
        let (n, ok): (i64, i64) = conn.query_row(
            "SELECT count(*), coalesce(sum(rating > 1), 0) FROM reviews
             WHERE kind = 'scheduled' AND state_before = 'review' AND reviewed_at >= ?1",
            [from],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        #[allow(clippy::cast_precision_loss, reason = "counts")]
        let s = (n > 0).then(|| ok as f64 / n as f64);
        Ok((n, s))
    };
    let (_, today_ret) = share(today0)?;
    let (reviews, retention) = share(since)?;
    // forecast: review cards by due day, overdue on day 0
    let mut forecast = vec![0i64; 30];
    {
        let mut st = conn.prepare(
            "SELECT c.due_at FROM cards c JOIN card_notes n ON n.id = c.card_note_id
             WHERE n.accepted_at IS NOT NULL AND c.suspended = 0 AND c.state = 'review' AND c.due_at < ?1",
        )?;
        let end = env.days.start_of(env.today() + 30);
        let mut rows = st.query([end])?;
        while let Some(r) = rows.next()? {
            let due: i64 = r.get(0)?;
            let d = (env.days.day_of(due) - env.today()).max(0);
            if let Some(slot) = usize::try_from(d).ok().and_then(|d| forecast.get_mut(d)) {
                *slot += 1;
            }
        }
    }
    // calendar: answers per local day, one year back
    let mut calendar = BTreeMap::new();
    let mut per_day: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    {
        let mut st = conn.prepare(
            "SELECT reviewed_at, coalesce(duration_ms, 0) FROM reviews
             WHERE kind IN ('scheduled','cram','import') AND reviewed_at >= ?1",
        )?;
        let from = env.days.start_of(env.today() - 364);
        let mut rows = st.query([from])?;
        while let Some(r) = rows.next()? {
            let at: i64 = r.get(0)?;
            let d = env.days.day_of(at);
            let e = per_day.entry(d).or_insert((0, 0));
            e.0 += 1;
            e.1 += r.get::<_, i64>(1)?;
        }
    }
    for (d, (n, _)) in &per_day {
        calendar.insert(date_of(*d), *n);
    }
    #[allow(clippy::cast_precision_loss, reason = "ms to minutes")]
    let minutes: Vec<f64> = (0..30)
        .rev()
        .map(|back| {
            per_day
                .get(&(env.today() - back))
                .map_or(0.0, |(_, ms)| (*ms as f64 / 60_000.0 * 10.0).round() / 10.0)
        })
        .collect();
    let mut streak = 0;
    let mut d = env.today();
    if !per_day.contains_key(&d) {
        d -= 1;
    }
    while per_day.contains_key(&d) {
        streak += 1;
        d -= 1;
    }
    // intervals
    let mut intervals = Vec::new();
    for (label, lo, hi) in [
        ("<1w", 0.0, 7.0),
        ("1w–1m", 7.0, 30.0),
        ("1–3m", 30.0, 90.0),
        ("3–6m", 90.0, 180.0),
        ("6m–1y", 180.0, 365.0),
        (">1y", 365.0, 1e9),
    ] {
        let n: i64 = conn.query_row(
            "SELECT count(*) FROM cards c JOIN card_notes n ON n.id = c.card_note_id
             WHERE n.accepted_at IS NOT NULL AND c.state = 'review' AND c.interval_days >= ?1 AND c.interval_days < ?2",
            params![lo, hi],
            |r| r.get(0),
        )?;
        intervals.push((label.to_string(), n));
    }
    // retention per top-level deck
    let mut decks = Vec::new();
    {
        let mut st = conn.prepare(
            "SELECT CASE WHEN instr(d.name, '::') > 0 THEN substr(d.name, 1, instr(d.name, '::') - 1) ELSE d.name END AS top,
                    count(*), sum(v.rating > 1)
             FROM reviews v JOIN cards c ON c.id = v.card_id JOIN card_notes n ON n.id = c.card_note_id
             JOIN decks d ON d.id = n.deck_id
             WHERE v.kind = 'scheduled' AND v.state_before = 'review' AND v.reviewed_at >= ?1
             GROUP BY top",
        )?;
        let rows = st.query_map([since], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (deck, n, ok) = row?;
            #[allow(clippy::cast_precision_loss, reason = "counts")]
            decks.push(DeckRetention {
                deck,
                reviews: n,
                retention: ok as f64 / n as f64,
            });
        }
    }
    decks.sort_by(|a, b| {
        a.retention
            .total_cmp(&b.retention)
            .then(a.deck.cmp(&b.deck))
    });
    let mut states = BTreeMap::new();
    {
        let mut st = conn.prepare(
            "SELECT c.state, count(*) FROM cards c JOIN card_notes n ON n.id = c.card_note_id
             WHERE n.accepted_at IS NOT NULL GROUP BY c.state",
        )?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (k, v) = row?;
            states.insert(k, v);
        }
    }
    let text = answer_text(
        retention,
        &decks,
        studied,
        forecast.first().copied().unwrap_or(0),
    );
    Ok(Stats {
        period_days,
        today: Today {
            studied,
            seconds: ms / 1000,
            retention: today_ret,
            new,
        },
        retention,
        reviews,
        forecast,
        calendar,
        intervals,
        decks,
        minutes,
        streak,
        states,
        text,
    })
}

#[allow(clippy::cast_possible_truncation, reason = "percent")]
fn pct(x: f64) -> i64 {
    (x * 100.0).round() as i64
}

/// "You remember 91 % of what you review. Weakest deck: Organic chemistry (78 %)."
#[must_use]
pub fn answer_text(
    retention: Option<f64>,
    decks: &[DeckRetention],
    studied: i64,
    due: i64,
) -> String {
    let mut s = match retention {
        Some(r) => format!("You remember {} % of what you review.", pct(r)),
        None => "No reviews yet in this period.".to_string(),
    };
    if decks.len() > 1 {
        if let Some(w) = decks.first() {
            let _ = write!(s, " Weakest deck: {} ({} %).", w.deck, pct(w.retention));
        }
    }
    let _ = write!(s, " {studied} answered today, {due} due today.");
    s
}

/// The knowledge stability of one point of the brain.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PointStability {
    /// The record (`rec_…`).
    pub record_id: String,
    /// Its number in the canvas.
    pub num: i64,
    /// Mean FSRS stability (days) of the linked cards that were studied.
    pub stability: f64,
    /// Mean probability of recall now.
    pub retrievability: f64,
    /// Cards linked.
    pub cards: i64,
}

/// The records a card note rests on (its source, through notes, highlights, entities,
/// conversations and lessons).
const LINKS: &str = "
  SELECT n.id AS note, n.source_id AS record FROM card_notes n WHERE n.source_type = 'record'
  UNION SELECT n.id, h.record_id FROM card_notes n JOIN highlights h ON h.id = n.source_id WHERE n.source_type = 'highlight'
  UNION SELECT n.id, r.id FROM card_notes n JOIN records r ON r.conversation_id = n.source_id WHERE n.source_type = 'conversation'
  UNION SELECT n.id, e.record_id FROM card_notes n JOIN note_statements s ON s.note_id = n.source_id
        JOIN note_statement_evidence e ON e.statement_id = s.id WHERE n.source_type = 'note' AND e.record_id IS NOT NULL
  UNION SELECT n.id, m.record_id FROM card_notes n JOIN entity_mentions m ON m.entity_id = n.source_id WHERE n.source_type = 'entity'
  UNION SELECT n.id, l.record_id FROM card_notes n JOIN lesson_events l ON l.lesson_id = n.source_id
        WHERE n.source_type = 'lesson' AND l.record_id IS NOT NULL";

/// The forgetting map (15 A6): for every record linked to studied cards, the mean stability and
/// retrievability of those cards. Points without cards are absent (the brain keeps their colour).
pub fn point_stability(conn: &Connection, env: &Env) -> Result<Vec<PointStability>> {
    let mut st = conn.prepare(&format!(
        "WITH links AS ({LINKS})
         SELECT r.id, r.num, c.stability, c.last_review_at
         FROM links k JOIN card_notes n ON n.id = k.note JOIN cards c ON c.card_note_id = n.id
         JOIN records r ON r.id = k.record
         WHERE n.accepted_at IS NOT NULL AND c.stability IS NOT NULL AND c.last_review_at IS NOT NULL
         ORDER BY r.num"
    ))?;
    let sched = super::fsrs::Params::default();
    let mut out: Vec<PointStability> = Vec::new();
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let (id, num, s, last): (String, i64, f64, i64) =
            (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
        #[allow(clippy::cast_precision_loss, reason = "days")]
        let t = (env.days.day_of(env.now) - env.days.day_of(last)).max(0) as f64;
        let rr = sched.retrievability(t, s);
        match out.last_mut() {
            Some(p) if p.record_id == id => {
                #[allow(clippy::cast_precision_loss, reason = "counts")]
                let k = p.cards as f64;
                p.stability = (p.stability * k + s) / (k + 1.0);
                p.retrievability = (p.retrievability * k + rr) / (k + 1.0);
                p.cards += 1;
            }
            _ => out.push(PointStability {
                record_id: id,
                num,
                stability: s,
                retrievability: rr,
                cards: 1,
            }),
        }
    }
    Ok(out)
}

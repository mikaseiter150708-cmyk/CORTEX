//! Looking back (08 §5.18, 01 glossary): drifts, breaks and comebacks in the person's own writing.
//! "A look at your own thinking, not a medical or psychological service."
//!
//! 01 defines the three only in words (drift = slow change of topic, break = sudden change,
//! comeback = return after a long pause); the measures here are this build's reading (D-063):
//!
//! * **Topic** of a human record: the primary folder of its conversation, else its project, else its
//!   space. Unsorted records take no part. Counts are aggregated per calendar month in SQL.
//! * **Share** of a topic in a month = its records / all sorted human records of the month; months
//!   with fewer than [`MIN_MONTH`] records are left out (too little to read a share from).
//! * **Drift:** over the last 12 usable months the least-squares slope of a topic's share, times the
//!   months spanned, changes by at least 0.15 and the fit explains at least half of the variance
//!   (R² ≥ 0.5) — slow and steady. The strongest falling and the strongest rising topic of the same
//!   window are told together ("from A towards B").
//! * **Break:** in one month a topic's mean share of the three months before and the three after
//!   differ by at least 0.3, and the month-to-month step carries at least two thirds of it.
//! * **Comeback:** a topic with at least 3 records, then a pause of at least 90 days without a single
//!   one, then at least 3 again.
//!
//! Every row carries two quotes of the person's own words with their dates (one before, one after).

use crate::error::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Fewest sorted human records for a month to count.
pub const MIN_MONTH: i64 = 10;

/// A quote of the person.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Quote {
    /// `rec_…`
    pub record_id: String,
    /// At most 200 characters.
    pub text: String,
    /// `YYYY-MM-DD`
    pub day: String,
}

/// One row of a section.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    /// The topic (for a drift: "A → B").
    pub topic: String,
    /// `YYYY-MM` … `YYYY-MM`.
    pub from: String,
    /// End of the period.
    pub to: String,
    /// The sentence.
    pub sentence: String,
    /// Two quotes, before and after.
    pub quotes: Vec<Quote>,
    /// Strength of the pattern (share change, or days of the pause).
    pub size: f64,
}

/// The three sections.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Lookback {
    /// Slow changes.
    pub drifts: Vec<Row>,
    /// Sudden changes.
    pub breaks: Vec<Row>,
    /// Returns after a pause.
    pub comebacks: Vec<Row>,
    /// Months that counted.
    pub months: Vec<String>,
    /// Too little time to see a pattern (fewer than 3 usable months).
    pub too_early: bool,
}

const TOPIC: &str = "COALESCE(f.name, p.name, s.name)";
const FROM: &str = "FROM records r \
    LEFT JOIN conversations c ON c.id = r.conversation_id \
    LEFT JOIN folder_membership fm ON fm.object_type = 'conversation' AND fm.object_id = r.conversation_id AND fm.is_primary = 1 \
    LEFT JOIN folders f ON f.id = fm.folder_id \
    LEFT JOIN projects p ON p.id = r.project_id \
    LEFT JOIN spaces s ON s.id = r.space_id \
    WHERE r.author = 'human' AND r.is_current = 1 AND r.hidden = 0 AND r.sealed_category IS NULL \
      AND COALESCE(c.not_mine, 0) = 0";

/// Counts per month and topic (the SQL reference of the view's numbers).
pub fn counts(conn: &Connection) -> Result<BTreeMap<String, BTreeMap<String, i64>>> {
    let sql = format!(
        "SELECT substr(r.local_day, 1, 7), {TOPIC}, count(*) {FROM} AND {TOPIC} IS NOT NULL GROUP BY 1, 2"
    );
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    let mut out: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    for row in rows {
        let (m, t, n) = row?;
        out.entry(m).or_default().insert(t, n);
    }
    Ok(out)
}

/// The quote of a topic nearest a month. A text already shown on the page is not shown again
/// (critic 6A round 2: the same line written on two days read as one quote with two dates).
fn quote(
    conn: &Connection,
    used: &mut HashSet<String>,
    topic: &str,
    before: bool,
    month: &str,
) -> Result<Option<Quote>> {
    let (cmp, order) = if before {
        ("<=", "DESC")
    } else {
        (">=", "ASC")
    };
    let sql = format!(
        "SELECT r.id, r.text, r.local_day {FROM} AND {TOPIC} = ?1 AND substr(r.local_day, 1, 7) {cmp} ?2 \
           AND length(r.text) >= 12 ORDER BY r.local_day {order}, COALESCE(r.importance, 0) DESC, r.num LIMIT 40"
    );
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map(params![topic, month], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (id, t, day) = row?;
        let one: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if !used.insert(one.to_lowercase()) {
            continue;
        }
        let text = if one.chars().count() > 200 {
            format!("{}…", one.chars().take(199).collect::<String>())
        } else {
            one
        };
        return Ok(Some(Quote {
            record_id: id,
            text,
            day,
        }));
    }
    Ok(None)
}

fn quotes(
    conn: &Connection,
    used: &mut HashSet<String>,
    a: (&str, &str),
    b: (&str, &str),
) -> Result<Vec<Quote>> {
    Ok([
        quote(conn, used, a.0, true, a.1)?,
        quote(conn, used, b.0, false, b.1)?,
    ]
    .into_iter()
    .flatten()
    .collect())
}

/// Slope and R² of a least-squares line through `ys` at x = 0, 1, 2, …
#[must_use]
pub fn fit(ys: &[f64]) -> (f64, f64) {
    let n = ys.len() as f64;
    if ys.len() < 2 {
        return (0.0, 0.0);
    }
    let mx = (n - 1.0) / 2.0;
    let my = ys.iter().sum::<f64>() / n;
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (i, y) in ys.iter().enumerate() {
        let dx = i as f64 - mx;
        sxy += dx * (y - my);
        sxx += dx * dx;
        syy += (y - my) * (y - my);
    }
    let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
    let r2 = if syy > 0.0 && sxx > 0.0 {
        (sxy * sxy) / (sxx * syy)
    } else {
        0.0
    };
    (slope, r2)
}

fn month_name(m: &str) -> String {
    const NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let (y, mm) = m.split_at(4);
    let i: usize = mm.trim_start_matches('-').parse().unwrap_or(1);
    format!("{} {y}", NAMES[i.clamp(1, 12) - 1])
}

/// All three sections.
#[allow(
    clippy::too_many_lines,
    reason = "three measures over one table of shares"
)]
pub fn read(conn: &Connection) -> Result<Lookback> {
    let all = counts(conn)?;
    let months: Vec<String> = all
        .iter()
        .filter(|(_, t)| t.values().sum::<i64>() >= MIN_MONTH)
        .map(|(m, _)| m.clone())
        .collect();
    let topics: BTreeSet<String> = all.values().flat_map(|t| t.keys().cloned()).collect();
    let share = |m: &str, t: &str| -> f64 {
        let row = &all[m];
        let total: i64 = row.values().sum();
        if total == 0 {
            return 0.0;
        }
        *row.get(t).unwrap_or(&0) as f64 / total as f64
    };
    let mut used: HashSet<String> = HashSet::new();
    let mut out = Lookback {
        months: months.clone(),
        too_early: months.len() < 3,
        ..Lookback::default()
    };
    // comebacks need no shares: day-level pauses per topic
    for t in &topics {
        let sql =
            format!("SELECT r.local_day, count(*) {FROM} AND {TOPIC} = ?1 GROUP BY 1 ORDER BY 1");
        let mut st = conn.prepare(&sql)?;
        let days: Vec<(String, i64)> = st
            .query_map([t], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        let mut before = 0i64;
        for w in days.windows(2) {
            before += w[0].1;
            let (a, b) = (&w[0].0, &w[1].0);
            let gap = day_diff(a, b);
            let after: i64 = days
                .iter()
                .skip_while(|(d, _)| d != b)
                .map(|(_, n)| n)
                .sum();
            if gap >= 90 && before >= 3 && after >= 3 {
                let months_quiet = gap / 30;
                out.comebacks.push(Row {
                    topic: t.clone(),
                    from: a[..7].to_string(),
                    to: b[..7].to_string(),
                    sentence: format!(
                        "You came back to {t} in {} after {months_quiet} months away.",
                        month_name(&b[..7])
                    ),
                    quotes: quotes(conn, &mut used, (t, &a[..7]), (t, &b[..7]))?,
                    size: gap as f64,
                });
            }
        }
    }
    out.comebacks.sort_by(|x, y| {
        y.size
            .total_cmp(&x.size)
            .then_with(|| x.topic.cmp(&y.topic))
    });
    if out.too_early {
        return Ok(out);
    }
    // drifts over the last 12 usable months
    let window: Vec<&String> = months.iter().rev().take(12).rev().collect();
    if window.len() >= 4 {
        let mut moves: Vec<(f64, String)> = Vec::new();
        for t in &topics {
            let ys: Vec<f64> = window.iter().map(|m| share(m, t)).collect();
            let (slope, r2) = fit(&ys);
            let change = slope * (window.len() - 1) as f64;
            if change.abs() >= 0.15 && r2 >= 0.5 {
                moves.push((change, t.clone()));
            }
        }
        moves.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let first = window[0].as_str();
        let last = window[window.len() - 1].as_str();
        let falling: Vec<&(f64, String)> = moves.iter().filter(|m| m.0 < 0.0).collect();
        let rising: Vec<&(f64, String)> = moves.iter().rev().filter(|m| m.0 > 0.0).collect();
        let pairs = falling.len().min(rising.len());
        for i in 0..pairs {
            let (down, up) = (falling[i], rising[i]);
            out.drifts.push(Row {
                topic: format!("{} → {}", down.1, up.1),
                from: first.to_string(),
                to: last.to_string(),
                sentence: format!(
                    "From {} to {}, your writing moved slowly from {} towards {}.",
                    month_name(first),
                    month_name(last),
                    down.1,
                    up.1
                ),
                quotes: quotes(conn, &mut used, (&down.1, first), (&up.1, last))?,
                size: down.0.abs().max(up.0),
            });
        }
        for m in falling.iter().skip(pairs).chain(rising.iter().skip(pairs)) {
            let dir = if m.0 > 0.0 { "grew" } else { "faded" };
            out.drifts.push(Row {
                topic: m.1.clone(),
                from: first.to_string(),
                to: last.to_string(),
                sentence: format!(
                    "{} slowly {dir} in your writing between {} and {}.",
                    m.1,
                    month_name(first),
                    month_name(last)
                ),
                quotes: quotes(conn, &mut used, (&m.1, first), (&m.1, last))?,
                size: m.0.abs(),
            });
        }
    }
    // breaks: a step of ≥ 0.3 between the three months before and after
    if months.len() >= 4 {
        for t in &topics {
            let ys: Vec<f64> = months.iter().map(|m| share(m, t)).collect();
            let mut best: Option<(f64, usize)> = None;
            for i in 1..ys.len() {
                let lo = i.saturating_sub(3);
                let hi = (i + 3).min(ys.len());
                let before = ys[lo..i].iter().sum::<f64>() / (i - lo) as f64;
                let after = ys[i..hi].iter().sum::<f64>() / (hi - i) as f64;
                let diff = after - before;
                let step = ys[i] - ys[i - 1];
                if diff.abs() >= 0.3
                    && step.signum() == diff.signum()
                    && step.abs() >= diff.abs() * 2.0 / 3.0
                    && best.is_none_or(|b| diff.abs() > b.0.abs())
                {
                    best = Some((diff, i));
                }
            }
            if let Some((diff, i)) = best {
                let m = &months[i];
                let sentence = if diff < 0.0 {
                    format!("{t} stopped abruptly in {}.", month_name(m))
                } else {
                    format!("{t} started abruptly in {}.", month_name(m))
                };
                out.breaks.push(Row {
                    topic: t.clone(),
                    from: months[i - 1].clone(),
                    to: m.clone(),
                    sentence,
                    quotes: if diff < 0.0 {
                        // nothing after a stop: the start of the earlier period, and its last words
                        let start = &months[i.saturating_sub(3)];
                        [
                            quote(conn, &mut used, t, false, start)?,
                            quote(conn, &mut used, t, true, &months[i - 1])?,
                        ]
                        .into_iter()
                        .flatten()
                        .collect()
                    } else {
                        let end = &months[(i + 2).min(months.len() - 1)];
                        [
                            quote(conn, &mut used, t, false, m)?,
                            quote(conn, &mut used, t, true, end)?,
                        ]
                        .into_iter()
                        .flatten()
                        .collect()
                    },
                    size: diff.abs(),
                });
            }
        }
        out.breaks.sort_by(|x, y| {
            y.size
                .total_cmp(&x.size)
                .then_with(|| x.topic.cmp(&y.topic))
        });
    }
    Ok(out)
}

fn day_diff(a: &str, b: &str) -> i64 {
    days(b) - days(a)
}

/// Days since 1970-01-01 of a `YYYY-MM-DD` (proleptic Gregorian).
fn days(d: &str) -> i64 {
    let mut it = d.split('-').map(|p| p.parse::<i64>().unwrap_or(1));
    let (y, m, dd) = (
        it.next().unwrap_or(1970),
        it.next().unwrap_or(1),
        it.next().unwrap_or(1),
    );
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + dd - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_reads_a_line() {
        let (s, r2) = fit(&[0.1, 0.2, 0.3, 0.4]);
        assert!((s - 0.1).abs() < 1e-12);
        assert!((r2 - 1.0).abs() < 1e-12);
        assert_eq!(fit(&[0.5]), (0.0, 0.0));
    }

    #[test]
    fn days_between() {
        assert_eq!(day_diff("2026-01-01", "2026-04-01"), 90);
        assert_eq!(month_name("2026-03"), "March 2026");
    }
}

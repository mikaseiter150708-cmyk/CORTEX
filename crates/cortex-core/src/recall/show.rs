//! The answer beside "show me everything about X (from P)" (08 §5.17 step 1, §3.15). The window lights
//! the topic's entries inside the period (the same full-text hits the canvas uses, `search::nums`, on
//! the same time axis, `records.created_at`); this says in one sentence what it lit: how many, over
//! which span, the first and the last — and gives five of them as sources in date order (the first,
//! three spread over the span, the last), every one inside the period. When nothing in the period is
//! about the topic, it says so, and how often the topic comes up outside it.
//!
//! No model is asked; the answer is the same for the same record.

use super::ask::{excerpt, long_date, AskAnswer, AskTokens, Citation};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};

/// Sources of a show answer.
pub const SOURCES: usize = 5;
/// Characters of a source's excerpt: two lines of the column (08 §3.16, critic round 2).
pub const EXCERPT: usize = 90;

/// What the canvas shows of a record: current, visible, not in a conversation marked "Not mine"
/// (`viz::snapshot`, `search::counts`).
const SHOWN: &str = "r.is_current = 1 AND r.hidden = 0 \
     AND COALESCE((SELECT c.not_mine FROM conversations c WHERE c.id = r.conversation_id), 0) = 0";

fn words(topic: &str) -> Vec<String> {
    topic
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2)
        .map(str::to_lowercase)
        .collect()
}

/// `count, first created_at, last created_at` of the topic's entries in `[from, to]`.
fn span(conn: &Connection, fts: &str, from: i64, to: i64) -> Result<(i64, i64, i64)> {
    Ok(conn.query_row(
        &format!(
            "SELECT count(*), coalesce(min(r.created_at), 0), coalesce(max(r.created_at), 0) \
               FROM fts_records f JOIN records r ON r.num = f.rowid \
              WHERE fts_records MATCH ?1 AND {SHOWN} AND r.created_at BETWEEN ?2 AND ?3"
        ),
        params![fts, from, to],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?)
}

/// The `k`-th entry (0-based, in date order) of the topic in `[from, to]`, as a source.
fn nth(
    conn: &Connection,
    fts: &str,
    from: i64,
    to: i64,
    k: i64,
    topic: &[String],
    tz: &jiff::tz::TimeZone,
) -> Result<Option<(Citation, i64)>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT r.id, r.created_at, coalesce(r.claimed_at, r.created_at), r.claimed_at IS NOT NULL, \
                        r.speaker, substr(r.text, 1, 4000) \
                   FROM fts_records f JOIN records r ON r.num = f.rowid \
                  WHERE fts_records MATCH ?1 AND {SHOWN} AND r.created_at BETWEEN ?2 AND ?3 \
                  ORDER BY r.created_at, r.num LIMIT 1 OFFSET ?4"
            ),
            params![fts, from, to, k],
            |r| {
                let id: String = r.get(0)?;
                let at: i64 = r.get(1)?;
                let day: i64 = r.get(2)?;
                let text: String = r.get(5)?;
                Ok((
                    Citation {
                        n: 0,
                        kind: "record".into(),
                        id: id.clone(),
                        quote: excerpt(&text, topic, EXCERPT),
                        record_ids: vec![id],
                        date: Some(super::pack::day(day, tz)),
                        claimed: r.get(3)?,
                        speaker: r.get(4)?,
                    },
                    at,
                ))
            },
        )
        .optional()?)
}

/// Which entries of `n` (in date order) become the sources: the first, the last and up to three
/// spread evenly between them.
#[must_use]
pub fn picks(n: i64) -> Vec<i64> {
    if n <= 0 {
        return Vec::new();
    }
    let slots = i64::try_from(SOURCES).unwrap_or(5);
    if n <= slots {
        return (0..n).collect();
    }
    let mut v: Vec<i64> = (0..slots).map(|i| i * (n - 1) / (slots - 1)).collect();
    v.dedup();
    v
}

fn entries(n: i64) -> String {
    if n == 1 {
        "1 entry".into()
    } else {
        format!("{} entries", thousands(n))
    }
}

fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        out.insert(0, '-');
    }
    out
}

/// The answer to "show me everything about `topic`" inside `range` (ms, both ends included; `None`:
/// the whole record). `recall_id` is empty: nothing was handed to an AI.
pub fn show(conn: &Connection, topic: &str, range: Option<(i64, i64)>) -> Result<AskAnswer> {
    let t0 = std::time::Instant::now();
    let tz = super::owner_tz(conn);
    let fts = crate::search::fts_query(topic);
    let topic_words = words(topic);
    let shown = topic.trim();
    let mut out = AskAnswer {
        answer: String::new(),
        mode: "extractive".into(),
        found: false,
        citations: Vec::new(),
        world_sentences: 0,
        uncited: Vec::new(),
        removed_markers: 0,
        model: None,
        tokens: AskTokens::default(),
        cost: 0.0,
        recall_id: String::new(),
        latency_ms: 0,
        degraded: Vec::new(),
        refused: None,
    };
    let (from, to) = range.unwrap_or((i64::MIN, i64::MAX));
    let date = |ms: i64| long_date(ms, &tz, false);
    let within = range.map(|(a, b)| format!(" between {} and {}", date(a), date(b)));
    let (n, first, last) = if fts.is_empty() {
        (0, 0, 0)
    } else {
        span(conn, &fts, from, to)?
    };
    if n == 0 {
        // nothing in the period: say so, and where the topic is instead
        let (m, f, _) = match (&within, fts.is_empty()) {
            (Some(_), false) => span(conn, &fts, i64::MIN, i64::MAX)?,
            _ => (0, 0, 0),
        };
        out.answer = match within {
            Some(w) if m > 0 => {
                if let Some((c, _)) = nth(conn, &fts, i64::MIN, i64::MAX, 0, &topic_words, &tz)? {
                    out.citations.push(Citation { n: 1, ..c });
                }
                format!(
                    "Nothing about “{shown}”{w}. Outside that period it comes up in {}, the first on {} [1].",
                    entries(m),
                    date(f)
                )
            }
            Some(w) => format!("Nothing about “{shown}”{w}, and nowhere else in your record."),
            None => format!("Nothing in your record is about “{shown}”."),
        };
        out.latency_ms = u32::try_from(t0.elapsed().as_millis()).unwrap_or(u32::MAX);
        return Ok(out);
    }
    out.found = true;
    for (i, k) in picks(n).into_iter().enumerate() {
        if let Some((c, _)) = nth(conn, &fts, from, to, k, &topic_words, &tz)? {
            out.citations.push(Citation { n: i + 1, ..c });
        }
    }
    let k = out.citations.len();
    // whose words the first and the last are (the first entry about a topic may be an assistant's)
    let by = |i: usize| match out.citations.get(i).and_then(|c| c.speaker.as_deref()) {
        Some("user") => ", in your words",
        Some("assistant") => ", by the assistant",
        _ => "",
    };
    let (by_first, by_last) = (by(0), by(k.saturating_sub(1)));
    let mut s = match &within {
        Some(w) => format!("{} about “{shown}”{w}.", entries(n)),
        None => format!("{} about “{shown}” in your record.", entries(n)),
    };
    if n == 1 {
        s.push_str(&format!(" It is from {}{by_first} [1].", date(first)));
    } else {
        s.push_str(&format!(
            " The first is from {}{by_first} [1], the last from {}{by_last} [{k}].",
            date(first),
            date(last)
        ));
        if k > 2 {
            let between: Vec<String> = (2..k).map(|i| format!("[{i}]")).collect();
            s.push_str(&format!(" Between them: {}.", between.join(" ")));
        }
    }
    out.answer = s;
    out.latency_ms = u32::try_from(t0.elapsed().as_millis()).unwrap_or(u32::MAX);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_keep_first_and_last_and_spread_the_rest() {
        assert_eq!(picks(0), Vec::<i64>::new());
        assert_eq!(picks(3), vec![0, 1, 2]);
        assert_eq!(picks(5), vec![0, 1, 2, 3, 4]);
        assert_eq!(picks(1477), vec![0, 369, 738, 1107, 1476]);
        assert_eq!(picks(6), vec![0, 1, 2, 3, 5]);
    }

    #[test]
    fn counts_read_like_the_canvas_counter() {
        assert_eq!(entries(1), "1 entry");
        assert_eq!(entries(1477), "1,477 entries");
        assert_eq!(thousands(16_280), "16,280");
        assert_eq!(thousands(1_000_000), "1,000,000");
    }
}

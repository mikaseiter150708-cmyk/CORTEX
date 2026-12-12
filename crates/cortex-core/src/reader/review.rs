//! Daily Review (02 §8.4): every day from 04:00 a few highlights come back — 5 by default, 3 to 15 —
//! chosen by weight `w = age_factor × (1 + connected_new) × strength` without replacement, the date
//! as seed, so the same day always draws the same highlights (02 test 32). The day's draw is kept,
//! so marking one as done does not change the others.
//!
//! * `age_factor = min(1, days since last shown / 30)` (never shown: since it was made);
//! * `connected_new` = own entries made after the highlight that match it, at most 5;
//! * `strength` grows with `Keep`, shrinks with `Less often`.
//!
//! `Turn into card` makes a cloze card in Learn (15 A4 "Reader-Highlight → Cloze"), accepted at
//! once because the person asked for it; it is then scheduled by Learn like every card.
#![allow(
    clippy::format_push_string,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::type_complexity,
    clippy::format_collect,
    reason = "texts built up from parts, steps of the spec kept in one function, SQL rows as tuples"
)]

use super::{connected, highlight, Connected, HighlightOut};
use crate::error::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};

/// The setting with the number of highlights per day.
pub const COUNT_SETTING: &str = "reader.review.count";
/// The day's draw (`{"day": "2026-12-06", "ids": […]}`).
pub const SESSION_SETTING: &str = "reader.review.session";
/// Default per day.
pub const DEFAULT_COUNT: usize = 5;
/// The day starts at this hour (local), as in Learn.
pub const DAY_START_HOUR: i8 = 4;
/// The Learn deck of Reader cards.
pub const DECK: &str = "Reader";

const DAY: i64 = 86_400_000;

/// The review day of `now` (it starts at 04:00 local) and its first moment.
#[must_use]
pub fn review_day(now: i64, tz: &jiff::tz::TimeZone) -> (String, i64) {
    let t = jiff::Timestamp::from_millisecond(now - i64::from(DAY_START_HOUR) * 3_600_000)
        .unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    let date = tz.to_datetime(t).date();
    let start = date
        .at(DAY_START_HOUR, 0, 0, 0)
        .to_zoned_datetime(tz.clone())
        .map_or(now, |s| s.timestamp().as_millisecond());
    (date.to_string(), start)
}

/// One highlight's weight.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Weight {
    /// `hl_…`
    pub id: String,
    /// `age_factor`.
    pub age: f64,
    /// `connected_new` (≤ 5).
    pub connected_new: u32,
    /// Strength.
    pub strength: f64,
    /// The product.
    pub w: f64,
}

/// The weights of every highlight at `now`.
pub fn weights(conn: &Connection, now: i64, day_start: i64) -> Result<Vec<Weight>> {
    let mut st = conn.prepare(
        "SELECT h.id, h.strength, coalesce(h.last_shown_at, h.created_at), h.last_shown_at, h.created_at, r.text \
           FROM highlights h JOIN records r ON r.id = h.record_id ORDER BY h.created_at, h.id",
    )?;
    let rows: Vec<(String, f64, i64, Option<i64>, i64, String)> = st
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, strength, since, shown, created, text) in rows {
        // shown today: it rests
        let age = if shown.is_some_and(|s| s >= day_start) {
            0.0
        } else {
            #[allow(clippy::cast_precision_loss, reason = "days")]
            {
                ((now - since).max(0) as f64 / DAY as f64 / 30.0).min(1.0)
            }
        };
        let cn = u32::try_from(connected(conn, &text, Some(created), 5)?.len()).unwrap_or(0);
        out.push(Weight {
            w: age * (1.0 + f64::from(cn)) * strength,
            id,
            age,
            connected_new: cn,
            strength,
        });
    }
    Ok(out)
}

/// Seeded draw without replacement by weight (Efraimidis–Spirakis: key `u^(1/w)`, the largest `k`
/// keys win). The same seed and weights give the same ids, in the same order.
#[must_use]
pub fn pick(weights: &[(String, f64)], seed: &str, k: usize) -> Vec<String> {
    use sha2::Digest as _;
    let mut keyed: Vec<(f64, &String)> = weights
        .iter()
        .filter(|(_, w)| *w > 0.0)
        .map(|(id, w)| {
            let h = sha2::Sha256::digest(format!("{seed}|{id}").as_bytes());
            let x = u64::from_be_bytes([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]]);
            #[allow(clippy::cast_precision_loss, reason = "a uniform number in (0, 1)")]
            let u = ((x >> 11) as f64 + 0.5) / (1u64 << 53) as f64;
            (u.powf(1.0 / w), id)
        })
        .collect();
    keyed.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.1.cmp(b.1))
    });
    keyed
        .into_iter()
        .take(k)
        .map(|(_, id)| id.clone())
        .collect()
}

/// A card of the review.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewCard {
    /// The highlight.
    pub highlight: HighlightOut,
    /// `SINCE THEN YOU THOUGHT`: up to three later own entries.
    pub since: Vec<Connected>,
}

/// Today's review.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Session {
    /// The review day (`YYYY-MM-DD`, starting 04:00).
    pub day: String,
    /// Highlights still to look at today.
    pub cards: Vec<ReviewCard>,
    /// Drawn today.
    pub drawn: usize,
    /// Done today.
    pub done: usize,
    /// All highlights.
    pub total: usize,
    /// The empty line (02 §8.4) when nothing is due.
    pub empty: Option<String>,
}

fn count(conn: &Connection) -> Result<usize> {
    Ok(crate::db::get_setting(conn, COUNT_SETTING)?
        .and_then(|v| v.as_u64())
        .map_or(DEFAULT_COUNT, |n| {
            usize::try_from(n).unwrap_or(DEFAULT_COUNT)
        })
        .clamp(3, 15))
}

/// The draw of a day (kept in the settings; computed on the first look of the day).
pub fn draw(conn: &Connection, now: i64, tz: &jiff::tz::TimeZone) -> Result<(String, Vec<String>)> {
    let (day, start) = review_day(now, tz);
    if let Some(v) = crate::db::get_setting(conn, SESSION_SETTING)? {
        if v["day"].as_str() == Some(day.as_str()) {
            let ids = v["ids"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            return Ok((day, ids));
        }
    }
    let w: Vec<(String, f64)> = weights(conn, now, start)?
        .into_iter()
        .map(|x| (x.id, x.w))
        .collect();
    let ids = pick(&w, &day, count(conn)?);
    crate::db::set_setting(conn, SESSION_SETTING, &json!({"day": day, "ids": ids}), now)?;
    Ok((day, ids))
}

/// Today's review (02 §8.4).
pub fn session(conn: &Connection, now: i64, tz: &jiff::tz::TimeZone) -> Result<Session> {
    let (day, ids) = draw(conn, now, tz)?;
    let (_, start) = review_day(now, tz);
    let total: i64 = conn.query_row("SELECT count(*) FROM highlights", [], |r| r.get(0))?;
    let mut cards = Vec::new();
    let mut done = 0;
    for id in &ids {
        let shown: Option<Option<i64>> = conn
            .query_row(
                "SELECT last_shown_at FROM highlights WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        match shown {
            None => {}
            Some(Some(s)) if s >= start => done += 1,
            Some(_) => {
                let h = highlight(conn, id)?;
                let since = connected(conn, &h.text, Some(h.created_at), 3)?;
                cards.push(ReviewCard {
                    highlight: h,
                    since,
                });
            }
        }
    }
    let total = usize::try_from(total).unwrap_or(0);
    let empty = cards.is_empty().then(|| {
        format!(
            "Nothing to review today. {} highlight{} rest until they matter again.",
            crate::selection::thousands(total),
            if total == 1 { "" } else { "s" }
        )
    });
    Ok(Session {
        day,
        drawn: ids.len(),
        done,
        cards,
        total,
        empty,
    })
}

/// A review action: `keep`, `less`, `card`, `done`. Each marks the highlight as shown today.
pub fn act(conn: &Connection, highlight_id: &str, action: &str, now: i64) -> Result<Value> {
    let h = highlight(conn, highlight_id)?;
    let factor = match action {
        "keep" => 1.25,
        "less" => 0.8,
        "card" | "done" => 1.0,
        _ => {
            return Err(Error::Invalid(
                "the action is keep, less, card or done".into(),
            ))
        }
    };
    let mut card = None;
    if action == "card" {
        card = Some(to_card(conn, &h, now)?);
    }
    conn.execute(
        "UPDATE highlights SET strength = min(4.0, max(0.25, strength * ?2)), last_shown_at = ?3, \
           shown_count = shown_count + 1, card_note_id = coalesce(?4, card_note_id) WHERE id = ?1",
        params![highlight_id, factor, now, card],
    )?;
    let after = highlight(conn, highlight_id)?;
    Ok(json!({"highlight": after, "card_note_id": card, "action": action}))
}

/// The cloze card of a highlight (15 A4 "Reader-Highlight → Cloze aus dem markierten Satz"): the
/// marked words with their longest content word as the gap, the article's title as the extra
/// field, the highlight as the source. Accepted at once: the person asked for it.
pub fn to_card(conn: &Connection, h: &HighlightOut, now: i64) -> Result<String> {
    if let Some(c) = &h.card_note_id {
        let exists = conn
            .query_row("SELECT 1 FROM card_notes WHERE id = ?1", [c], |_| Ok(()))
            .optional()?
            .is_some();
        if exists {
            return Ok(c.clone());
        }
    }
    let word = h
        .text
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .filter(|w| w.chars().count() >= 4 && !crate::recall::query::is_stop(&w.to_lowercase()))
        .max_by_key(|w| w.chars().count())
        .ok_or_else(|| Error::Invalid("this highlight has no word to hide".into()))?;
    let cloze = h.text.replacen(word, &format!("{{{{c1::{word}}}}}"), 1);
    let deck = match crate::learn::store::deck_by_name(conn, DECK)? {
        Some(d) => d,
        None => crate::learn::store::create_deck(conn, DECK, now)?,
    };
    let (id, _) = crate::learn::store::add_note(
        conn,
        &crate::learn::store::NewNote {
            note_type: "cloze".into(),
            deck_id: deck,
            fields: vec![cloze, h.title.clone()],
            tags: "reader".into(),
            source: Some(("highlight".into(), h.id.clone())),
            quote: Some(h.text.clone()),
            created_by: "user".into(),
        },
        now,
    )?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_draw_is_seeded_and_weighted() {
        let w: Vec<(String, f64)> = (0..40)
            .map(|i| {
                (
                    format!("hl_{i:02}"),
                    if i % 4 == 0 {
                        0.0
                    } else {
                        1.0 + f64::from(i) / 10.0
                    },
                )
            })
            .collect();
        let a = pick(&w, "2026-12-06", 5);
        assert_eq!(a, pick(&w, "2026-12-06", 5));
        assert_eq!(a.len(), 5);
        assert_ne!(a, pick(&w, "2026-12-07", 5));
        // weight 0 is never drawn
        assert!(a
            .iter()
            .all(|id| !w.iter().any(|(x, ww)| x == id && *ww == 0.0)));
        let ids: std::collections::HashSet<&String> = a.iter().collect();
        assert_eq!(ids.len(), 5, "without replacement");
    }

    #[test]
    fn the_review_day_starts_at_four() {
        let tz = jiff::tz::TimeZone::get("Europe/Zurich").unwrap();
        // 2026-12-06 03:30 Zurich is still the 5th
        let t: jiff::Timestamp = "2026-12-06T02:30:00Z".parse().unwrap();
        assert_eq!(review_day(t.as_millisecond(), &tz).0, "2026-12-05");
        let t: jiff::Timestamp = "2026-12-06T03:30:00Z".parse().unwrap();
        assert_eq!(review_day(t.as_millisecond(), &tz).0, "2026-12-06");
    }
}

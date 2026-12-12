//! Reinforcement and forgetting (05 §16): every memory object has a strength that fades along a
//! forgetting curve and grows again when it helps. The state lives in `memory_strength` (`s`,
//! `stability_days`, `last_event_at`, `reinforce_count`, V0037); the current strength is computed on
//! read, nothing is rewritten at night. The object's own `strength` column mirrors `s` so its index
//! and the recall ranking (which decays it from the object's last change) see the same value.
//!
//! Strength never deletes anything (§16.3); it only weights. The only thing it proposes is archiving
//! weak rules (§16.4), and archiving is undone with one click.

use crate::error::Result;
use crate::recall::index::tau0;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// `S_floor` of §16.1.
pub const S_FLOOR: f64 = 0.05;
const DAY_MS: f64 = 86_400_000.0;

/// An event of §16.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Delivered by recall and marked helpful.
    Helpful,
    /// Delivered by recall, no feedback.
    Recalled,
    /// Marked not helpful.
    Unhelpful,
    /// Confirmed again from a new record (merge, duplicate).
    Reconfirmed,
    /// Confirmed or edited by the person.
    HumanConfirmed,
    /// A lesson was violated: a broken rule becomes more important, not weaker.
    Violated,
}

/// The stored state of one object.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct State {
    /// `s` at `last_event_at`.
    pub s: f64,
    /// `None` = never decays.
    pub stability_days: Option<f64>,
    /// UTC ms.
    pub last_event_at: i64,
    /// How often it was reinforced.
    pub reinforce_count: i64,
}

/// `S(t)` of §16.1.
#[must_use]
pub fn current(st: &State, now: i64) -> f64 {
    let s = st.s.clamp(0.0, 1.0);
    let Some(tau) = st.stability_days else {
        return s;
    };
    if s <= S_FLOOR {
        return s;
    }
    let days = ((now - st.last_event_at).max(0) as f64) / DAY_MS;
    S_FLOOR + (s - S_FLOOR) * (-days / tau).exp()
}

/// The object table behind a type, with its id column.
#[must_use]
pub fn table(object_type: &str) -> Option<&'static str> {
    Some(match object_type {
        "fact" => "facts",
        "note" => "notes",
        "lesson" => "lessons",
        "preference" => "preferences",
        "decision" => "decisions",
        "direction" => "directions",
        "entity" => "entities",
        "dead_end" => "dead_ends",
        _ => return None,
    })
}

/// τ0 of the object: the type, and the severity of a lesson.
fn tau_of(conn: &Connection, object_type: &str, id: &str) -> Result<Option<f64>> {
    if object_type == "lesson" {
        let sev: Option<String> = conn
            .query_row("SELECT severity FROM lessons WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        return Ok(tau0("lesson", sev.as_deref()));
    }
    if object_type == "dead_end" {
        return Ok(None);
    }
    Ok(tau0(object_type, None))
}

/// The start values of §16.1: `0.9` for what a person made or confirmed, `0.6` for what was
/// extracted; the object's own strength column when it is higher (it may have been set by an earlier
/// step), and its creation time as the last event.
fn initial(conn: &Connection, object_type: &str, id: &str, now: i64) -> Result<Option<State>> {
    let Some(t) = table(object_type) else {
        return Ok(None);
    };
    let has_strength = !matches!(object_type, "entity" | "dead_end" | "decision");
    let sql = if has_strength {
        format!("SELECT created_by, created_at, strength FROM {t} WHERE id = ?1")
    } else {
        format!("SELECT created_by, created_at, NULL FROM {t} WHERE id = ?1")
    };
    let row: Option<(String, i64, Option<f64>)> = conn
        .query_row(&sql, [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let Some((by, created, _stored)) = row else {
        return Ok(None);
    };
    let human = by == "user" || by == "human";
    let start = if human { 0.9 } else { 0.6 };
    Ok(Some(State {
        s: start,
        stability_days: tau_of(conn, object_type, id)?,
        last_event_at: created.min(now),
        reinforce_count: 0,
    }))
}

/// The state of one object: the stored one, or the start values when no event has reached it yet.
pub fn load(conn: &Connection, object_type: &str, id: &str, now: i64) -> Result<Option<State>> {
    let row: Option<(Option<f64>, Option<f64>, Option<i64>, i64)> = conn
        .query_row(
            "SELECT s, stability_days, last_event_at, reinforce_count FROM memory_strength \
              WHERE object_type = ?1 AND object_id = ?2",
            params![object_type, id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    if let Some((Some(s), stab, Some(at), n)) = row {
        return Ok(Some(State {
            s,
            stability_days: stab,
            last_event_at: at,
            reinforce_count: n,
        }));
    }
    initial(conn, object_type, id, now)
}

/// The step of §16.2 on a state, after `s ← S(now)`. `tau` is τ0 of the object (`None`: no decay).
#[must_use]
pub fn step(st: &State, ev: Event, tau: Option<f64>, now: i64) -> State {
    let mut s = current(st, now);
    let mut stab = st.stability_days;
    let mut n = st.reinforce_count;
    let scale = |f: &dyn Fn(f64, f64) -> f64| -> Option<f64> {
        match (stab, tau) {
            (Some(cur), Some(t0)) => Some(f(cur, t0)),
            _ => None,
        }
    };
    match ev {
        Event::Helpful => {
            s += 0.25 * (1.0 - s);
            n += 1;
            stab = scale(&|cur, t0| (cur * 1.5).min(4.0 * t0));
        }
        Event::Recalled => s += 0.05 * (1.0 - s),
        Event::Unhelpful => {
            s *= 0.8;
            stab = scale(&|cur, t0| (cur * 0.8).max(0.5 * t0));
        }
        Event::Reconfirmed => {
            s += 0.2 * (1.0 - s);
            n += 1;
            stab = scale(&|cur, t0| (cur * 1.3).min(4.0 * t0));
        }
        Event::HumanConfirmed => {
            s = s.max(0.9);
            stab = tau.map(|t0| 2.0 * t0);
        }
        Event::Violated => s = 1.0,
    }
    State {
        s: s.clamp(0.0, 1.0),
        stability_days: stab,
        last_event_at: now,
        reinforce_count: n,
    }
}

/// Write a state and mirror `s` into the object's own column.
pub fn store(conn: &Connection, object_type: &str, id: &str, st: &State) -> Result<()> {
    conn.execute(
        "INSERT INTO memory_strength(object_type, object_id, last_decay_at, s, stability_days, last_event_at, \
           reinforce_count) VALUES (?1, ?2, ?3, ?4, ?5, ?3, ?6) \
         ON CONFLICT(object_type, object_id) DO UPDATE SET s = excluded.s, \
           stability_days = excluded.stability_days, last_event_at = excluded.last_event_at, \
           reinforce_count = excluded.reinforce_count",
        params![
            object_type,
            id,
            st.last_event_at,
            st.s,
            st.stability_days,
            st.reinforce_count
        ],
    )?;
    if let Some(t) = table(object_type) {
        if !matches!(object_type, "entity" | "dead_end" | "decision") {
            conn.execute(
                &format!("UPDATE {t} SET strength = ?2 WHERE id = ?1 AND strength <> ?2"),
                params![id, st.s],
            )?;
        }
    }
    Ok(())
}

/// One event on one object (§16.2). `None` when the object does not exist.
pub fn apply(
    conn: &Connection,
    object_type: &str,
    id: &str,
    ev: Event,
    now: i64,
) -> Result<Option<(f64, f64)>> {
    let Some(st) = load(conn, object_type, id, now)? else {
        return Ok(None);
    };
    let before = current(&st, now);
    let tau = tau_of(conn, object_type, id)?;
    let next = step(&st, ev, tau, now);
    store(conn, object_type, id, &next)?;
    Ok(Some((before, next.s)))
}

/// The strength of an object now (§16.1), as the recall weighting uses it.
pub fn now_of(conn: &Connection, object_type: &str, id: &str, now: i64) -> Result<Option<f64>> {
    Ok(load(conn, object_type, id, now)?.map(|st| current(&st, now)))
}

/// What the nightly settlement did (S8).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Settled {
    /// Objects that moved.
    pub objects: u64,
    /// Events applied.
    pub events: u64,
}

/// S8 of §15.2: every recall since `since` (helpful, not helpful, or no feedback), every lesson event
/// (violated, confirmed or edited by the person, corrected again) is applied to the objects it
/// concerns, in time order. Recalls answered with feedback after a settlement already counted them
/// as plain recalls (the feedback route moves the mirror at once, §18.12).
pub fn settle(conn: &Connection, since: i64, now: i64) -> Result<Settled> {
    let mut evs: Vec<(i64, String, String, Event)> = Vec::new();
    {
        let mut st = conn.prepare(
            "SELECT l.created_at, i.object_type, i.object_id, l.helpful FROM recall_items i \
               JOIN recall_log l ON l.id = i.recall_id \
              WHERE l.created_at > ?1 AND l.created_at <= ?2",
        )?;
        let rows = st.query_map(params![since, now], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })?;
        for row in rows {
            let (at, ty, id, h) = row?;
            let ev = match h {
                Some(1) => Event::Helpful,
                Some(_) => Event::Unhelpful,
                None => Event::Recalled,
            };
            evs.push((at, ty, id, ev));
        }
    }
    {
        let mut st = conn.prepare(
            "SELECT at, lesson_id, event FROM lesson_events \
              WHERE at > ?1 AND at <= ?2 AND event IN ('violated','confirmed','edited','corrected_again')",
        )?;
        let rows = st.query_map(params![since, now], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (at, id, e) = row?;
            let ev = match e.as_str() {
                "violated" => Event::Violated,
                "corrected_again" => Event::Reconfirmed,
                _ => Event::HumanConfirmed,
            };
            evs.push((at, "lesson".into(), id, ev));
        }
    }
    evs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    let mut out = Settled::default();
    let mut seen = std::collections::BTreeSet::new();
    for (at, ty, id, ev) in evs {
        if table(&ty).is_none() {
            continue;
        }
        if apply(conn, &ty, &id, ev, at)?.is_some() {
            out.events += 1;
            seen.insert((ty, id));
        }
    }
    out.objects = seen.len() as u64;
    Ok(out)
}

/// A rule proposed for archiving (§16.4).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Weak {
    /// `les_…`
    pub id: String,
    /// The rule.
    pub rule: String,
    /// Strength now.
    pub strength: f64,
}

/// S7 / §16.4: active lessons of severity low or medium, weaker than 0.15, never triggered in the
/// last 180 days and not made or confirmed by the person, are archived (reversible; the brief lists
/// them with Undo). High and critical rules are never archived by a run.
pub fn archive_weak(conn: &Connection, now: i64) -> Result<Vec<Weak>> {
    let since = now - 180 * 86_400_000;
    let cand: Vec<(String, String)> = {
        let mut st = conn.prepare(
            "SELECT l.id, l.rule FROM lessons l \
              WHERE l.status = 'active' AND l.severity IN ('low','med') \
                AND l.created_by NOT IN ('user','human') \
                AND COALESCE(l.last_triggered_at, 0) < ?1 \
                AND NOT EXISTS (SELECT 1 FROM lesson_events e WHERE e.lesson_id = l.id \
                                  AND ((e.event = 'triggered' AND e.at >= ?1) OR e.event IN ('confirmed','edited'))) \
                AND NOT EXISTS (SELECT 1 FROM human_overrides h WHERE h.object_type = 'lesson' AND h.object_id = l.id) \
              ORDER BY l.id",
        )?;
        let rows = st.query_map([since], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut out = Vec::new();
    for (id, rule) in cand {
        let Some(s) = now_of(conn, "lesson", &id, now)? else {
            continue;
        };
        if s >= 0.15 {
            continue;
        }
        conn.execute(
            "UPDATE lessons SET status = 'archived', updated_at = ?2 WHERE id = ?1 AND status = 'active'",
            params![id, now],
        )?;
        conn.execute(
            "INSERT INTO lesson_events(lesson_id, event, at) VALUES (?1, 'archived', ?2)",
            params![id, now],
        )?;
        out.push(Weak {
            id,
            rule,
            strength: s,
        });
    }
    Ok(out)
}

/// Undo of an archiving by a run: the rule is active again and counts as confirmed by the person.
pub fn restore(conn: &Connection, lesson_id: &str, now: i64) -> Result<bool> {
    let n = conn.execute(
        "UPDATE lessons SET status = 'active', updated_at = ?2 WHERE id = ?1 AND status = 'archived' \
           AND merged_into IS NULL",
        params![lesson_id, now],
    )?;
    if n == 0 {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO lesson_events(lesson_id, event, at) VALUES (?1, 'restored', ?2)",
        params![lesson_id, now],
    )?;
    apply(conn, "lesson", lesson_id, Event::HumanConfirmed, now)?;
    Ok(true)
}

#[cfg(test)]
#[allow(clippy::float_cmp, reason = "exact values of the formula")]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;

    fn st(s: f64, stab: Option<f64>) -> State {
        State {
            s,
            stability_days: stab,
            last_event_at: 0,
            reinforce_count: 0,
        }
    }

    #[test]
    fn decay_follows_the_curve_of_16_1() {
        let a = st(0.6, Some(120.0));
        assert!((current(&a, 0) - 0.6).abs() < 1e-12);
        let e = (-1.0f64).exp();
        assert!((current(&a, 120 * DAY) - (0.05 + 0.55 * e)).abs() < 1e-12);
        // never below the floor, never decays without stability
        assert!(current(&a, 100_000 * DAY) >= S_FLOOR);
        assert_eq!(current(&st(0.7, None), 9_999 * DAY), 0.7);
    }

    #[test]
    fn events_of_16_2() {
        let base = st(0.6, Some(120.0));
        let h = step(&base, Event::Helpful, Some(120.0), 0);
        assert!((h.s - 0.7).abs() < 1e-12);
        assert_eq!(h.stability_days, Some(180.0));
        assert_eq!(h.reinforce_count, 1);
        let r = step(&base, Event::Recalled, Some(120.0), 0);
        assert!((r.s - 0.62).abs() < 1e-12);
        assert_eq!(r.stability_days, Some(120.0));
        let u = step(&base, Event::Unhelpful, Some(120.0), 0);
        assert!((u.s - 0.48).abs() < 1e-12);
        assert_eq!(u.stability_days, Some(96.0));
        let c = step(&base, Event::Reconfirmed, Some(120.0), 0);
        assert!((c.s - 0.68).abs() < 1e-12);
        assert_eq!(c.stability_days, Some(156.0));
        let p = step(&base, Event::HumanConfirmed, Some(120.0), 0);
        assert_eq!(p.s, 0.9);
        assert_eq!(p.stability_days, Some(240.0));
        let v = step(&base, Event::Violated, Some(120.0), 0);
        assert_eq!(v.s, 1.0);
    }

    #[test]
    fn stability_is_capped_at_four_and_half_tau() {
        let mut a = st(0.6, Some(120.0));
        for _ in 0..20 {
            a = step(&a, Event::Helpful, Some(120.0), 0);
        }
        assert_eq!(a.stability_days, Some(480.0));
        for _ in 0..20 {
            a = step(&a, Event::Unhelpful, Some(120.0), 0);
        }
        assert_eq!(a.stability_days, Some(60.0));
    }

    #[test]
    fn the_event_starts_from_the_decayed_value() {
        let a = st(0.6, Some(120.0));
        let later = 120 * DAY;
        let s_now = current(&a, later);
        let h = step(&a, Event::Recalled, Some(120.0), later);
        assert!((h.s - (s_now + 0.05 * (1.0 - s_now))).abs() < 1e-12);
        assert_eq!(h.last_event_at, later);
    }
}

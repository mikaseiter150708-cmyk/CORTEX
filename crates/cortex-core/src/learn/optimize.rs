//! FSRS parameters fitted to the person's own review history (15 A3, test 6), in plain Rust: the
//! log loss of the predicted recall against what actually happened, minimised with Adam on
//! numerical gradients inside the reference library's parameter bounds. Runs from 1,000 reviews;
//! the result is kept only when it predicts better, and the before/after metric is stored and
//! shown honestly.

use super::fsrs::{Memory, Params, Rating, DEFAULT_PARAMS};
use super::store::deck_tree;
use super::{int, invalid, Env};
use crate::Result;
use rusqlite::{params, Connection};
use serde::Serialize;

/// Reviews needed before optimising.
pub const MIN_REVIEWS: usize = 1_000;
/// Most reviews used for one fit (newest cards first; keeps the work bounded, 20 §1).
pub const MAX_REVIEWS: usize = 60_000;

/// Parameter bounds of FSRS-6 (as `fsrs-rs` clips them).
pub const BOUNDS: [(f64, f64); 21] = [
    (0.001, 100.0),
    (0.001, 100.0),
    (0.001, 100.0),
    (0.001, 100.0),
    (1.0, 10.0),
    (0.001, 4.0),
    (0.001, 4.0),
    (0.001, 0.75),
    (0.0, 4.5),
    (0.0, 0.8),
    (0.001, 3.5),
    (0.001, 5.0),
    (0.001, 0.25),
    (0.001, 0.9),
    (0.0, 4.0),
    (0.0, 1.0),
    (1.0, 6.0),
    (0.0, 2.0),
    (0.0, 2.0),
    (0.0, 0.8),
    (0.1, 0.8),
];

/// One card's history: (rating, whole days since the review before; 0 for the first).
pub type History = Vec<(Rating, u32)>;

/// The fit's outcome.
#[derive(Debug, Clone, Serialize)]
pub struct Fit {
    /// Reviews used.
    pub reviews: usize,
    /// Log loss with the parameters before.
    pub log_loss_before: f64,
    /// Log loss after.
    pub log_loss_after: f64,
    /// RMSE (binned) before.
    pub rmse_before: f64,
    /// RMSE after.
    pub rmse_after: f64,
    /// The new weights were kept (they predict better).
    pub kept: bool,
    /// The weights in use now.
    pub params: Vec<f64>,
}

/// (predicted recall, recalled) of every long-term review.
fn predictions(p: &Params, data: &[History]) -> Vec<(f64, bool)> {
    let mut out = Vec::new();
    for h in data {
        let mut m: Option<Memory> = None;
        for &(g, days) in h {
            if let Some(mm) = m {
                if days >= 1 {
                    let r = p.retrievability(f64::from(days), mm.stability);
                    out.push((r, g != Rating::Again));
                }
            }
            m = Some(p.next(m, f64::from(days), g));
        }
    }
    out
}

/// Mean binary cross-entropy.
#[must_use]
pub fn log_loss(p: &Params, data: &[History]) -> f64 {
    let pr = predictions(p, data);
    if pr.is_empty() {
        return 0.0;
    }
    let sum: f64 = pr
        .iter()
        .map(|(r, y)| {
            let r = r.clamp(1e-4, 1.0 - 1e-4);
            if *y {
                -r.ln()
            } else {
                -(1.0 - r).ln()
            }
        })
        .sum();
    #[allow(clippy::cast_precision_loss, reason = "counts")]
    let n = pr.len() as f64;
    sum / n
}

/// RMSE between predicted and actual recall, in 20 bins of predicted recall, weighted by count.
#[must_use]
pub fn rmse_bins(p: &Params, data: &[History]) -> f64 {
    let pr = predictions(p, data);
    let mut bins = [(0.0f64, 0.0f64, 0usize); 20];
    for (r, y) in &pr {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "0..20"
        )]
        let i = ((r * 20.0).floor() as usize).min(19);
        bins[i].0 += r;
        bins[i].1 += if *y { 1.0 } else { 0.0 };
        bins[i].2 += 1;
    }
    let total: usize = bins.iter().map(|b| b.2).sum();
    if total == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss, reason = "counts")]
    let s: f64 = bins
        .iter()
        .filter(|b| b.2 > 0)
        .map(|(pr, act, n)| {
            let n = *n as f64;
            (pr / n - act / n).powi(2) * n
        })
        .sum::<f64>()
        / total as f64;
    s.sqrt()
}

fn clip(w: &mut [f64]) {
    for (x, (lo, hi)) in w.iter_mut().zip(BOUNDS) {
        *x = x.clamp(lo, hi);
    }
}

/// Fit FSRS-6 weights to the histories, starting from `start` (Adam, numerical gradients).
#[must_use]
pub fn fit(start: &Params, data: &[History], iterations: usize) -> Vec<f64> {
    let mut w: Vec<f64> = if start.w.len() == 21 {
        start.w.clone()
    } else {
        DEFAULT_PARAMS.to_vec()
    };
    clip(&mut w);
    let (lr, b1, b2, eps) = (0.03, 0.9, 0.999, 1e-8);
    let mut m = vec![0.0; w.len()];
    let mut v = vec![0.0; w.len()];
    let loss = |w: &[f64]| log_loss(&Params { w: w.to_vec() }, data);
    let mut best = (loss(&w), w.clone());
    for t in 1..=iterations {
        let mut g = vec![0.0; w.len()];
        for i in 0..w.len() {
            let h = 1e-4 * w[i].abs().max(1.0);
            let mut a = w.clone();
            let mut b = w.clone();
            a[i] = (a[i] + h).clamp(BOUNDS[i].0, BOUNDS[i].1);
            b[i] = (b[i] - h).clamp(BOUNDS[i].0, BOUNDS[i].1);
            let d = a[i] - b[i];
            if d > 0.0 {
                g[i] = (loss(&a) - loss(&b)) / d;
            }
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_possible_wrap,
            reason = "t is small"
        )]
        let ti = t as i32;
        for i in 0..w.len() {
            m[i] = b1 * m[i] + (1.0 - b1) * g[i];
            v[i] = b2 * v[i] + (1.0 - b2) * g[i] * g[i];
            let mh = m[i] / (1.0 - b1.powi(ti));
            let vh = v[i] / (1.0 - b2.powi(ti));
            // the step is relative to the size of the weight (the stabilities w0..w3 span 100×)
            let scale = w[i].abs().max(0.1);
            w[i] -= lr * scale * mh / (vh.sqrt() + eps);
        }
        clip(&mut w);
        let l = loss(&w);
        if l < best.0 {
            best = (l, w.clone());
        }
    }
    best.1
}

/// The review histories of a deck tree (cards whose history starts at "new"), newest cards
/// first, at most [`MAX_REVIEWS`] reviews.
pub fn histories(conn: &Connection, env: &Env, deck_id: &str) -> Result<Vec<History>> {
    let ids = deck_tree(conn, deck_id)?;
    let list = ids
        .iter()
        .map(|i| format!("'{}'", i.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(",");
    let mut st = conn.prepare(&format!(
        "SELECT v.card_id, v.rating, v.reviewed_at, v.state_before FROM reviews v
         JOIN cards c ON c.id = v.card_id JOIN card_notes n ON n.id = c.card_note_id
         WHERE n.deck_id IN ({list}) AND v.kind IN ('scheduled','import')
         ORDER BY v.card_id DESC, v.reviewed_at"
    ))?;
    let mut rows = st.query([])?;
    let mut out: Vec<History> = Vec::new();
    let mut cur: Option<(String, History, i64, bool)> = None;
    let mut total = 0usize;
    let flush =
        |c: Option<(String, History, i64, bool)>, out: &mut Vec<History>, total: &mut usize| {
            if let Some((_, h, _, ok)) = c {
                if ok && !h.is_empty() {
                    *total += h.len();
                    out.push(h);
                }
            }
        };
    while let Some(r) = rows.next()? {
        let (card, rating, at, before): (String, i64, i64, String) =
            (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
        let Some(g) = Rating::from_i64(rating) else {
            continue;
        };
        let day = env.days.day_of(at);
        match &mut cur {
            Some((id, h, last, _)) if *id == card => {
                h.push((g, u32::try_from(day - *last).unwrap_or(0)));
                *last = day;
            }
            _ => {
                flush(cur.take(), &mut out, &mut total);
                if total >= MAX_REVIEWS {
                    return Ok(out);
                }
                cur = Some((card, vec![(g, 0)], day, before == "new"));
            }
        }
    }
    flush(cur, &mut out, &mut total);
    Ok(out)
}

/// Optimise the FSRS parameters of a deck from its history (from [`MIN_REVIEWS`] reviews). The
/// new weights are stored only when they predict the history better; before/after go to
/// `fsrs_params.metric_before/after` either way.
pub fn optimize(conn: &Connection, env: &Env, deck_id: &str) -> Result<Fit> {
    let data = histories(conn, env, deck_id)?;
    let reviews: usize = data.iter().map(Vec::len).sum();
    if reviews < MIN_REVIEWS {
        return Err(invalid(format!(
            "optimising needs {MIN_REVIEWS} reviews; this deck has {reviews}"
        )));
    }
    let sched = super::store::scheduler_for(conn, deck_id)?;
    let before = sched.params.clone();
    let w = fit(&before, &data, 120);
    let after = Params { w };
    let (lb, la) = (log_loss(&before, &data), log_loss(&after, &data));
    let kept = la < lb;
    let used = if kept { after.clone() } else { before.clone() };
    super::store::set_scheduler(conn, deck_id, sched.algo, sched.retention, Some(&used.w))?;
    conn.execute(
        "UPDATE fsrs_params SET optimized_at = ?2, review_count = ?3, metric_before = ?4, metric_after = ?5
         WHERE deck_id = ?1",
        params![deck_id, env.now, int(reviews), lb, la.min(lb)],
    )?;
    Ok(Fit {
        reviews,
        log_loss_before: lb,
        log_loss_after: la.min(lb),
        rmse_before: rmse_bins(&before, &data),
        rmse_after: rmse_bins(&used, &data),
        kept,
        params: used.w,
    })
}

/// Is a monthly optimisation due (enough reviews, last one 30 days ago or never)?
pub fn due(conn: &Connection, env: &Env, deck_id: &str) -> Result<bool> {
    let last: Option<i64> = conn
        .query_row(
            "SELECT optimized_at FROM fsrs_params WHERE deck_id = ?1",
            [deck_id],
            |r| r.get(0),
        )
        .unwrap_or(None);
    if last.is_some_and(|l| env.now - l < 30 * 86_400_000) {
        return Ok(false);
    }
    let reviews: usize = histories(conn, env, deck_id)?.iter().map(Vec::len).sum();
    Ok(reviews >= MIN_REVIEWS)
}

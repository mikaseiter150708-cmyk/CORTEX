//! Hub score (05 §15.3, sleep task S4): how central a note or an entity is in the link graph.
//!
//! ```text
//! deg_w(x)   = Σ link weights (in and out) + 0.2 · mention_count
//! pr(x)      = PageRank on the link graph (d = 0.85, 30 iterations, weights = links.weight)
//! recency(x) = 2^(−days since last mention / 90)
//! hub_score  = 0.5 · pr_norm + 0.3 · deg_norm + 0.2 · recency     (*_norm = percentile rank in [0,1])
//! ```
//! Percentile ranks are taken per object type (notes among notes, entities among entities); ties
//! share the mean rank, so equal inputs give equal scores.

use crate::error::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::HashMap;

/// `PageRank` over weighted directed edges (`from`, `to`, `weight`); dangling mass is spread evenly.
#[must_use]
pub fn pagerank(n: usize, edges: &[(usize, usize, f64)], d: f64, iters: usize) -> Vec<f64> {
    if n == 0 {
        return Vec::new();
    }
    let nf = n as f64;
    let mut out_w = vec![0.0; n];
    for &(a, _, w) in edges {
        out_w[a] += w;
    }
    let mut pr = vec![1.0 / nf; n];
    for _ in 0..iters {
        let dangling: f64 = (0..n).filter(|&i| out_w[i] <= 0.0).map(|i| pr[i]).sum();
        let mut next = vec![(1.0 - d) / nf + d * dangling / nf; n];
        for &(a, b, w) in edges {
            if out_w[a] > 0.0 {
                next[b] += d * pr[a] * w / out_w[a];
            }
        }
        pr = next;
    }
    pr
}

/// Percentile rank in `[0, 1]` with ties at their mean rank; one value alone ranks 1.
#[must_use]
pub fn percentile(values: &[f64]) -> Vec<f64> {
    let n = values.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![1.0];
    }
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut out = vec![0.0; n];
    let mut i = 0;
    while i < n {
        let mut j = i;
        while j + 1 < n && values[idx[j + 1]].total_cmp(&values[idx[i]]).is_eq() {
            j += 1;
        }
        let mean = (i + j) as f64 / 2.0;
        for k in i..=j {
            out[idx[k]] = mean / (n - 1) as f64;
        }
        i = j + 1;
    }
    out
}

/// What S4 did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Hubs {
    /// Notes scored.
    pub notes: u64,
    /// Entities scored.
    pub entities: u64,
}

/// S4: compute and store `hub_score` for every note and every active entity.
#[allow(clippy::too_many_lines, reason = "one pass: graph, ranks, write")]
pub fn recompute(conn: &Connection, now: i64) -> Result<Hubs> {
    // nodes: every endpoint of a link, plus every note and active entity
    let mut ids: HashMap<(String, String), usize> = HashMap::new();
    let mut keys: Vec<(String, String)> = Vec::new();
    let mut node = |ty: &str, id: &str| -> usize {
        let k = (ty.to_string(), id.to_string());
        if let Some(&i) = ids.get(&k) {
            return i;
        }
        keys.push(k.clone());
        ids.insert(k, keys.len() - 1);
        keys.len() - 1
    };
    let mut objects: Vec<(String, String, f64, i64)> = Vec::new(); // type, id, mentions, last
    {
        let mut st = conn.prepare("SELECT id, updated_at FROM notes")?;
        for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (id, at) = r?;
            objects.push(("note".into(), id, 0.0, at));
        }
        let mut st = conn.prepare(
            "SELECT id, mention_count, COALESCE(last_seen, created_at) FROM entities WHERE status = 'active'",
        )?;
        for r in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })? {
            let (id, m, at) = r?;
            objects.push(("entity".into(), id, m as f64, at));
        }
    }
    for (ty, id, _, _) in &objects {
        node(ty, id);
    }
    let mut edges = Vec::new();
    {
        let mut st =
            conn.prepare("SELECT from_type, from_id, to_type, to_id, weight FROM links")?;
        for r in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, f64>(4)?,
            ))
        })? {
            let (ft, fi, tt, ti, w) = r?;
            let a = node(&ft, &fi);
            let b = node(&tt, &ti);
            edges.push((a, b, w));
        }
    }
    let n = keys.len();
    let pr = pagerank(n, &edges, 0.85, 30);
    let mut deg = vec![0.0; n];
    for &(a, b, w) in &edges {
        deg[a] += w;
        deg[b] += w;
    }
    let mut out = Hubs::default();
    for ty in ["note", "entity"] {
        let mine: Vec<&(String, String, f64, i64)> = objects.iter().filter(|o| o.0 == ty).collect();
        let prs: Vec<f64> = mine
            .iter()
            .map(|o| pr[ids[&(o.0.clone(), o.1.clone())]])
            .collect();
        let degs: Vec<f64> = mine
            .iter()
            .map(|o| deg[ids[&(o.0.clone(), o.1.clone())]] + 0.2 * o.2)
            .collect();
        let prn = percentile(&prs);
        let dgn = percentile(&degs);
        for (i, o) in mine.iter().enumerate() {
            let days = ((now - o.3).max(0) as f64) / 86_400_000.0;
            let recency = 2f64.powf(-days / 90.0);
            let hub = (0.5 * prn[i] + 0.3 * dgn[i] + 0.2 * recency).clamp(0.0, 1.0);
            let t = if ty == "note" { "notes" } else { "entities" };
            conn.execute(
                &format!(
                    "UPDATE {t} SET hub_score = ?2 WHERE id = ?1 AND abs(hub_score - ?2) > 1e-9"
                ),
                params![o.1, hub],
            )?;
        }
        if ty == "note" {
            out.notes = mine.len() as u64;
        } else {
            out.entities = mine.len() as u64;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagerank_sums_to_one_and_favours_the_hub() {
        // 1, 2, 3 all point at 0
        let pr = pagerank(4, &[(1, 0, 1.0), (2, 0, 1.0), (3, 0, 1.0)], 0.85, 30);
        let sum: f64 = pr.iter().sum();
        assert!((sum - 1.0).abs() < 1e-9);
        assert!(pr[0] > pr[1] && (pr[1] - pr[2]).abs() < 1e-12);
    }

    #[test]
    fn percentile_ranks_with_ties() {
        assert_eq!(percentile(&[3.0, 1.0, 2.0]), vec![1.0, 0.0, 0.5]);
        assert_eq!(percentile(&[1.0, 1.0]), vec![0.5, 0.5]);
        assert_eq!(percentile(&[7.0]), vec![1.0]);
    }
}

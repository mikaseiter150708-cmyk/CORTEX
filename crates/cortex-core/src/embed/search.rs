//! Vector search over one embedding set: exact cosine against every stored vector, best first.
//!
//! This is the simple form — one pass over `chunk_vectors`. The two-stage search of 03 §9.3 (binary
//! coarse search in a `vec0` table, exact re-scoring) replaces the body of [`search`] later; callers
//! do not change. Only chunks of current, visible records are found (03 §7), and a space filter is
//! applied before ranking, so a filtered search still fills its `k`.

use super::{normalize, Embedder, EmbeddingSet};
use crate::error::{Error, Result};
use rusqlite::{params, Connection};

/// One hit.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Hit {
    /// `chunks.num`.
    pub chunk_num: i64,
    /// `chk_…`
    pub chunk_id: String,
    /// `record`, `note`, …
    pub owner_type: String,
    /// The record (or note, lesson, …) the chunk belongs to.
    pub owner_id: String,
    /// Space of the owner; `None` is *Unsorted*.
    pub space_id: Option<String>,
    /// Cosine similarity, −1 … 1.
    pub score: f32,
}

/// Options of a search.
#[derive(Debug, Clone, Copy)]
pub struct SearchOpts<'a> {
    /// How many hits at most.
    pub k: usize,
    /// Only these spaces (`spc_…`; the empty string stands for *Unsorted*). `None`: all spaces.
    pub spaces: Option<&'a [&'a str]>,
    /// Only this kind of owner (`record`, `note`, …).
    pub owner_type: Option<&'a str>,
    /// Leave out hits below this similarity (05 §18: 0.30 for e5-small, 0.35 for bge-m3).
    pub min_sim: Option<f32>,
}

impl Default for SearchOpts<'_> {
    fn default() -> Self {
        Self {
            k: 50,
            spaces: None,
            owner_type: None,
            min_sim: None,
        }
    }
}

/// Cosine of the unit query against a stored vector, straight from the stored bytes.
fn score(query: &[f32], f32_bytes: Option<&[u8]>, i8_bytes: &[u8]) -> Option<f32> {
    let (mut dot, mut norm) = (0f64, 0f64);
    if let Some(bytes) = f32_bytes {
        if bytes.len() != query.len() * 4 {
            return None;
        }
        for (q, b) in query.iter().zip(bytes.as_chunks::<4>().0) {
            let x = f64::from(f32::from_le_bytes(*b));
            dot += f64::from(*q) * x;
            norm += x * x;
        }
    } else {
        // the scale is the same for every value and cancels out of a cosine
        if i8_bytes.len() != query.len() {
            return None;
        }
        for (q, b) in query.iter().zip(i8_bytes) {
            let x = f64::from(i8::from_le_bytes([*b]));
            dot += f64::from(*q) * x;
            norm += x * x;
        }
    }
    if norm <= 0.0 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, reason = "a cosine fits f32")]
    let s = (dot / norm.sqrt()) as f32;
    Some(s)
}

/// The `k` chunks of `set` closest to `query` (any length; it is normalised here), best first; equal
/// scores in the order of the chunks.
pub fn search(
    conn: &Connection,
    set: &EmbeddingSet,
    query: &[f32],
    opts: &SearchOpts<'_>,
) -> Result<Vec<Hit>> {
    if query.len() != set.dim {
        return Err(Error::Invalid(format!(
            "the query has {} values, the embedding set has {}",
            query.len(),
            set.dim
        )));
    }
    let mut q = query.to_vec();
    if opts.k == 0 || !normalize(&mut q) {
        return Ok(Vec::new());
    }
    let mut scored: Vec<(f32, i64)> = Vec::new();
    {
        let mut st = conn.prepare_cached(
            "SELECT v.chunk_num, v.v_f32, v.v_i8, \
                    coalesce(CASE WHEN c.record_id IS NULL THEN c.space_id ELSE r.space_id END, '') \
               FROM chunk_vectors v JOIN chunks c ON c.num = v.chunk_num \
               LEFT JOIN records r ON r.id = c.record_id \
              WHERE v.set_id = ?1 AND (c.record_id IS NULL OR (r.is_current = 1 AND r.hidden = 0)) \
                AND (?2 IS NULL OR c.owner_type = ?2)",
        )?;
        let mut rows = st.query(params![set.id, opts.owner_type])?;
        while let Some(row) = rows.next()? {
            if let Some(spaces) = opts.spaces {
                let space = row.get_ref(3)?.as_str().unwrap_or_default();
                if !spaces.contains(&space) {
                    continue;
                }
            }
            let f32_bytes = row.get_ref(1)?.as_blob_or_null().unwrap_or(None);
            let i8_bytes = row.get_ref(2)?.as_blob().unwrap_or_default();
            let Some(s) = score(&q, f32_bytes, i8_bytes) else {
                continue;
            };
            if opts.min_sim.is_some_and(|min| s < min) {
                continue;
            }
            scored.push((s, row.get(0)?));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.truncate(opts.k);
    let mut detail = conn.prepare_cached(
        "SELECT c.id, c.owner_type, c.owner_id, \
                CASE WHEN c.record_id IS NULL THEN c.space_id ELSE r.space_id END \
           FROM chunks c LEFT JOIN records r ON r.id = c.record_id WHERE c.num = ?1",
    )?;
    let mut hits = Vec::with_capacity(scored.len());
    for (s, num) in scored {
        let (chunk_id, owner_type, owner_id, space_id) =
            detail.query_row([num], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        hits.push(Hit {
            chunk_num: num,
            chunk_id,
            owner_type,
            owner_id,
            space_id,
            score: s,
        });
    }
    Ok(hits)
}

/// Search the active set with a text query. `None` means the vector channel is not available — no
/// active set, the provider is not the one the active set was made with (during a change of model
/// search stays on the old set and needs the old model), or the provider did not answer — and recall
/// goes on without it (05 §18: `degraded = ["vector"]`).
pub fn search_text(
    conn: &Connection,
    embedder: &dyn Embedder,
    query: &str,
    opts: &SearchOpts<'_>,
) -> Result<Option<Vec<Hit>>> {
    let Some(set) = super::active_set(conn)? else {
        return Ok(None);
    };
    if !set.matches(embedder) {
        return Ok(None);
    }
    let vector = match embedder.embed_query(query) {
        Ok(v) if v.len() == set.dim => v,
        Ok(_) => return Ok(None),
        Err(e) => {
            tracing::debug!(event = "embed.query_failed", transient = e.transient);
            return Ok(None);
        }
    };
    search(conn, &set, &vector, opts).map(Some)
}

#[cfg(test)]
mod tests {
    use super::super::{quantize, to_le_bytes};
    use super::*;

    #[test]
    fn both_stored_forms_give_the_cosine() {
        let mut q = vec![0.2f32, -0.4, 0.9, 0.1];
        normalize(&mut q);
        let mut v = vec![0.25f32, -0.35, 0.8, 0.0];
        normalize(&mut v);
        let exact = super::super::cosine(&q, &v);
        let (i8s, _) = quantize(&v);
        let from_f32 = score(&q, Some(&to_le_bytes(&v)), &i8s).unwrap();
        let from_i8 = score(&q, None, &i8s).unwrap();
        assert!((from_f32 - exact).abs() < 1e-6);
        assert!((from_i8 - exact).abs() < 0.01, "{from_i8} vs {exact}");
        // wrong lengths and empty vectors are no hits
        assert!(score(&q, Some(&[0u8; 12]), &i8s).is_none());
        assert!(score(&q, None, &i8s[..3]).is_none());
        assert!(score(&q, None, &[0u8; 4]).is_none());
    }
}

//! The space of a record without a model (05 §4.2): the centroid kNN over the stored embeddings, and the
//! keyword prior that stands in while a space has fewer than 20 confident records.
//!
//! ```text
//! centroid(space) = normalised mean of the embeddings of all records with space_id = space and space_conf ≥ 0.8
//! sim_k           = cos(embedding(record), centroid_k)
//! space           = argmax_k sim_k
//! space_conf      = softmax(sim / 0.05)[argmax]
//! ```
//!
//! The embedding of a record is the normalised mean of its chunk vectors in the active embedding set
//! (what the `embed` step wrote). Centroids are kept as running means in `space_centroids` and updated
//! after every batch; [`Centroids::rebuild`] computes them afresh (the consolidation calls it).

use crate::embed::{dequantize, from_le_bytes, normalize, to_le_bytes};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension as _};
use std::collections::{BTreeMap, BTreeSet};

/// Temperature of the softmax over the similarities.
pub const TEMPERATURE: f64 = 0.05;
/// A record counts for its space's centroid from this confidence on.
pub const CONFIDENT: f64 = 0.8;
/// A space has a centroid from this many confident records on.
pub const MIN_CONFIDENT: i64 = 20;

/// The normalised mean of a record's chunk vectors in one embedding set; `None` when the record has no
/// vector there (too short, machine output that is not embedded, no provider yet).
pub fn record_vector(conn: &Connection, set_id: i64, record_id: &str) -> Result<Option<Vec<f32>>> {
    let mut st = conn.prepare_cached(
        "SELECT v.v_f32, v.v_i8, v.scale FROM chunk_vectors v JOIN chunks c ON c.num = v.chunk_num \
          WHERE v.set_id = ?1 AND c.record_id = ?2 ORDER BY c.idx",
    )?;
    let mut rows = st.query(params![set_id, record_id])?;
    let mut sum: Vec<f64> = Vec::new();
    let mut n = 0u32;
    while let Some(row) = rows.next()? {
        let f32_bytes: Option<Vec<u8>> = row.get(0)?;
        let v = if let Some(v) = f32_bytes.as_deref().and_then(from_le_bytes) {
            v
        } else {
            let i8_bytes: Vec<u8> = row.get(1)?;
            let scale: f64 = row.get(2)?;
            #[allow(
                clippy::cast_possible_truncation,
                reason = "the stored scale is an f32"
            )]
            let scale = scale as f32;
            dequantize(&i8_bytes, scale)
        };
        if sum.is_empty() {
            sum = vec![0.0; v.len()];
        }
        if v.len() != sum.len() {
            continue;
        }
        for (s, x) in sum.iter_mut().zip(&v) {
            *s += f64::from(*x);
        }
        n += 1;
    }
    if n == 0 {
        return Ok(None);
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a mean of unit vectors fits f32"
    )]
    let mut mean: Vec<f32> = sum.iter().map(|s| (*s / f64::from(n)) as f32).collect();
    Ok(normalize(&mut mean).then_some(mean))
}

/// One centroid: how many confident records are in it and their mean (not normalised).
#[derive(Debug, Clone, PartialEq)]
pub struct Centroid {
    /// Confident records in the mean.
    pub n: i64,
    /// Mean of their unit vectors.
    pub mean: Vec<f64>,
}

/// The centroids of all spaces for one embedding set.
#[derive(Debug, Clone, PartialEq)]
pub struct Centroids {
    /// `embedding_sets.id`.
    pub set_id: i64,
    by_space: BTreeMap<String, Centroid>,
    dirty: BTreeSet<String>,
}

/// What the kNN says about one record.
#[derive(Debug, Clone, PartialEq)]
pub struct Guess {
    /// `spc_…`
    pub space_id: String,
    /// Confidence 0 … 1.
    pub conf: f64,
}

impl Centroids {
    /// No centroid yet.
    #[must_use]
    pub fn empty(set_id: i64) -> Self {
        Self {
            set_id,
            by_space: BTreeMap::new(),
            dirty: BTreeSet::new(),
        }
    }

    /// Read the stored centroids of a set. When nothing is stored for the set (first run, new embedding
    /// model) they are computed from the records ([`Centroids::rebuild`]).
    pub fn load(conn: &Connection, set_id: i64, now: i64) -> Result<Self> {
        let mut out = Self::empty(set_id);
        {
            let mut st = conn
                .prepare("SELECT space_id, n, mean_f32 FROM space_centroids WHERE set_id = ?1")?;
            let mut rows = st.query([set_id])?;
            while let Some(row) = rows.next()? {
                let space: String = row.get(0)?;
                let n: i64 = row.get(1)?;
                let bytes: Vec<u8> = row.get(2)?;
                if let Some(v) = from_le_bytes(&bytes) {
                    out.by_space.insert(
                        space,
                        Centroid {
                            n,
                            mean: v.iter().map(|x| f64::from(*x)).collect(),
                        },
                    );
                }
            }
        }
        if out.by_space.is_empty() {
            return Self::rebuild(conn, set_id, now);
        }
        Ok(out)
    }

    /// Compute every centroid afresh from the records with `space_conf >= 0.8` and store them.
    pub fn rebuild(conn: &Connection, set_id: i64, now: i64) -> Result<Self> {
        let mut out = Self::empty(set_id);
        let members: Vec<(String, String)> = {
            let mut st = conn.prepare(&format!(
                "SELECT id, space_id FROM records WHERE space_id IS NOT NULL AND space_conf >= ?1 AND {} \
                  ORDER BY num",
                crate::exclude::AI_READABLE_SQL
            ))?;
            let rows = st.query_map([CONFIDENT], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for (record, space) in members {
            if let Some(v) = record_vector(conn, set_id, &record)? {
                out.add(&space, &v);
            }
        }
        conn.execute("DELETE FROM space_centroids WHERE set_id = ?1", [set_id])?;
        out.dirty = out.by_space.keys().cloned().collect();
        out.save(conn, now)?;
        Ok(out)
    }

    /// Take a confident record into its space's running mean.
    pub fn add(&mut self, space: &str, v: &[f32]) {
        let c = self.by_space.entry(space.to_string()).or_insert(Centroid {
            n: 0,
            mean: vec![0.0; v.len()],
        });
        if c.mean.len() != v.len() {
            return;
        }
        c.n += 1;
        #[allow(clippy::cast_precision_loss, reason = "a record count")]
        let n = c.n as f64;
        for (m, x) in c.mean.iter_mut().zip(v) {
            *m += (f64::from(*x) - *m) / n;
        }
        self.dirty.insert(space.to_string());
    }

    /// Take a record out again (it left the space, or is no longer confident).
    pub fn remove(&mut self, space: &str, v: &[f32]) {
        let Some(c) = self.by_space.get_mut(space) else {
            return;
        };
        if c.mean.len() != v.len() || c.n <= 0 {
            return;
        }
        self.dirty.insert(space.to_string());
        if c.n == 1 {
            c.n = 0;
            c.mean.iter_mut().for_each(|m| *m = 0.0);
            return;
        }
        #[allow(clippy::cast_precision_loss, reason = "a record count")]
        let (n, rest) = (c.n as f64, (c.n - 1) as f64);
        for (m, x) in c.mean.iter_mut().zip(v) {
            *m = (*m * n - f64::from(*x)) / rest;
        }
        c.n -= 1;
    }

    /// Confident records in a space's centroid.
    #[must_use]
    pub fn count(&self, space: &str) -> i64 {
        self.by_space.get(space).map_or(0, |c| c.n)
    }

    /// The normalised centroid of a space, if it has enough confident records.
    #[must_use]
    pub fn centroid(&self, space: &str) -> Option<Vec<f32>> {
        let c = self.by_space.get(space).filter(|c| c.n >= MIN_CONFIDENT)?;
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a mean of unit vectors fits f32"
        )]
        let mut v: Vec<f32> = c.mean.iter().map(|m| *m as f32).collect();
        normalize(&mut v).then_some(v)
    }

    /// Write the centroids that changed since they were loaded.
    pub fn save(&mut self, conn: &Connection, now: i64) -> Result<()> {
        let mut st = conn.prepare_cached(
            "INSERT INTO space_centroids(space_id, set_id, n, mean_f32, updated_at) VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(space_id, set_id) DO UPDATE SET n = excluded.n, mean_f32 = excluded.mean_f32, \
               updated_at = excluded.updated_at",
        )?;
        for space in std::mem::take(&mut self.dirty) {
            let Some(c) = self.by_space.get(&space) else {
                continue;
            };
            let exists: Option<i64> = conn
                .query_row("SELECT 1 FROM spaces WHERE id = ?1", [&space], |r| r.get(0))
                .optional()?;
            if exists.is_none() {
                continue;
            }
            #[allow(
                clippy::cast_possible_truncation,
                reason = "a mean of unit vectors fits f32"
            )]
            let v: Vec<f32> = c.mean.iter().map(|m| *m as f32).collect();
            st.execute(params![space, self.set_id, c.n, to_le_bytes(&v), now])?;
        }
        Ok(())
    }

    /// The kNN of §4.2 for one record vector: the closest centroid and the softmax share of its
    /// similarity. `None` when fewer than two spaces have a centroid — a softmax over one candidate is
    /// always 1 and says nothing; the keyword prior decides then.
    #[must_use]
    pub fn knn(&self, v: &[f32]) -> Option<Guess> {
        let sims: Vec<(&String, f64)> = self
            .by_space
            .keys()
            .filter_map(|space| {
                let c = self.centroid(space)?;
                (c.len() == v.len()).then(|| (space, f64::from(crate::embed::cosine(v, &c))))
            })
            .collect();
        if sims.len() < 2 {
            return None;
        }
        let (best, probs) = softmax(&sims.iter().map(|s| s.1).collect::<Vec<_>>(), TEMPERATURE)?;
        Some(Guess {
            space_id: sims[best].0.clone(),
            conf: probs[best],
        })
    }
}

/// Softmax of `values / temperature`: the index of the largest value and all shares.
#[must_use]
pub fn softmax(values: &[f64], temperature: f64) -> Option<(usize, Vec<f64>)> {
    let (best, max) = values.iter().copied().enumerate().fold(
        None,
        |acc: Option<(usize, f64)>, (i, v)| match acc {
            Some((_, m)) if m >= v => acc,
            _ => Some((i, v)),
        },
    )?;
    let exp: Vec<f64> = values
        .iter()
        .map(|v| ((v - max) / temperature).exp())
        .collect();
    let sum: f64 = exp.iter().sum();
    Some((best, exp.iter().map(|e| e / sum).collect()))
}

/// A space as the classification sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceInfo {
    /// `spc_…`
    pub id: String,
    /// Name.
    pub name: String,
    /// Description, if the owner wrote one.
    pub description: Option<String>,
    /// `none`, `local_only`, `all`.
    pub ai_access: String,
    /// The whole space is a sealed category.
    pub sealed: bool,
}

/// All spaces, in their order.
pub fn load_spaces(conn: &Connection) -> Result<Vec<SpaceInfo>> {
    let mut st = conn.prepare(
        "SELECT id, name, description, ai_access, sealed FROM spaces ORDER BY sort, name",
    )?;
    let rows = st.query_map([], |r| {
        Ok(SpaceInfo {
            id: r.get(0)?,
            name: r.get(1)?,
            description: r.get(2)?,
            ai_access: r.get(3)?,
            sealed: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Words that say nothing about a space.
const STOP: &str = "the and for with from that this are was not you your our their have has will can \
    der die das und ist nicht ich du wir sie ein eine einen mit für auf auch aber oder wenn dann noch \
    nur wie was den dem des von bei aus nach über all any etc sowie alle alles";

fn keywords(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.chars().count() >= 3 && !STOP.split_whitespace().any(|s| s == w))
        .collect()
}

/// BM25 parameters (the usual ones).
const K1: f64 = 1.2;
const B: f64 = 0.75;

/// The keyword prior of §4.2: name and description of every space as keywords, BM25 against the
/// record's text, normalised.
///
/// The spaces are the documents (so the weight of a keyword comes from how many spaces share it), the
/// record's words are the query. The result is the best space with
/// `conf = share · (1 − 0.5^hits)`: `share` is its part of all spaces' scores, `hits` the number of its
/// different keywords in the record — one keyword alone never assigns a record (0.5), three and no rival
/// space do (0.875).
#[derive(Debug, Clone)]
pub struct KeywordPrior {
    docs: Vec<(String, BTreeMap<String, f64>, f64)>,
    idf: BTreeMap<String, f64>,
    avg_len: f64,
}

impl KeywordPrior {
    /// Build the prior from the spaces.
    #[must_use]
    pub fn new(spaces: &[SpaceInfo]) -> Self {
        let mut docs = Vec::new();
        let mut df: BTreeMap<String, f64> = BTreeMap::new();
        for s in spaces {
            let words = keywords(&format!(
                "{} {}",
                s.name,
                s.description.as_deref().unwrap_or_default()
            ));
            let mut tf: BTreeMap<String, f64> = BTreeMap::new();
            for w in &words {
                *tf.entry(w.clone()).or_insert(0.0) += 1.0;
            }
            for w in tf.keys() {
                *df.entry(w.clone()).or_insert(0.0) += 1.0;
            }
            #[allow(clippy::cast_precision_loss, reason = "a handful of keywords")]
            docs.push((s.id.clone(), tf, words.len() as f64));
        }
        #[allow(clippy::cast_precision_loss, reason = "a handful of spaces")]
        let n = docs.len() as f64;
        let idf = df
            .into_iter()
            .map(|(w, d)| (w, (1.0 + (n - d + 0.5) / (d + 0.5)).ln()))
            .collect();
        let avg_len = if docs.is_empty() {
            0.0
        } else {
            docs.iter().map(|d| d.2).sum::<f64>() / n
        };
        Self { docs, idf, avg_len }
    }

    /// BM25 score of every space for a record text, in the order of the spaces, with the number of
    /// different keywords that matched.
    #[must_use]
    pub fn scores(&self, text: &str) -> Vec<(&str, f64, u32)> {
        let query: BTreeSet<String> = keywords(text).into_iter().collect();
        self.docs
            .iter()
            .map(|(id, tf, len)| {
                let (mut score, mut hits) = (0.0, 0u32);
                for w in &query {
                    let (Some(f), Some(idf)) = (tf.get(w), self.idf.get(w)) else {
                        continue;
                    };
                    let norm = if self.avg_len > 0.0 {
                        1.0 - B + B * len / self.avg_len
                    } else {
                        1.0
                    };
                    score += idf * f * (K1 + 1.0) / (f + K1 * norm);
                    hits += 1;
                }
                (id.as_str(), score, hits)
            })
            .collect()
    }

    /// The best space for a record text; `None` when no keyword of any space occurs in it.
    #[must_use]
    pub fn guess(&self, text: &str) -> Option<Guess> {
        let scores = self.scores(text);
        let total: f64 = scores.iter().map(|s| s.1).sum();
        let best = scores
            .iter()
            .fold(None, |acc: Option<&(&str, f64, u32)>, s| match acc {
                Some(a) if a.1 >= s.1 => acc,
                _ => Some(s),
            })?;
        if best.1 <= 0.0 || total <= 0.0 {
            return None;
        }
        let evidence = 1.0 - 0.5f64.powi(i32::try_from(best.2).unwrap_or(i32::MAX));
        Some(Guess {
            space_id: best.0.to_string(),
            conf: (best.1 / total) * evidence,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(id: &str, name: &str, description: &str) -> SpaceInfo {
        SpaceInfo {
            id: id.into(),
            name: name.into(),
            description: Some(description.into()),
            ai_access: "all".into(),
            sealed: false,
        }
    }

    fn three() -> Vec<SpaceInfo> {
        vec![
            space("spc_b", "Business", "client work, offers, invoices"),
            space("spc_c", "Building", "CORTEX app, code"),
            space("spc_h", "Home", "flat, family"),
        ]
    }

    #[test]
    fn softmax_with_temperature_0_05() {
        // one candidate: always 1
        let (i, p) = softmax(&[0.4], TEMPERATURE).unwrap();
        assert_eq!(i, 0);
        assert!((p[0] - 1.0).abs() < 1e-12);
        // 0.1 apart: e^2 / (e^2 + 1)
        let (i, p) = softmax(&[0.50, 0.60], TEMPERATURE).unwrap();
        assert_eq!(i, 1);
        let want = 2f64.exp() / (2f64.exp() + 1.0);
        assert!((p[1] - want).abs() < 1e-12, "{} {want}", p[1]);
        assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        // equal similarities: no preference, the first wins
        let (i, p) = softmax(&[0.3, 0.3, 0.3], TEMPERATURE).unwrap();
        assert_eq!(i, 0);
        assert!((p[0] - 1.0 / 3.0).abs() < 1e-12);
        // far apart: practically sure, and no overflow
        let (_, p) = softmax(&[-1.0, 1.0], TEMPERATURE).unwrap();
        assert!(p[1] > 0.999_999 && p[1] <= 1.0);
        assert!(softmax(&[], TEMPERATURE).is_none());
    }

    fn unit(dim: usize, at: usize, also: usize, w: f32) -> Vec<f32> {
        let mut v = vec![0f32; dim];
        v[at] = 1.0;
        v[also] += w;
        normalize(&mut v);
        v
    }

    #[test]
    fn a_centroid_needs_20_confident_records_and_knn_needs_two_centroids() {
        let mut c = Centroids::empty(1);
        for i in 0..19 {
            c.add("spc_a", &unit(8, 0, 2 + i % 3, 0.2));
        }
        assert_eq!(c.count("spc_a"), 19);
        assert!(c.centroid("spc_a").is_none(), "19 are not enough");
        c.add("spc_a", &unit(8, 0, 2, 0.2));
        assert!(c.centroid("spc_a").is_some());
        // one centroid alone decides nothing
        assert!(c.knn(&unit(8, 0, 2, 0.1)).is_none());
        for i in 0..20 {
            c.add("spc_b", &unit(8, 1, 5 + i % 3, 0.2));
        }
        let g = c.knn(&unit(8, 0, 3, 0.1)).unwrap();
        assert_eq!(g.space_id, "spc_a");
        assert!(g.conf > 0.99, "{}", g.conf);
        let g = c.knn(&unit(8, 1, 6, 0.1)).unwrap();
        assert_eq!(g.space_id, "spc_b");
        // halfway between the two: no confidence
        let mut mid = vec![0f32; 8];
        mid[0] = 1.0;
        mid[1] = 1.0;
        let g = c.knn(&mid).unwrap();
        assert!((g.conf - 0.5).abs() < 0.05, "{}", g.conf);
        // a vector of another length matches no centroid
        assert!(c.knn(&[1.0, 0.0]).is_none());
    }

    #[test]
    fn the_running_mean_equals_the_mean_and_remove_undoes_add() {
        let vs: Vec<Vec<f32>> = (0..25).map(|i| unit(6, i % 2, 2 + i % 4, 0.5)).collect();
        let mut c = Centroids::empty(1);
        for v in &vs {
            c.add("s", v);
        }
        let mean: Vec<f64> = (0..6)
            .map(|d| vs.iter().map(|v| f64::from(v[d])).sum::<f64>() / 25.0)
            .collect();
        let got = &c.by_space["s"].mean;
        for (a, b) in got.iter().zip(&mean) {
            assert!((a - b).abs() < 1e-9);
        }
        let before = c.by_space["s"].clone();
        let extra = unit(6, 5, 0, 0.3);
        c.add("s", &extra);
        assert_eq!(c.count("s"), 26);
        c.remove("s", &extra);
        assert_eq!(c.count("s"), 25);
        for (a, b) in c.by_space["s"].mean.iter().zip(&before.mean) {
            assert!((a - b).abs() < 1e-9);
        }
        // the last record out leaves an empty centroid; removing from nothing does nothing
        let mut one = Centroids::empty(1);
        one.add("s", &extra);
        one.remove("s", &extra);
        assert_eq!(one.count("s"), 0);
        one.remove("s", &extra);
        one.remove("other", &extra);
        assert_eq!(one.count("s"), 0);
    }

    #[test]
    fn keyword_prior_bm25_normalised() {
        let p = KeywordPrior::new(&three());
        // no keyword of any space
        assert!(p
            .guess("nimm tauri, nicht electron. electron ist zu fett")
            .is_none());
        // one keyword: the space is named, but one word is not enough to assign (< 0.6)
        let g = p.guess("please send the invoices tomorrow").unwrap();
        assert_eq!(g.space_id, "spc_b");
        assert!((g.conf - 0.5).abs() < 1e-9, "{}", g.conf);
        // three keywords of one space, none of another: 0.875
        let g = p
            .guess("The client wants two offers and the invoices by Friday")
            .unwrap();
        assert_eq!(g.space_id, "spc_b");
        assert!((g.conf - 0.875).abs() < 1e-9, "{}", g.conf);
        // keywords of two spaces: the share splits
        let g = p.guess("family budget and client invoices").unwrap();
        assert_eq!(g.space_id, "spc_b");
        assert!(g.conf < 0.6, "{}", g.conf);
        // the name of the space is a keyword, case does not matter
        assert_eq!(p.guess("BUILDING the app").unwrap().space_id, "spc_c");
        // scores are in the order of the spaces
        let s = p.scores("code for the flat");
        assert_eq!(
            s.iter().map(|x| x.0).collect::<Vec<_>>(),
            ["spc_b", "spc_c", "spc_h"]
        );
        assert!(s[0].1.abs() < f64::EPSILON && s[1].1 > 0.0 && s[2].1 > 0.0);
        assert_eq!((s[1].2, s[2].2), (1, 1));
    }

    #[test]
    fn a_keyword_shared_by_all_spaces_weighs_less() {
        let spaces = vec![
            space("spc_1", "Work", "project notes, invoices"),
            space("spc_2", "Home", "project notes, garden"),
        ];
        let p = KeywordPrior::new(&spaces);
        let shared = p.scores("project");
        let own = p.scores("garden");
        assert!(own[1].1 > shared[1].1, "{own:?} {shared:?}");
        assert!(KeywordPrior::new(&[]).guess("anything").is_none());
    }
}

//! One lab run, the search for bridges between distant thoughts (05 §14, the sleep task S10) done
//! now and in full view: every pair the search looked at becomes a thread of the Candidates view
//! (13 §2.3), the threads that survive the filters are its candidates, and the same run read as a
//! tree — the question, the anchors it searched from, every pair it tried — is the Hypothesis tree
//! (13 §2.4), whose best path is the candidate with the highest score (13 test 15).
//!
//! Nothing is stored: the run is the same pure computation the sleep task does before it keeps the
//! top three, so the counter `N CANDIDATES · CUT x %` is exactly that run's (13 test 14).

use crate::alive::bridges::{self, Cut, Method};
use crate::Result;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;

/// Longest label of a thought, in characters.
pub const LABEL_CHARS: usize = 72;
/// How many of the best candidates are the run's "shots" (the dials under the tree).
pub const SHOTS: usize = 8;

/// One thought of the run.
#[derive(Debug, Clone, Serialize)]
pub struct RunItem {
    /// `direction`, `dead_end`, `note`, `record`.
    pub ty: &'static str,
    /// Its id.
    pub id: String,
    /// The record's number (the canvas particle), for records.
    pub num: Option<i64>,
    /// When it was said (UTC ms).
    pub at: i64,
    /// Space id.
    pub space: Option<String>,
    /// Its first words.
    pub label: String,
}

/// One pair the search looked at.
#[derive(Debug, Clone, Serialize)]
pub struct Thread {
    /// End A (index into `items`).
    pub a: u32,
    /// End C.
    pub c: u32,
    /// The anchor it was found from (index into `anchors`), `None` for a triad.
    pub anchor: Option<u32>,
    /// Similarity (0 for cut triads).
    pub cos: f32,
    /// `band`, `near`, `graph`, `blocked`, `duplicate` (cut) or `kept`.
    pub stage: &'static str,
    /// The candidate's score (kept threads only).
    pub score: Option<f64>,
    /// Its place among the candidates, 0 = best (kept threads only).
    pub rank: Option<u32>,
    /// The sentence of the No-AI path for kept threads ("Both talk about X and Y.").
    pub idea: Option<String>,
}

/// How many pairs were cut, and why.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Cuts {
    /// Similarity outside 0.55–0.85.
    pub band: u32,
    /// Too close: same space and time, or same conversation or folder.
    pub near: u32,
    /// Already linked.
    pub graph: u32,
    /// Shown before.
    pub blocked: u32,
    /// Found twice.
    pub duplicate: u32,
}

/// The whole run.
#[derive(Debug, Clone, Serialize)]
pub struct LabRun {
    /// `vectors` or `words`.
    pub method: Method,
    /// When the run was made (UTC ms).
    pub at: i64,
    /// The thoughts.
    pub items: Vec<RunItem>,
    /// The anchors (indices into `items`).
    pub anchors: Vec<u32>,
    /// Every pair looked at, in the order it was looked at.
    pub threads: Vec<Thread>,
    /// Pairs looked at (= `threads.len()`).
    pub examined: u32,
    /// Pairs that became candidates.
    pub kept: u32,
    /// Share of the examined pairs that were cut, in percent (0 without any pair).
    pub cut_pct: f64,
    /// Why.
    pub cuts: Cuts,
    /// The best candidate's thread (the tree's best path), if any.
    pub best: Option<u32>,
    /// The threads of the best [`SHOTS`] candidates, best first.
    pub shots: Vec<u32>,
}

fn stage(c: Option<Cut>) -> &'static str {
    match c {
        None => "kept",
        Some(Cut::Band) => "band",
        Some(Cut::Near) => "near",
        Some(Cut::Graph) => "graph",
        Some(Cut::Blocked) => "blocked",
        Some(Cut::Duplicate) => "duplicate",
    }
}

fn label(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= LABEL_CHARS {
        return flat;
    }
    let cut: String = flat.chars().take(LABEL_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Run the search now and return everything it looked at.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "counts of a bounded run (at most a few ten thousand pairs) and f32 similarities"
)]
pub fn run(conn: &Connection, now: i64) -> Result<LabRun> {
    let mut trace = bridges::Trace::default();
    let (cands, method) = bridges::candidates_traced(conn, now, Some(&mut trace))?;
    let mut num_of = conn.prepare_cached("SELECT num FROM records WHERE id = ?1")?;
    let mut items = Vec::with_capacity(trace.items.len());
    for it in &trace.items {
        let num = if it.ty == "record" {
            num_of
                .query_row([it.id.as_str()], |r| r.get::<_, i64>(0))
                .optional()?
        } else {
            None
        };
        items.push(RunItem {
            ty: it.ty,
            id: it.id.clone(),
            num,
            at: it.at,
            space: it.space.clone(),
            label: label(&it.text),
        });
    }
    // candidates by their two ends (as the search wrote them: a = the anchor or triad end)
    let rank: HashMap<(&str, &str, &str, &str), usize> = cands
        .iter()
        .enumerate()
        .map(|(k, c)| {
            (
                (
                    c.a.0.as_str(),
                    c.a.1.as_str(),
                    c.c.0.as_str(),
                    c.c.1.as_str(),
                ),
                k,
            )
        })
        .collect();
    let anchor_of: HashMap<usize, u32> = trace
        .anchors
        .iter()
        .enumerate()
        .map(|(k, &i)| (i, k as u32))
        .collect();
    let mut cuts = Cuts::default();
    let mut threads = Vec::with_capacity(trace.pairs.len());
    let mut by_rank: Vec<(usize, u32)> = Vec::new();
    for p in &trace.pairs {
        match p.cut {
            Some(Cut::Band) => cuts.band += 1,
            Some(Cut::Near) => cuts.near += 1,
            Some(Cut::Graph) => cuts.graph += 1,
            Some(Cut::Blocked) => cuts.blocked += 1,
            Some(Cut::Duplicate) => cuts.duplicate += 1,
            None => {}
        }
        let (a, c) = (&trace.items[p.a], &trace.items[p.c]);
        let found = p
            .cut
            .is_none()
            .then(|| {
                rank.get(&(a.ty, a.id.as_str(), c.ty, c.id.as_str()))
                    .copied()
            })
            .flatten();
        if let Some(k) = found {
            by_rank.push((k, threads.len() as u32));
        }
        threads.push(Thread {
            a: p.a as u32,
            c: p.c as u32,
            anchor: if p.via.is_some() {
                None
            } else {
                anchor_of.get(&p.a).copied()
            },
            cos: p.cos as f32,
            stage: stage(p.cut),
            score: found.map(|k| cands[k].score),
            rank: found.map(|k| k as u32),
            idea: found.map(|k| bridges::no_ai_idea(&cands[k].words)),
        });
    }
    by_rank.sort_unstable();
    let examined = threads.len() as u32;
    let kept = cands.len() as u32;
    let cut_pct = if examined == 0 {
        0.0
    } else {
        f64::from(examined - kept.min(examined)) / f64::from(examined) * 100.0
    };
    Ok(LabRun {
        method,
        at: now,
        anchors: trace.anchors.iter().map(|&i| i as u32).collect(),
        items,
        examined,
        kept,
        cut_pct,
        cuts,
        best: by_rank.first().map(|x| x.1),
        shots: by_rank.iter().take(SHOTS).map(|x| x.1).collect(),
        threads,
    })
}

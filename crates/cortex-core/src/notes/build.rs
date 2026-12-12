//! The No-AI note (05 §2.2, §12.8): the fixed structure filled from what is stored, without a
//! model. The head section is the three sentences of the person that `TextRank` puts first, each a
//! statement with itself as its quote — so it is always word for word. Facts, decisions, lessons,
//! dead ends and open directions become one statement each, with the quotes of their own
//! provenance. A statement that would stand without evidence is left out.

use super::material::{Material, Obj, Rec};
use super::text::{clip, iso_day, quotable, same_key, sentences, slice_chars, textrank};
use super::{Draft, Evidence, Section, Statement};
use std::collections::BTreeSet;

/// Longest statement (schema `note.v3`).
pub const STATEMENT_MAX: usize = 280;
/// Statements of the head section.
pub const HEAD_STATEMENTS: usize = 3;
/// Statements of one section (schema `note.v3`).
pub const SECTION_MAX: usize = 12;
/// Milestones in the timeline (prompt `note_write.v3`).
pub const TIMELINE_MAX: usize = 8;
/// Evidence under one statement.
pub const EVIDENCE_MAX: usize = 3;
/// Sentences ranked at most.
const RANK_POOL: usize = 200;

/// A sentence of a record that can quote itself.
struct Sentence<'a> {
    rec: &'a Rec,
    start: usize,
    end: usize,
    text: String,
}

fn user_sentences(records: &[Rec]) -> Vec<Sentence<'_>> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for rec in records.iter().filter(|r| r.speaker == "user") {
        for (start, end) in sentences(&rec.text) {
            let text = slice_chars(&rec.text, start, end);
            if quotable(&text) && seen.insert(same_key(&text)) {
                out.push(Sentence {
                    rec,
                    start,
                    end,
                    text,
                });
            }
            if out.len() >= RANK_POOL {
                return out;
            }
        }
    }
    out
}

fn self_quoted(section: Section, s: &Sentence<'_>) -> Statement {
    Statement {
        section,
        text: s.text.clone(),
        evidence: vec![Evidence::Quote {
            record_id: s.rec.id.clone(),
            start: s.start,
            end: s.end,
        }],
        existing: None,
    }
}

/// The evidence of an object's statement: its quotes, then the object itself. In a section where
/// quotes are a must, an object without a quote gives nothing.
fn object_evidence(section: Section, o: &Obj) -> Vec<Evidence> {
    let mut ev: Vec<Evidence> = o
        .quotes
        .iter()
        .take(EVIDENCE_MAX - 1)
        .map(|(record_id, start, end)| Evidence::Quote {
            record_id: record_id.clone(),
            start: *start,
            end: *end,
        })
        .collect();
    if section.needs_quote() && ev.is_empty() {
        return ev;
    }
    ev.push(Evidence::Object {
        object_type: o.object_type.to_string(),
        object_id: o.id.clone(),
    });
    ev
}

fn from_objects(section: Section, objects: &[Obj], out: &mut Vec<Statement>) {
    let mut seen = BTreeSet::new();
    for o in objects.iter().take(SECTION_MAX) {
        let text = clip(&o.text, STATEMENT_MAX);
        let evidence = object_evidence(section, o);
        if text.is_empty() || evidence.is_empty() || !seen.insert(same_key(&text)) {
            continue;
        }
        out.push(Statement {
            section,
            text,
            evidence,
            existing: None,
        });
    }
}

/// The first words of a record that can stand as a quote: its first sentence, cut to 200 characters.
fn opening(rec: &Rec) -> Option<(usize, usize)> {
    let (start, end) = sentences(&rec.text).into_iter().next()?;
    let end = end.min(start + super::text::SENTENCE_MAX);
    (end - start >= 8).then_some((start, end))
}

fn timeline(m: &Material, out: &mut Vec<Statement>) {
    let mut rows: Vec<(i64, i64, String, Vec<Evidence>)> = Vec::new();
    let tz = m.first.map_or(0, |(_, tz)| tz);
    if let Some(rec) = &m.first_record {
        if let Some((start, end)) = opening(rec) {
            rows.push((
                rec.created_at,
                rec.tz_min,
                "first mention".to_string(),
                vec![Evidence::Quote {
                    record_id: rec.id.clone(),
                    start,
                    end,
                }],
            ));
        }
    }
    for d in &m.decisions {
        let what = if d.title.is_empty() {
            &d.text
        } else {
            &d.title
        };
        rows.push((
            d.at,
            tz,
            format!("decided \u{2014} {what}"),
            object_evidence(Section::Timeline, d),
        ));
    }
    // the newest record that begins with words that can be quoted
    let newest = m
        .records
        .iter()
        .filter(|r| Some(&r.id) != m.first_record.as_ref().map(|f| &f.id))
        .filter_map(|r| opening(r).map(|o| (r, o)))
        .max_by_key(|(r, _)| (r.created_at, r.id.clone()));
    if let Some((rec, (start, end))) = newest {
        {
            rows.push((
                rec.created_at,
                rec.tz_min,
                "latest entry".to_string(),
                vec![Evidence::Quote {
                    record_id: rec.id.clone(),
                    start,
                    end,
                }],
            ));
        }
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    // the first and the last stay; of the milestones between them, the newest
    while rows.len() > TIMELINE_MAX {
        rows.remove(1);
    }
    for (at, tz_min, what, evidence) in rows {
        if evidence.is_empty() {
            continue;
        }
        out.push(Statement {
            section: Section::Timeline,
            text: clip(&format!("{}: {what}", iso_day(at, tz_min)), STATEMENT_MAX),
            evidence,
            existing: None,
        });
    }
}

/// Build the note of a target without a model. `None`: the person said nothing about it that could
/// be quoted — a note needs its two required sections (§12.3).
#[must_use]
pub fn extractive(m: &Material, now: i64) -> Option<Draft> {
    let pool = user_sentences(&m.records);
    if pool.is_empty() {
        return None;
    }
    let texts: Vec<&str> = pool.iter().map(|s| s.text.as_str()).collect();
    let scores = textrank(&texts);
    let mut order: Vec<usize> = (0..pool.len()).collect();
    order.sort_by(|a, b| {
        scores[*b]
            .total_cmp(&scores[*a])
            .then(pool[*b].rec.created_at.cmp(&pool[*a].rec.created_at))
            .then_with(|| pool[*a].rec.id.cmp(&pool[*b].rec.id))
            .then(pool[*a].start.cmp(&pool[*b].start))
    });
    let head = m.target.kind.head();
    let mut statements: Vec<Statement> = order
        .iter()
        .take(HEAD_STATEMENTS)
        .map(|i| self_quoted(head, &pool[*i]))
        .collect();
    let used: BTreeSet<usize> = order.iter().take(HEAD_STATEMENTS).copied().collect();

    // where it stands: what is known as fact; without facts, the newest thing the person said
    let before = statements.len();
    from_objects(Section::WhereItStands, &m.facts, &mut statements);
    if statements.len() == before {
        let newest = (0..pool.len())
            .filter(|i| !used.contains(i))
            .max_by(|a, b| {
                pool[*a]
                    .rec
                    .created_at
                    .cmp(&pool[*b].rec.created_at)
                    .then(scores[*a].total_cmp(&scores[*b]))
                    .then_with(|| pool[*b].rec.id.cmp(&pool[*a].rec.id))
                    .then(pool[*b].start.cmp(&pool[*a].start))
            })
            .or_else(|| order.first().copied())?;
        statements.push(self_quoted(Section::WhereItStands, &pool[newest]));
    }
    from_objects(Section::Decisions, &m.decisions, &mut statements);
    from_objects(Section::Open, &m.directions, &mut statements);
    from_objects(Section::Lessons, &m.lessons, &mut statements);
    from_objects(Section::DeadEnds, &m.dead_ends, &mut statements);
    timeline(m, &mut statements);
    Some(Draft {
        title: clip(&m.title, 120),
        status_word: m.status_word(now).to_string(),
        statements,
        whole: true,
        retire: Vec::new(),
    })
}

//! The job `fill_fields(type, scope)` (02 §4.4 rule 2) without a model: rules read the evidence of
//! each entity — the entries that mention it — and propose values with the sentence they come from.
//! Each proposal goes through [`super::values::suggest`], so the thresholds hold (≥ 0.8 set,
//! 0.6–0.8 asked in the Inbox, below dropped), a value of the person is never replaced and a rejected
//! value never comes back.
//!
//! Confidence comes from how the words say it: `Status: reading` or `Dune by Frank Herbert` (a named
//! field or its cue word right at the value) is 0.85, the entity and a value in one sentence without
//! a cue is 0.7, a co-mention of another entity is 0.65. Sensitive fields (e-mail) and fields without
//! `ai_fill` are never filled. Nothing leaves the Mac.

use super::types::{self, Field};
use super::values::{self, Quote, Suggested};
use crate::error::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Evidence entries read per entity.
pub const EVIDENCE_PER_ENTITY: i64 = 60;

/// What a fill did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    /// Entities read.
    pub entities: usize,
    /// Values proposed by the rules.
    pub proposed: usize,
    /// Set (≥ 0.8).
    pub set: usize,
    /// Waiting in the Inbox (0.6–0.8).
    pub asked: usize,
    /// Below 0.6, the same value, or rejected before.
    pub skipped: usize,
    /// A value of the person stood.
    pub kept_persons: usize,
}

struct Proposal {
    value: Value,
    confidence: f64,
    quote: Quote,
}

fn sentences(text: &str) -> Vec<(usize, usize, String)> {
    crate::notes::text::sentences(text)
        .into_iter()
        .map(|(s, e)| (s, e, text.chars().skip(s).take(e - s).collect::<String>()))
        .collect()
}

fn has_word(hay: &str, word: &str) -> Option<usize> {
    let h = hay.to_lowercase();
    let w = word.to_lowercase();
    if w.is_empty() {
        return None;
    }
    let mut from = 0;
    while let Some(i) = h[from..].find(&w) {
        let at = from + i;
        let before = h[..at].chars().next_back();
        let after = h[at + w.len()..].chars().next();
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        if edge(before) && edge(after) {
            return Some(at);
        }
        from = at + w.len().max(1);
    }
    None
}

fn after_label(sentence: &str, label: &str) -> Option<String> {
    let low = sentence.to_lowercase();
    // byte offsets of the lower-cased text fit the original only when lower-casing kept the lengths
    let src = if low.len() == sentence.len() {
        sentence
    } else {
        low.as_str()
    };
    let l = label.to_lowercase();
    for sep in [": ", " is ", " was ", " = "] {
        let pat = format!("{l}{sep}");
        if let Some(i) = low.find(&pat) {
            let rest = src.get(i + pat.len()..)?;
            return Some(
                rest.trim_end_matches(['.', '!', '?', ';'])
                    .trim()
                    .to_string(),
            );
        }
    }
    None
}

fn cues(f: &Field) -> &'static [&'static str] {
    match f.key.as_str() {
        "author" => &["by", "written by", "author"],
        "director" => &["directed by", "by", "director"],
        "organization" => &["at", "works at", "from"],
        "project" => &["for", "about"],
        "participants" => &["with"],
        _ => &[],
    }
}

fn propose(
    f: &Field,
    name: &str,
    sentence: &str,
    others: &[(String, String, String)],
) -> Option<(Value, f64)> {
    has_word(sentence, name)?;
    let labelled =
        after_label(sentence, &f.label).or_else(|| after_label(sentence, &f.key.replace('_', " ")));
    let labelled = labelled.as_deref();
    match f.field_type.as_str() {
        "select" => {
            for c in &f.choices {
                if let Some(v) = labelled {
                    if v.to_lowercase().starts_with(&c.to_lowercase()) {
                        return Some((json!(c), 0.85));
                    }
                }
            }
            f.choices
                .iter()
                .find(|c| has_word(sentence, c).is_some() && !c.eq_ignore_ascii_case(name))
                .map(|c| (json!(c), 0.7))
        }
        "rating" => {
            let re = regex::Regex::new(r"(?i)\b([0-5])\s*(?:/\s*5|out of 5|stars?)\b").ok()?;
            let n: i64 = re.captures(sentence)?.get(1)?.as_str().parse().ok()?;
            Some((json!(n), 0.85))
        }
        "url" => {
            let re = regex::Regex::new(r"https?://[^\s)>\]]+").ok()?;
            let u = re.find(sentence)?.as_str().trim_end_matches(['.', ',']);
            let conf = if has_word(sentence, &f.label).is_some() {
                0.85
            } else {
                0.7
            };
            Some((json!(u), conf))
        }
        "number" => {
            let v = labelled?;
            let n: f64 = v.split_whitespace().next()?.replace(',', "").parse().ok()?;
            Some((json!(n), 0.85))
        }
        "date" => {
            let re = regex::Regex::new(r"\b(\d{4}-\d{2}-\d{2})\b").ok()?;
            let d = re.captures(sentence)?.get(1)?.as_str().to_string();
            let conf = if labelled.is_some_and(|v| v.contains(&d)) {
                0.85
            } else if has_word(sentence, &f.label).is_some() {
                0.7
            } else {
                return None;
            };
            Some((json!(d), conf))
        }
        "duration" => {
            let re = regex::Regex::new(r"\b(\d+h(?: \d+m)?|\d+m)\b").ok()?;
            let d = super::parse_duration(re.find(sentence)?.as_str())?;
            Some((json!(d), 0.7))
        }
        "text" => {
            let v = labelled?;
            (!v.is_empty() && v.chars().count() <= 200).then(|| (json!(v), 0.85))
        }
        "entity_ref" => {
            let want = f.ref_type.as_deref();
            let mut best: Option<(Value, f64)> = None;
            for (id, other, kind) in others {
                if want.is_some_and(|w| w != kind) || other.eq_ignore_ascii_case(name) {
                    continue;
                }
                let Some(at) = has_word(sentence, other) else {
                    continue;
                };
                let low = sentence.to_lowercase();
                let before = low.get(..at).unwrap_or("");
                let cue = cues(f).iter().any(|c| before.trim_end().ends_with(c));
                let conf = if cue { 0.85 } else { 0.65 };
                let v = if f.multiple {
                    json!([{ "entity_id": id }])
                } else {
                    json!({ "entity_id": id })
                };
                if best.as_ref().is_none_or(|(_, c)| conf > *c) {
                    best = Some((v, conf));
                }
            }
            best
        }
        _ => None,
    }
}

/// Fill the fields of a type's entities from their evidence (02 §4.4). `scope` limits it to some
/// entities; `None` reads every entity of the type. Must run inside a transaction.
pub fn fill_fields(
    tx: &Connection,
    type_key_or_name: &str,
    scope: Option<&[String]>,
    now: i64,
) -> Result<Report> {
    let t = types::get(tx, type_key_or_name)?;
    let fields: Vec<Field> = t
        .fields
        .iter()
        .filter(|f| f.ai_fill && !f.sensitive && f.storage == "eav")
        .cloned()
        .collect();
    let ents: Vec<(String, String)> = {
        let mut st = tx.prepare(
            "SELECT id, name FROM entities WHERE type = ?1 AND status = 'active' ORDER BY name_norm",
        )?;
        let rows = st.query_map([&t.key], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<std::result::Result<Vec<(String, String)>, _>>()?
            .into_iter()
            .filter(|(id, _)| scope.is_none_or(|s| s.contains(id)))
            .collect()
    };
    let mut report = Report {
        entities: ents.len(),
        ..Report::default()
    };
    let mut rec_st = tx.prepare(
        "SELECT r.id, r.text FROM entity_mentions m JOIN records r ON r.id = m.record_id \
          WHERE m.entity_id = ?1 AND r.is_current = 1 AND r.hidden = 0 ORDER BY r.created_at DESC LIMIT ?2",
    )?;
    let mut others_st = tx.prepare(
        "SELECT DISTINCT e.id, e.name, e.type FROM entity_mentions m JOIN entities e ON e.id = m.entity_id \
          WHERE m.record_id = ?1 AND e.status = 'active'",
    )?;
    for (id, name) in ents {
        let recs: Vec<(String, String)> = rec_st
            .query_map(params![id, EVIDENCE_PER_ENTITY], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<std::result::Result<_, _>>()?;
        let mut best: HashMap<String, Proposal> = HashMap::new();
        for (rid, text) in &recs {
            let others: Vec<(String, String, String)> = others_st
                .query_map([rid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<std::result::Result<_, _>>()?;
            for (s, e, sentence) in sentences(text) {
                for f in &fields {
                    if let Some((value, confidence)) = propose(f, &name, &sentence, &others) {
                        let better = best.get(&f.key).is_none_or(|b| confidence > b.confidence);
                        if better {
                            best.insert(
                                f.key.clone(),
                                Proposal {
                                    value,
                                    confidence,
                                    quote: Quote {
                                        record_id: rid.clone(),
                                        start: Some(s as i64),
                                        end: Some(e as i64),
                                    },
                                },
                            );
                        }
                    }
                }
            }
        }
        let mut keys: Vec<&String> = best.keys().collect();
        keys.sort();
        for k in keys {
            let p = &best[k];
            report.proposed += 1;
            match values::suggest(
                tx,
                &id,
                k,
                &p.value,
                p.confidence,
                std::slice::from_ref(&p.quote),
                false,
                now,
            )? {
                Suggested::Set { .. } => report.set += 1,
                Suggested::Asked { .. } => report.asked += 1,
                Suggested::KeptPersons => report.kept_persons += 1,
                Suggested::Dropped | Suggested::Same | Suggested::Rejected => report.skipped += 1,
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(t: &str, key: &str, label: &str, options: &Value) -> Field {
        Field::from_row(
            "fdef_x".into(),
            "book".into(),
            key.into(),
            label.into(),
            t.into(),
            options,
            "eav".into(),
            0,
            false,
            false,
            true,
            &[],
        )
    }

    #[test]
    fn rules_read_labelled_and_plain_values() {
        let status = f(
            "select",
            "status",
            "Status",
            &json!({"choices": ["want", "reading", "read"]}),
        );
        assert_eq!(
            propose(&status, "Dune", "Dune status: reading, slowly.", &[]),
            Some((json!("reading"), 0.85))
        );
        assert_eq!(
            propose(&status, "Dune", "I want Dune on the shelf.", &[]),
            Some((json!("want"), 0.7))
        );
        assert_eq!(propose(&status, "Dune", "Nothing about it.", &[]), None);
        let rating = f("rating", "rating", "Rating", &json!({"max": 5}));
        assert_eq!(
            propose(&rating, "Dune", "Dune was great, 5/5.", &[]),
            Some((json!(5), 0.85))
        );
        let author = f(
            "entity_ref",
            "author",
            "Author",
            &json!({"ref_type": "person"}),
        );
        let others = vec![(
            "ent_P".to_string(),
            "Frank Herbert".to_string(),
            "person".to_string(),
        )];
        assert_eq!(
            propose(&author, "Dune", "Dune by Frank Herbert is long.", &others),
            Some((json!({"entity_id": "ent_P"}), 0.85))
        );
        assert_eq!(has_word("Reading Dune.", "dune"), Some(8));
        assert_eq!(has_word("Dunes everywhere", "dune"), None);
    }
}

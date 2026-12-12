//! The local checks of VERIFY (13 §1.1): arithmetic recomputed on this Mac, answers that go against
//! a lesson, a decision or a dead end, and the task kind of a question (13 §1.3) — all without a
//! model.
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::needless_range_loop,
    clippy::if_not_else,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::map_unwrap_or,
    reason = "SQL rows read into tuples, answers built up from parts, paths compared as the transcript writes them"
)]

use crate::error::Result;
use regex::Regex;
use rusqlite::Connection;
use std::sync::OnceLock;

/// The ten task kinds of 13 §1.3, in the order of the schema's CHECK.
pub const TASK_KINDS: [&str; 10] = [
    "code",
    "debugging",
    "writing",
    "research",
    "math",
    "planning",
    "design_critique",
    "data",
    "personal",
    "other",
];

const KEYS: &[(&str, &[&str])] = &[
    (
        "debugging",
        &[
            "bug",
            "error",
            "crash",
            "fails",
            "failing",
            "broken",
            "debug",
            "stack",
            "trace",
            "panic",
            "exception",
            "fehler",
            "absturz",
        ],
    ),
    (
        "code",
        &[
            "code",
            "function",
            "implement",
            "refactor",
            "rust",
            "typescript",
            "python",
            "api",
            "compile",
            "class",
            "module",
            "test",
            "tests",
        ],
    ),
    (
        "math",
        &[
            "calculate",
            "compute",
            "sum",
            "percent",
            "equation",
            "math",
            "integral",
            "probability",
            "rechne",
            "berechne",
        ],
    ),
    (
        "writing",
        &[
            "write", "draft", "email", "essay", "letter", "rewrite", "tone", "text", "schreibe",
            "brief",
        ],
    ),
    (
        "research",
        &[
            "research",
            "sources",
            "paper",
            "compare",
            "evidence",
            "study",
            "literature",
            "find",
            "recherche",
        ],
    ),
    (
        "planning",
        &[
            "plan",
            "roadmap",
            "schedule",
            "steps",
            "milestone",
            "prioritize",
            "timeline",
            "planen",
        ],
    ),
    (
        "design_critique",
        &[
            "design",
            "layout",
            "critique",
            "ui",
            "ux",
            "typography",
            "colour",
            "color",
            "look",
        ],
    ),
    (
        "data",
        &[
            "data",
            "dataset",
            "csv",
            "sql",
            "query",
            "table",
            "chart",
            "statistics",
            "analyse",
            "analyze",
        ],
    ),
    (
        "personal",
        &[
            "i",
            "my",
            "feel",
            "health",
            "family",
            "relationship",
            "should",
            "mich",
            "mein",
        ],
    ),
];

/// The task kind of a question by keyword counts (ties: the order of the list above; `personal`
/// needs two hits, a question with nothing else is `other`).
#[must_use]
pub fn task_kind(question: &str) -> &'static str {
    let words: Vec<String> = question
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut best = ("other", 0usize);
    for (kind, keys) in KEYS {
        let mut n = words.iter().filter(|w| keys.contains(&w.as_str())).count();
        if *kind == "math" && arithmetic_re().is_match(question) {
            n += 2;
        }
        if *kind == "personal" && n < 2 {
            n = 0;
        }
        if n > best.1 {
            best = (kind, n);
        }
    }
    best.0
}

fn arithmetic_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        #[allow(clippy::unwrap_used, reason = "constant pattern")]
        Regex::new(
            r"(-?\d+(?:[.,]\d+)?)\s*([+\-*/×x÷])\s*(-?\d+(?:[.,]\d+)?)\s*=\s*(-?\d+(?:[.,]\d+)?)",
        )
        .unwrap()
    })
}

fn num(s: &str) -> Option<f64> {
    s.replace(',', ".").parse().ok()
}

/// Every `a op b = c` in a text that does not hold, as `arithmetic: 12*7 != 82` (the reason text of
/// `council_steps`).
#[must_use]
pub fn arithmetic_errors(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for c in arithmetic_re().captures_iter(text) {
        let (Some(a), Some(b), Some(r)) = (num(&c[1]), num(&c[3]), num(&c[4])) else {
            continue;
        };
        let op = &c[2];
        let v = match op {
            "+" => a + b,
            "-" => a - b,
            "*" | "×" | "x" => a * b,
            "/" | "÷" if b != 0.0 => a / b,
            _ => continue,
        };
        if (v - r).abs() > 1e-6_f64.max(v.abs() * 1e-9) {
            let op = if matches!(op, "×" | "x") { "*" } else { op };
            out.push(format!(
                "arithmetic: {}{op}{} != {}",
                c[1].trim(),
                c[3].trim(),
                c[4].trim()
            ));
        }
    }
    out
}

fn content_words(s: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "the", "a", "an", "to", "of", "in", "on", "for", "and", "or", "with", "it", "is", "be",
        "any", "ever", "never", "not", "do", "don", "t", "use", "using", "der", "die", "das",
        "nie", "niemals", "nicht",
    ];
    s.split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| w.len() > 1)
        .map(str::to_lowercase)
        .filter(|w| !STOP.contains(&w.as_str()))
        .collect()
}

/// The forbidden part of a rule: "Never X", "Do not X", "Don't X", "Avoid X", "Nie X".
fn forbidden(rule: &str) -> Option<String> {
    let r = rule.trim();
    let lower = r.to_lowercase();
    for p in [
        "never ",
        "do not ",
        "don't ",
        "don\u{2019}t ",
        "avoid ",
        "nie ",
        "niemals ",
    ] {
        if let Some(i) = lower.find(p) {
            return Some(r[i + p.len()..].trim_end_matches('.').to_string());
        }
    }
    None
}

/// A lesson, decision or dead end an answer goes against: `contradicts les_…` with the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// `contradicts les_…: <rule>`.
    pub reason: String,
    /// The object id.
    pub object_id: String,
}

/// Answers that do what an active lesson forbids (`never_when`, or a rule "Never X" whose content
/// words all appear in one sentence of the answer), or that propose a recorded dead end again.
pub fn conflicts(conn: &Connection, answer: &str) -> Result<Vec<Conflict>> {
    let sentences: Vec<Vec<String>> = answer
        .split(['.', '\n', ';', '!', '?'])
        .map(content_words)
        .filter(|w| !w.is_empty())
        .collect();
    let hit = |phrase: &str| -> bool {
        let need = content_words(phrase);
        !need.is_empty()
            && sentences
                .iter()
                .any(|s| need.iter().all(|w| s.iter().any(|x| x == w)))
    };
    let mut out = Vec::new();
    let mut st = conn.prepare(
        "SELECT id, rule, never_when FROM lessons WHERE status = 'active' AND kind = 'avoid' ORDER BY id",
    )?;
    let rows: Vec<(String, String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for (id, rule, never) in rows {
        let phrase = if never.trim().is_empty() {
            forbidden(&rule)
        } else {
            Some(never.clone())
        };
        if phrase.as_deref().is_some_and(hit) {
            out.push(Conflict {
                reason: format!("contradicts {id}: {rule}"),
                object_id: id,
            });
        }
    }
    let mut st = conn.prepare("SELECT id, statement FROM dead_ends ORDER BY id")?;
    let rows: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for (id, statement) in rows {
        if content_words(&statement).len() >= 2 && hit(&statement) {
            out.push(Conflict {
                reason: format!("proposes dead end {id}: {statement}"),
                object_id: id,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_is_recomputed() {
        assert_eq!(
            arithmetic_errors("so 12*7 = 82 and 3 + 4 = 7"),
            ["arithmetic: 12*7 != 82"]
        );
        assert_eq!(
            arithmetic_errors("10 / 4 = 2.5, 2,5 x 2 = 5"),
            Vec::<String>::new()
        );
        assert_eq!(arithmetic_errors("7 - 10 = 3"), ["arithmetic: 7-10 != 3"]);
    }

    #[test]
    fn task_kinds_by_keywords() {
        assert_eq!(
            task_kind("Why does cargo test crash with a panic?"),
            "debugging"
        );
        assert_eq!(task_kind("What is 17 * 23 = ?"), "other");
        assert_eq!(task_kind("calculate 17 * 23 = 391 please"), "math");
        assert_eq!(task_kind("Draft an email to the landlord"), "writing");
        assert_eq!(task_kind("hello"), "other");
        for k in KEYS {
            assert!(TASK_KINDS.contains(&k.0));
        }
    }

    #[test]
    fn forbidden_part_of_a_rule() {
        assert_eq!(
            forbidden("Never run rm -rf in the build folder."),
            Some("run rm -rf in the build folder".into())
        );
        assert_eq!(forbidden("Ask before long renders"), None);
    }
}

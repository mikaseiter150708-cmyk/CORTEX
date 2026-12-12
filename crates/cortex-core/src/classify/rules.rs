//! The rules of 05 §4.2 that decide a record's kind before any model is asked, and the importance
//! formula of §4.3. Pure functions: a record in, a kind with its confidence out.

use super::signals::{correction_score, praise_score};
use regex::Regex;
use std::sync::LazyLock;

/// The rules of the table in §4.2, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub enum Rule {
    /// Machine output that matches the error pattern.
    R1,
    /// Any other machine output.
    R2,
    /// The record comes from a file import.
    R3,
    /// Mostly code, or written by an editing tool.
    R4,
    /// A short question of the user.
    R5,
    /// The user corrects.
    R6,
    /// The user praises.
    R7,
    /// An assistant record nothing else matched.
    R8,
}

/// What a rule decided.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct RuleHit {
    /// The rule that matched first.
    pub rule: Rule,
    /// `records.kind`.
    pub kind: &'static str,
    /// `records.kind_conf`.
    pub conf: f64,
}

/// What the rules look at.
#[derive(Debug, Clone, Copy)]
pub struct RuleInput<'a> {
    /// `records.speaker`.
    pub speaker: &'a str,
    /// `records.text`.
    pub text: &'a str,
    /// The record's source is a file import (R3).
    pub from_file: bool,
    /// The record was written by an editing tool (R4): see [`is_edit_tool`].
    pub tool_edit: bool,
    /// `records.text_format = 'code'`: the whole record is code without fences (R4).
    pub code_format: bool,
}

/// The error pattern of R1, verbatim from the spec (also used by the lessons step, §8.3).
pub const ERROR_PATTERN: &str = r"(?i)\b(error|exception|traceback|panic|failed|fatal|ENOENT|EACCES|segmentation fault|exit code [1-9])\b";
static ERROR_RE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(ERROR_PATTERN).ok());

/// R4: share of lines in code fences from which a record counts as code.
pub const CODE_SHARE: f64 = 0.6;
/// R5: a question has at most this many characters.
pub const QUESTION_MAX_CHARS: usize = 400;
/// R7: praise has at most this many characters.
pub const PRAISE_MAX_CHARS: usize = 120;
/// R6 and R7: the lexicon score from which the rule applies.
pub const SIGNAL_MIN: f64 = 0.5;

/// R5: question words at the start, German then English.
const QUESTION_WORDS: [&str; 20] = [
    "wie", "was", "warum", "wieso", "wann", "wo", "kannst", "kann", "soll", "gibt es", "how",
    "what", "why", "when", "where", "can", "could", "should", "is there", "does",
];

/// Tools whose record is an edit of a file (`records.meta.tool`), lower case.
const EDIT_TOOLS: [&str; 13] = [
    "edit",
    "write",
    "multiedit",
    "notebookedit",
    "apply_patch",
    "str_replace_editor",
    "str_replace_based_edit_tool",
    "edit_file",
    "write_file",
    "create_file",
    "replace",
    "search_replace",
    "patch",
];

/// Is this tool name (`records.meta.tool`) one that edits files?
#[must_use]
pub fn is_edit_tool(name: &str) -> bool {
    let lower = name.to_lowercase();
    EDIT_TOOLS.contains(&lower.as_str())
}

/// Does the text match the error pattern of R1?
#[must_use]
pub fn is_error_text(text: &str) -> bool {
    ERROR_RE.as_ref().is_some_and(|re| re.is_match(text))
}

/// Share of the non-empty lines that stand in a code fence (the fence lines count as code).
#[must_use]
pub fn code_share(text: &str) -> f64 {
    let (mut lines, mut code, mut inside) = (0u32, 0u32, false);
    for l in text.lines() {
        let t = l.trim();
        if t.is_empty() {
            continue;
        }
        lines += 1;
        if t.starts_with("```") || t.starts_with("~~~") {
            inside = !inside;
            code += 1;
        } else if inside {
            code += 1;
        }
    }
    if lines == 0 {
        0.0
    } else {
        f64::from(code) / f64::from(lines)
    }
}

fn starts_with_question_word(lower: &str) -> bool {
    QUESTION_WORDS.iter().any(|w| {
        lower.starts_with(w)
            && lower[w.len()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric())
    })
}

/// R5 without the speaker: ends with `?` or starts with a question word, and is short.
#[must_use]
pub fn is_question(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > QUESTION_MAX_CHARS {
        return false;
    }
    t.ends_with('?') || starts_with_question_word(&t.to_lowercase())
}

/// Run the rules R1–R8 in their order; the first that matches decides. `None`: no rule matched (a
/// user's statement, a record of another person) — the model decides, or the kind the import gave stays.
#[must_use]
pub fn apply(r: &RuleInput<'_>) -> Option<RuleHit> {
    let hit = |rule, kind, conf| Some(RuleHit { rule, kind, conf });
    if r.speaker == "machine" {
        return if is_error_text(r.text) {
            hit(Rule::R1, "error", 0.95)
        } else {
            hit(Rule::R2, "log", 0.9)
        };
    }
    if r.from_file {
        return hit(Rule::R3, "file", 0.95);
    }
    if r.tool_edit || r.code_format || code_share(r.text) >= CODE_SHARE {
        return hit(Rule::R4, "code", 0.9);
    }
    if r.speaker == "user" {
        if is_question(r.text) {
            return hit(Rule::R5, "question", 0.8);
        }
        let correction = correction_score(r.text);
        if correction >= SIGNAL_MIN {
            return hit(Rule::R6, "correction", correction);
        }
        let praise = praise_score(r.text);
        if praise >= SIGNAL_MIN && r.text.trim().chars().count() <= PRAISE_MAX_CHARS {
            return hit(Rule::R7, "praise", praise);
        }
    }
    if r.speaker == "assistant" {
        return hit(Rule::R8, "answer", 0.6);
    }
    None
}

/// What the importance formula looks at.
#[derive(Debug, Clone, Copy, Default)]
pub struct ImportanceInput<'a> {
    /// `importance` of the model's answer; `None` in No AI and for records no model saw.
    pub llm: Option<f64>,
    /// The record's kind after classification.
    pub kind: Option<&'a str>,
    /// `records.speaker`.
    pub speaker: &'a str,
    /// `records.token_count`.
    pub token_count: i64,
    /// Links that point at the record.
    pub links_in: i64,
    /// `records.reaction` (`kept`, `followed`, `rejected`, `revised`).
    pub reaction: Option<&'a str>,
}

/// What stands in for the model's importance where no model was asked (§4.3: `0.35 · 0.5`).
pub const NO_AI_IMPORTANCE: f64 = 0.5;

/// The importance of §4.3, 0 … 1.
#[must_use]
pub fn importance(i: &ImportanceInput<'_>) -> f64 {
    let flag = |b: bool| if b { 1.0 } else { 0.0 };
    #[allow(
        clippy::cast_precision_loss,
        reason = "token and link counts are far below 2^52"
    )]
    let (tokens, links) = (i.token_count.max(0) as f64, i.links_in.max(0) as f64);
    let v = 0.35 * i.llm.unwrap_or(NO_AI_IMPORTANCE).clamp(0.0, 1.0)
        + 0.20
            * flag(matches!(
                i.kind,
                Some("decision" | "correction" | "idea" | "plan")
            ))
        + 0.15 * flag(i.speaker == "user")
        + 0.10 * (tokens / 300.0).min(1.0)
        + 0.10 * (links / 5.0).min(1.0)
        + 0.10 * flag(matches!(i.reaction, Some("kept" | "followed")));
    v.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input<'a>(speaker: &'a str, text: &'a str) -> RuleInput<'a> {
        RuleInput {
            speaker,
            text,
            from_file: false,
            tool_edit: false,
            code_format: false,
        }
    }

    fn hit(speaker: &str, text: &str) -> Option<(Rule, &'static str, f64)> {
        apply(&input(speaker, text)).map(|h| (h.rule, h.kind, h.conf))
    }

    #[test]
    fn r1_machine_output_with_an_error_word() {
        // test 16 of the spec
        assert_eq!(
            hit(
                "machine",
                "Traceback (most recent call last):\n  File \"a.py\", line 3\nValueError: bad"
            ),
            Some((Rule::R1, "error", 0.95))
        );
        for text in [
            "error[E0308]: mismatched types",
            "thread 'main' panicked: PANIC in worker",
            "npm ERR! Failed at the build script",
            "open /tmp/x: ENOENT",
            "Segmentation fault (core dumped)",
            "Process finished with exit code 2",
            "FATAL: role does not exist",
            "java.lang.Exception in thread",
        ] {
            assert_eq!(hit("machine", text).map(|h| h.1), Some("error"), "{text}");
        }
        // an error word in a user's or assistant's record is not R1
        assert_ne!(
            hit("assistant", "The error is in line 3.").map(|h| h.0),
            Some(Rule::R1)
        );
    }

    #[test]
    fn r2_other_machine_output_is_a_log() {
        assert_eq!(
            hit("machine", "added 812 packages in 4s"),
            Some((Rule::R2, "log", 0.9))
        );
        // "exit code 0" and words that only contain an error word are no error
        assert_eq!(hit("machine", "exit code 0").map(|h| h.0), Some(Rule::R2));
        assert_eq!(
            hit("machine", "terrors and errorless runs").map(|h| h.0),
            Some(Rule::R2)
        );
        // a machine record never reaches the later rules, even when it is a question or code
        assert_eq!(hit("machine", "```\nls\n```").map(|h| h.0), Some(Rule::R2));
    }

    #[test]
    fn r3_records_of_a_file_import() {
        let mut r = input("other", "Invoice 2026-114\nTotal 400.00");
        r.from_file = true;
        assert_eq!(
            apply(&r).map(|h| (h.rule, h.kind, h.conf)),
            Some((Rule::R3, "file", 0.95))
        );
        // also when the page is a question or code
        r.text = "```\nSELECT 1;\n```";
        assert_eq!(apply(&r).map(|h| h.rule), Some(Rule::R3));
        // but machine output wins: the order of the table
        r.speaker = "machine";
        assert_eq!(apply(&r).map(|h| h.rule), Some(Rule::R2));
    }

    #[test]
    fn r4_mostly_code_or_a_tool_edit() {
        let code = "Here:\n```rust\nfn main() {\n    run();\n}\n```";
        assert!((code_share(code) - 5.0 / 6.0).abs() < 1e-9);
        assert_eq!(hit("assistant", code), Some((Rule::R4, "code", 0.9)));
        assert_eq!(hit("user", code).map(|h| h.0), Some(Rule::R4));
        // 3 of 6 lines: below 60 %
        let prose = "First this.\nThen that.\nAnd:\n```\nls\n```";
        assert!((code_share(prose) - 0.5).abs() < 1e-9);
        assert_eq!(hit("assistant", prose).map(|h| h.0), Some(Rule::R8));
        // exactly 60 %
        let edge = "a\nb\n```\nls\n```";
        assert!((code_share(edge) - 0.6).abs() < 1e-9);
        assert_eq!(hit("assistant", edge).map(|h| h.0), Some(Rule::R4));
        let mut r = input("assistant", "src/main.rs: replaced the loop");
        r.tool_edit = true;
        assert_eq!(apply(&r).map(|h| h.rule), Some(Rule::R4));
        assert!(is_edit_tool("Edit") && is_edit_tool("MultiEdit") && is_edit_tool("apply_patch"));
        assert!(!is_edit_tool("Bash") && !is_edit_tool("Read"));
        let mut r = input("user", "fn main() {}");
        r.code_format = true;
        assert_eq!(apply(&r).map(|h| h.rule), Some(Rule::R4));
        assert!(code_share("").abs() < f64::EPSILON);
    }

    #[test]
    fn r5_short_questions_of_the_user() {
        assert_eq!(
            hit("user", "Wie geht das?"),
            Some((Rule::R5, "question", 0.8))
        );
        for text in [
            "kannst du das Logo blau machen",
            "gibt es dafür ein Plugin",
            "Is there a faster way",
            "does it run on Intel Macs",
            "und jetzt?",
            "Warum",
        ] {
            assert_eq!(hit("user", text).map(|h| h.0), Some(Rule::R5), "{text}");
        }
        // a question word only counts as a whole word at the start
        assert_ne!(hit("user", "Wasser läuft aus").map(|h| h.0), Some(Rule::R5));
        assert_ne!(
            hit("user", "candles are on the table").map(|h| h.0),
            Some(Rule::R5)
        );
        // longer than 400 characters: not R5
        let long = format!("{} ?", "wie ".repeat(120));
        assert!(long.trim().chars().count() > 400);
        assert_ne!(hit("user", &long).map(|h| h.0), Some(Rule::R5));
        // an assistant's question is an answer by R8
        assert_eq!(
            hit("assistant", "Soll ich die alte Version löschen?").map(|h| h.0),
            Some(Rule::R8)
        );
        // the order of the table: a question comes before a correction
        assert_eq!(
            hit("user", "nein, warum machst du das?").map(|h| h.0),
            Some(Rule::R5)
        );
    }

    #[test]
    fn r6_corrections_carry_their_score() {
        let h = apply(&input("user", "nein, nicht so")).unwrap();
        assert_eq!((h.rule, h.kind), (Rule::R6, "correction"));
        assert!((h.conf - 0.7525).abs() < 1e-9);
        assert_eq!(
            hit("user", "mach das nie wieder"),
            Some((Rule::R6, "correction", 0.75))
        );
        // below 0.5 the rule does not apply: a bare "nein" is 0.45
        assert_eq!(hit("user", "nein"), None);
        assert_eq!(hit("user", "NICHT DIE GANZE DATEI"), None);
        // an assistant never corrects
        assert_eq!(
            hit("assistant", "That's wrong, undo it.").map(|h| h.0),
            Some(Rule::R8)
        );
    }

    #[test]
    fn r7_short_praise_carries_its_score() {
        assert_eq!(hit("user", "perfekt"), Some((Rule::R7, "praise", 0.6)));
        let h = apply(&input(
            "user",
            "genau so. so will ich das ab jetzt bei allen kundenseiten",
        ))
        .unwrap();
        assert_eq!((h.rule, h.kind), (Rule::R7, "praise"));
        assert!((h.conf - 0.88).abs() < 1e-9);
        // weak praise alone stays below 0.5
        assert_eq!(hit("user", "ok"), None);
        assert_eq!(hit("user", "danke"), None);
        // longer than 120 characters: no praise by rule
        let long = format!(
            "perfekt, {}",
            "und dann noch die Seite mit den Preisen ".repeat(4)
        );
        assert!(long.trim().chars().count() > 120);
        assert_eq!(hit("user", &long), None);
        // a correction comes first
        assert_eq!(
            hit("user", "nein, nicht so. sonst perfekt").map(|h| h.0),
            Some(Rule::R6)
        );
    }

    #[test]
    fn r8_assistant_records_and_what_no_rule_decides() {
        assert_eq!(
            hit(
                "assistant",
                "Verstanden, ich setze das Projekt mit Tauri 2 auf."
            ),
            Some((Rule::R8, "answer", 0.6))
        );
        assert_eq!(
            hit("user", "nimm tauri, nicht electron. electron ist zu fett"),
            None
        );
        assert_eq!(hit("other", "See you on Thursday."), None);
    }

    #[test]
    fn importance_formula_of_4_3() {
        let base = ImportanceInput {
            speaker: "assistant",
            ..ImportanceInput::default()
        };
        // No AI: 0.35 · 0.5 and nothing else
        assert!((importance(&base) - 0.175).abs() < 1e-9);
        // every term at its maximum
        let all = ImportanceInput {
            llm: Some(1.0),
            kind: Some("decision"),
            speaker: "user",
            token_count: 900,
            links_in: 9,
            reaction: None,
        };
        assert!((importance(&all) - 0.90).abs() < 1e-9);
        let kept = ImportanceInput {
            llm: Some(0.4),
            kind: Some("answer"),
            speaker: "assistant",
            token_count: 150,
            links_in: 1,
            reaction: Some("kept"),
        };
        // 0.14 + 0 + 0 + 0.05 + 0.02 + 0.10
        assert!((importance(&kept) - 0.31).abs() < 1e-9);
        // the example of §4.7, r1: decision of the user, 12 tokens, model says 0.9
        let r1 = ImportanceInput {
            llm: Some(0.9),
            kind: Some("decision"),
            speaker: "user",
            token_count: 12,
            links_in: 0,
            reaction: None,
        };
        assert!((importance(&r1) - (0.315 + 0.20 + 0.15 + 0.004)).abs() < 1e-9);
        for (kind, plus) in [
            ("correction", 0.2),
            ("idea", 0.2),
            ("plan", 0.2),
            ("question", 0.0),
        ] {
            let i = ImportanceInput {
                kind: Some(kind),
                speaker: "other",
                ..ImportanceInput::default()
            };
            assert!((importance(&i) - (0.175 + plus)).abs() < 1e-9, "{kind}");
        }
        // out-of-range input stays in 0 … 1
        let wild = ImportanceInput {
            llm: Some(7.0),
            token_count: -5,
            links_in: -1,
            ..all
        };
        assert!((importance(&wild) - 0.70).abs() < 1e-9);
    }
}

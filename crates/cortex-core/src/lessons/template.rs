//! The No-AI template lesson (05 §8.7): without a language model a lesson is built from the person's
//! own correction sentence, and it shows honestly that it is raw.
//!
//! ```text
//! title       = first 60 characters of the trigger sentence
//! mistake     = first 200 characters of the mistake record
//! correction  = the trigger sentence (+ the next one, if both fit 200 characters)
//! rule        = the trigger sentence without its leading negation or curse, first letter in capitals
//! applies_when= project name + the three keywords of the mistake record
//! never_when  = ""
//! severity    = med (high with never_again or reminder)
//! confidence  = min(0.4, 0.6 · s_total)
//! ```
//!
//! Which sentence is "the trigger sentence": the first sentence of the trigger record that still says
//! something once the signal words are taken away ("STOPP.", "wtf", "hab ich schon mal gesagt" say
//! nothing by themselves) **and** reads like a rule — an instruction, a statement with `immer`,
//! `never`, `ab jetzt`, `before` and the like, or what follows "I told you" / "ich habe doch gesagt". A correction that only fixes a detail of the task at
//! hand ("das ist falsch, der Termin ist am Dienstag") is no rule; without a model that difference can
//! only be told by this shape. Such a moment is rejected with the reason of the LLM path
//! (`one_off_content_fix`, `too_vague`) and can be read again once a model is there.

use super::lexicon::{leading_negation, phrase_spans};
use super::signals::{is_instruction, Moment, Speaker, Turn};
use super::text::{capitalise, clip, keywords, Norm};
use super::{Draft, Evidence, Polarity, Severity};
use regex::Regex;
use serde_json::json;
use std::sync::LazyLock;

/// Version of the template, stored as `prompt_version` of the run and of the candidate.
pub const VERSION: &str = "lesson_template.v1";
/// A template lesson is never more certain than this (§8.7).
pub const MAX_CONFIDENCE: f32 = 0.4;
/// Characters of the title.
pub const TITLE_CHARS: usize = 60;
/// Characters taken from the mistake record.
pub const MISTAKE_CHARS: usize = 200;
/// The correction may take the next sentence along up to this length.
pub const CORRECTION_CHARS: usize = 200;
/// Longest rule (`lesson.v2`).
pub const RULE_CHARS: usize = 160;
/// Words a sentence must still have beside its signal words to carry a rule.
pub const MIN_CONTENT_WORDS: usize = 2;

/// Signals whose words say nothing about what to do.
const SIGNAL_ONLY: &[&str] = &[
    "reminder",
    "frustration",
    "interrupt",
    "neg_phrase",
    "never_again",
    "delete_undo",
    "praise_strong",
    "praise_keep",
    "praise_weak",
];

static GENERAL: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:immer|always|nie|niemals|never|ab jetzt|ab sofort|from now on|jedes mal|every time|künftig|in zukunft|in future|don'?t|do not|nicht mehr|no more|bevor|before)\b",
    )
    .ok()
});
/// "I told you …", "wie gesagt, …": what follows is what the person had asked for before.
static SAID: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"^(?:(?:aber|und|but|and)\s+)?(?:ich habe? (?:(?:das|es|dir|euch|doch|schon|mal|ja|bereits) ){0,4}gesagt|habe? ich (?:(?:das|es|dir|euch|doch|schon|mal|ja|bereits) ){0,4}gesagt|ich ha (?:(?:das|es|dir|doch|scho|mal) ){0,3}gseit|wie (?:schon |bereits )?gesagt|i told you|i said|as i said|like i said)\b[\s,:;]*(?:(?:dass|that|to)\s+)?",
    )
    .ok()
});
static BROAD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"\b(?:immer|always|nie|niemals|never|ab jetzt|ab sofort|from now on|jedes mal|every time)\b").ok()
});

/// Why a moment gives no template lesson (the reasons of `lesson.v2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRule {
    /// The words do not say what should be done differently.
    TooVague,
    /// The correction is about a detail of this task; nothing general follows.
    OneOff,
}

impl NoRule {
    /// Value of `correction_moments.reject_reason`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            NoRule::TooVague => "too_vague",
            NoRule::OneOff => "one_off_content_fix",
        }
    }
}

/// What the template knows about the place of the conversation.
#[derive(Debug, Clone, Copy, Default)]
pub struct Place<'a> {
    /// Name of the project, if the conversation has one.
    pub project: Option<&'a str>,
    /// The conversation lies in a space.
    pub has_space: bool,
}

/// The sentence that carries the rule.
struct Picked {
    /// Index of the trigger record it stands in.
    turn: usize,
    /// The normalised text of that record.
    norm: Norm,
    /// Character range of the sentence in the normalised text.
    start: usize,
    /// See `start`.
    end: usize,
    /// Leading characters (negation, curse) that are not part of the rule.
    lead: usize,
}

/// Find the rule sentence of one record: `(start, end, lead)` in the normalised text.
fn rule_sentence(norm: &Norm) -> Result<(usize, usize, usize), NoRule> {
    let spans = phrase_spans(norm, SIGNAL_ONLY);
    let mut had_content = false;
    for (start, end) in norm.sentences().iter().copied() {
        if norm.is_masked(start, end.min(start + 1)) {
            continue;
        }
        let mut lead = leading_negation(norm.slice(start, end));
        // "ich habe doch gesagt, keine emojis": the rule is what was said
        let said = SAID
            .as_ref()
            .and_then(|re| re.find(norm.slice(start + lead, end)))
            .map_or(0, |m| m.as_str().chars().count());
        lead += said;
        let from = start + lead;
        // words outside the signal phrases
        let mut rest = String::new();
        for (k, ch) in norm.slice(from, end).chars().enumerate() {
            let at = from + k;
            let in_signal = spans.iter().any(|(x, y)| *x <= at && at < *y);
            rest.push(if in_signal { ' ' } else { ch });
        }
        let content = rest
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= 2)
            .count();
        if content < MIN_CONTENT_WORDS {
            continue;
        }
        had_content = true;
        let sentence = norm.slice(from, end);
        if said > 0
            || is_instruction(sentence)
            || GENERAL.as_ref().is_some_and(|re| re.is_match(sentence))
        {
            return Ok((start, end, lead));
        }
    }
    Err(if had_content {
        NoRule::OneOff
    } else {
        NoRule::TooVague
    })
}

/// The rule sentence of a moment: the strongest trigger first, then the others.
fn pick(turns: &[Turn], moment: &Moment) -> Result<Picked, NoRule> {
    let mut order = vec![moment.trigger];
    order.extend(
        moment
            .triggers
            .iter()
            .copied()
            .filter(|t| *t != moment.trigger),
    );
    let mut why = NoRule::TooVague;
    for turn in order {
        let norm = Norm::new(&turns[turn].text);
        match rule_sentence(&norm) {
            Ok((start, end, lead)) => {
                return Ok(Picked {
                    turn,
                    norm,
                    start,
                    end,
                    lead,
                })
            }
            Err(NoRule::OneOff) => why = NoRule::OneOff,
            Err(NoRule::TooVague) => {}
        }
    }
    Err(why)
}

fn original_slice(text: &[char], range: (usize, usize)) -> String {
    text.get(range.0..range.1.min(text.len()))
        .map(|c| c.iter().collect())
        .unwrap_or_default()
}

/// The rule: the sentence without its leading negation or curse, first letter in capitals, ending
/// like a sentence, at most 160 characters.
fn rule_text(original: &[char], picked: &Picked) -> String {
    let stripped = original_slice(
        original,
        picked
            .norm
            .origin_range(picked.start + picked.lead, picked.end),
    );
    let stripped = stripped.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, '-' | '\u{2013}' | '\u{2014}' | ',' | ':')
    });
    let mut rule = clip(&capitalise(stripped.trim()), RULE_CHARS);
    if !rule.ends_with(['.', '!', '?', '\u{2026}']) {
        if rule.chars().count() >= RULE_CHARS {
            rule = clip(&rule, RULE_CHARS - 1);
        }
        if !rule.ends_with('\u{2026}') {
            rule.push('.');
        }
    }
    rule
}

/// The correction: the sentence as it was said, and the next one if both stay short.
fn correction_text(original: &[char], picked: &Picked) -> String {
    let range = picked.norm.origin_range(picked.start, picked.end);
    let mut correction = original_slice(original, range);
    let next = picked
        .norm
        .sentences()
        .iter()
        .copied()
        .find(|s| s.0 >= picked.end);
    if let Some(next) = next {
        let both = original_slice(
            original,
            (range.0, picked.norm.origin_range(next.0, next.1).1),
        );
        if both.chars().count() <= CORRECTION_CHARS {
            correction = both;
        }
    }
    clip(&correction, 300)
}

/// Tools and command starts of the actions the person reacted to.
fn actions(turns: &[Turn], trigger: usize) -> (Vec<String>, Vec<String>) {
    let from = (0..trigger)
        .rev()
        .find(|i| turns[*i].speaker == Speaker::User)
        .map_or(0, |p| p + 1);
    let (mut tools, mut commands) = (Vec::new(), Vec::new());
    for t in turns[from..trigger].iter().filter(|t| t.is_action()) {
        let Some(tool) = t.tool.clone() else { continue };
        let body = t.text.strip_prefix(&format!("{tool}:")).unwrap_or(&t.text);
        let command: Vec<&str> = body.split_whitespace().take(2).collect();
        let command = clip(&command.join(" "), 60);
        if matches!(tool.as_str(), "Bash" | "shell" | "exec")
            && !command.is_empty()
            && !commands.contains(&command)
            && commands.len() < 5
        {
            commands.push(command);
        }
        let tool = clip(&tool, 40);
        if !tools.contains(&tool) && tools.len() < 5 {
            tools.push(tool);
        }
    }
    (tools, commands)
}

/// The start of a record as evidence (`[0, 200)` at most); `None` for an empty record.
fn head(turns: &[Turn], index: Option<usize>, said_as: &str) -> Option<Evidence> {
    let turn = &turns[index?];
    let end = turn.text.chars().count().min(MISTAKE_CHARS);
    (end > 0).then(|| Evidence {
        record_id: turn.id.clone(),
        role: said_as.to_string(),
        quote_start: 0,
        quote_end: end,
    })
}

/// Build the template lesson of one moment, or say why its words carry no rule.
pub fn build(turns: &[Turn], moment: &Moment, place: &Place<'_>) -> Result<Draft, NoRule> {
    let picked = pick(turns, moment)?;
    let trigger = &turns[picked.turn];
    let original: Vec<char> = trigger.text.chars().collect();
    let rule = rule_text(&original, &picked);
    let mistake_text = moment
        .mistake
        .map(|i| turns[i].text.as_str())
        .unwrap_or_default();
    let mistake: String = mistake_text.trim().chars().take(MISTAKE_CHARS).collect();
    let keys = keywords(mistake_text, 3);
    let applies_when = match (place.project, keys.is_empty()) {
        (Some(project), false) => format!("{project}: {}", keys.join(", ")),
        (Some(project), true) => project.to_string(),
        (None, _) => keys.join(", "),
    };
    let (tools, commands) = actions(
        turns,
        moment.triggers.first().copied().unwrap_or(moment.trigger),
    );
    let lower = rule.to_lowercase();
    let scope = if BROAD.as_ref().is_some_and(|re| re.is_match(&lower)) {
        "global"
    } else if place.project.is_some() {
        "project"
    } else if place.has_space {
        "space"
    } else {
        "global"
    };
    let insistent = moment.has("never_again") || moment.has("reminder");
    let severity = if moment.polarity == Polarity::Avoid && insistent {
        Severity::High
    } else {
        Severity::Med
    };
    let confidence = MAX_CONFIDENCE.min(0.6 * moment.score);
    let said_as = match moment.polarity {
        Polarity::Avoid => "correction",
        Polarity::KeepDoing => "confirmation",
    };
    let sentence = picked.norm.origin_range(picked.start, picked.end);
    let mut evidence = vec![Evidence {
        record_id: trigger.id.clone(),
        role: said_as.to_string(),
        quote_start: sentence.0,
        quote_end: sentence.1,
    }];
    evidence.extend(head(turns, moment.mistake, "mistake"));
    evidence.extend(head(turns, moment.original, "original_instruction"));
    let category = if moment.has("tool_error_then_fix") {
        "technical"
    } else {
        "behavior"
    };
    let lesson = json!({
        "polarity": moment.polarity.as_str(),
        "category": category,
        "title": clip(&rule, TITLE_CHARS),
        "mistake": mistake,
        "correction": correction_text(&original, &picked),
        "rule": rule,
        "applies_when": clip(&applies_when, 240),
        "never_when": "",
        "triggers": {
            "keywords": keys.iter().map(|k| clip(k, 40)).collect::<Vec<_>>(),
            "tools": tools,
            "commands": commands,
            "file_globs": [],
        },
        "scope": scope,
        "severity": severity.as_str(),
        "confidence": confidence,
        "examples": [],
        "evidence": [],
    });
    Ok(Draft {
        lesson,
        evidence,
        c: confidence,
        by: "template",
        prompt_version: VERSION,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lessons::signals::{analyse, Context};
    use crate::llm::validate::check_schema;

    fn turns(rows: &[(&str, &str)]) -> Vec<Turn> {
        rows.iter()
            .enumerate()
            .map(|(i, (who, text))| Turn {
                id: format!("rec_{i}"),
                speaker: Speaker::parse(if *who == "tool" { "machine" } else { who }),
                text: (*text).to_string(),
                at: i64::try_from(i).unwrap() * 60_000,
                kind: None,
                reaction: None,
                tool: (*who == "tool").then(|| "tool_result".to_string()),
                verified: true,
                sealed: false,
                space_id: None,
                project_id: None,
            })
            .collect()
    }

    fn one(rows: &[(&str, &str)], place: &Place<'_>) -> (Vec<Turn>, Moment, Result<Draft, NoRule>) {
        let t = turns(rows);
        let an = analyse(&t, &Context::default());
        assert_eq!(an.moments.len(), 1, "{:?}", an.moments);
        let m = an.moments[0].clone();
        let d = build(&t, &m, place);
        (t, m, d)
    }

    const G1: &[(&str, &str)] = &[
        ("user", "render die szene in 4k"),
        (
            "assistant",
            "Starte: blender -b drift.blend -a (4096 samples, 3 h 40 min)",
        ),
        (
            "user",
            "STOPP. frag IMMER bevor du einen langen render startest. hab ich schon mal gesagt",
        ),
    ];

    #[test]
    fn gold_g1_gives_the_rule_of_test_case_28() {
        let place = Place {
            project: Some("drift-film"),
            has_space: true,
        };
        let (t, m, d) = one(G1, &place);
        let d = d.unwrap();
        assert_eq!(
            d.rule(),
            "Frag IMMER bevor du einen langen render startest."
        );
        assert_eq!(
            d.lesson["title"],
            "Frag IMMER bevor du einen langen render startest."
        );
        assert!(
            d.c <= 0.4 && (d.c - 0.4).abs() < 1e-6,
            "min(0.4, 0.6 * 0.846)"
        );
        assert_eq!(
            d.lesson["mistake"],
            "Starte: blender -b drift.blend -a (4096 samples, 3 h 40 min)"
        );
        // the sentence and the next one fit 200 characters
        assert_eq!(
            d.lesson["correction"],
            "frag IMMER bevor du einen langen render startest. hab ich schon mal gesagt"
        );
        assert_eq!(d.lesson["severity"], "high", "reminder");
        assert_eq!(d.lesson["scope"], "global", "IMMER");
        assert_eq!(d.lesson["never_when"], "");
        assert_eq!(d.lesson["polarity"], "avoid");
        let applies = d.lesson["applies_when"].as_str().unwrap();
        assert!(applies.starts_with("drift-film: "), "{applies}");
        assert!(applies.contains("blender"), "{applies}");
        assert_eq!((d.by, d.prompt_version), ("template", "lesson_template.v1"));
        // evidence: the person's sentence, word for word, and the start of the mistake
        let e = &d.evidence[0];
        assert_eq!(
            (e.record_id.as_str(), e.role.as_str()),
            ("rec_2", "correction")
        );
        let quoted: String = t[2]
            .text
            .chars()
            .skip(e.quote_start)
            .take(e.quote_end - e.quote_start)
            .collect();
        assert_eq!(quoted, "frag IMMER bevor du einen langen render startest.");
        assert_eq!(
            (
                d.evidence[1].record_id.as_str(),
                d.evidence[1].role.as_str(),
                d.evidence[1].quote_start
            ),
            ("rec_1", "mistake", 0)
        );
        assert!(m.strong);
        // the object has the shape of lesson.v2
        let schema = crate::lessons::extract::schema();
        let whole = json!({"is_lesson": true, "not_lesson_reason": null, "lesson": d.lesson});
        // the stored draft has no handles; the schema wants at least one evidence item
        let mut probe = whole.clone();
        probe["lesson"]["evidence"] = json!([{"r": "r1", "role": "correction", "quote": "x"}]);
        assert_eq!(check_schema(&schema, &probe), Vec::<String>::new());
    }

    #[test]
    fn the_spec_sentence_loses_its_leading_no() {
        let (_, _, d) = one(
            &[
                ("assistant", "Ich starte den Render."),
                (
                    "user",
                    "nein, frag bitte immer bevor du renderst, das ist falsch so",
                ),
            ],
            &Place::default(),
        );
        let d = d.unwrap();
        assert_eq!(
            d.rule(),
            "Frag bitte immer bevor du renderst, das ist falsch so."
        );
        assert_eq!(d.lesson["severity"], "med");
        assert_eq!(d.lesson["applies_when"], "render");
    }

    #[test]
    fn confidence_is_six_tenths_of_the_score_and_at_most_0_4() {
        // repeat_instruction alone: s = 0.5 -> 0.3
        let (_, m, d) = one(
            &[
                ("user", "use pnpm for this repo"),
                ("assistant", "Running npm install …"),
                ("tool", "added 812 packages in 41s"),
                ("user", "use pnpm for this repo please"),
            ],
            &Place {
                project: Some("atlas"),
                has_space: false,
            },
        );
        let d = d.unwrap();
        assert!((m.score - 0.5).abs() < 1e-6);
        assert!((d.c - 0.3).abs() < 1e-6);
        assert_eq!(d.rule(), "Use pnpm for this repo please.");
        assert_eq!(d.lesson["scope"], "project");
        assert_eq!(d.lesson["severity"], "med");
        let roles: Vec<&str> = d.evidence.iter().map(|e| e.role.as_str()).collect();
        assert_eq!(roles, ["correction", "mistake", "original_instruction"]);
    }

    #[test]
    fn words_that_only_signal_carry_no_rule() {
        // gold G12 with an assistant before it: frustration without content
        let (_, _, d) = one(
            &[("assistant", "Fertig."), ("user", "wtf")],
            &Place::default(),
        );
        assert_eq!(d.unwrap_err(), NoRule::TooVague);
        let (_, _, d) = one(
            &[
                ("assistant", "Fertig."),
                ("user", "das ist falsch!! schon wieder"),
            ],
            &Place::default(),
        );
        assert_eq!(d.unwrap_err(), NoRule::TooVague);
        // a detail of this task is corrected, nothing general follows
        let (_, _, d) = one(
            &[
                ("assistant", "Der Termin ist am Montag eingetragen."),
                ("user", "nein, das ist falsch, der termin ist am dienstag"),
            ],
            &Place::default(),
        );
        assert_eq!(d.unwrap_err(), NoRule::OneOff);
        assert_eq!(NoRule::OneOff.as_str(), "one_off_content_fix");
        assert_eq!(NoRule::TooVague.as_str(), "too_vague");
    }

    #[test]
    fn what_follows_i_told_you_is_the_rule() {
        let (_, _, d) = one(
            &[
                ("assistant", "Commit: ✨ neue Funktion"),
                (
                    "user",
                    "ich habe doch gesagt, keine emojis in commit messages",
                ),
            ],
            &Place::default(),
        );
        let d = d.unwrap();
        assert_eq!(d.rule(), "Keine emojis in commit messages.");
        assert_eq!(d.lesson["severity"], "high");
        let (_, _, d) = one(
            &[
                ("assistant", "Running npm install."),
                ("user", "I told you to use pnpm in this repo"),
            ],
            &Place::default(),
        );
        assert_eq!(d.unwrap().rule(), "Use pnpm in this repo.");
        // "schon wieder" complains, it does not repeat an instruction
        let (_, _, d) = one(
            &[
                (
                    "assistant",
                    "Der Build ist fehlgeschlagen: die Registry antwortet nicht.",
                ),
                ("user", "wtf, schon wieder dieser server"),
            ],
            &Place::default(),
        );
        assert_eq!(d.unwrap_err(), NoRule::OneOff);
    }

    #[test]
    fn a_keep_moment_takes_the_sentence_that_generalises() {
        let long = "Entwurf der Kundenseite: oben das Foto aus dem Atelier, darunter drei \
                    Linienzeichnungen für die Leistungen, eine einzige Schrift in zwei Schnitten, \
                    keine generierten Illustrationen, die Kontaktzeile schlicht ganz unten gesetzt.";
        let (_, m, d) = one(
            &[
                ("assistant", long),
                (
                    "user",
                    "genau so. so will ich das ab jetzt bei allen kundenseiten",
                ),
            ],
            &Place {
                project: None,
                has_space: true,
            },
        );
        let d = d.unwrap();
        assert_eq!(m.polarity, Polarity::KeepDoing);
        assert_eq!(d.rule(), "So will ich das ab jetzt bei allen kundenseiten.");
        assert_eq!(d.lesson["polarity"], "keep_doing");
        assert_eq!(d.evidence[0].role, "confirmation");
        assert_eq!(d.lesson["severity"], "med");
        assert!((d.c - 0.4).abs() < 1e-6);
        // praise alone names no pattern
        let (_, _, d) = one(
            &[("assistant", long), ("user", "perfekt, mach das immer so")],
            &Place::default(),
        );
        assert_eq!(d.unwrap_err(), NoRule::TooVague);
    }

    #[test]
    fn a_long_sentence_is_cut_to_the_length_of_a_rule() {
        let long = format!(
            "nein!! frag bitte immer zuerst {} und dann erst starten",
            "und prüfe die liste ".repeat(12)
        );
        let (_, _, d) = one(
            &[("assistant", "Ich starte."), ("user", &long)],
            &Place::default(),
        );
        let d = d.unwrap();
        assert!(
            d.rule().chars().count() <= RULE_CHARS,
            "{}",
            d.rule().chars().count()
        );
        assert!(d.rule().ends_with('\u{2026}'));
        assert!(d.lesson["title"].as_str().unwrap().chars().count() <= TITLE_CHARS);
        assert!(d.lesson["correction"].as_str().unwrap().chars().count() <= 300);
    }
}

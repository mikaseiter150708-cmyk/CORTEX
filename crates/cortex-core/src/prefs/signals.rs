//! The pre-selection of 05 §10.2 and §11.1, in every mode: which conversations go to job J7, and
//! what the lexicon alone finds in them.
//!
//! A conversation is selected when a user record has a preference or decision phrase, when the
//! person answered a question of the assistant with a short yes or no (the damper case of §8.5: such
//! a "no" is a decision, not a correction), when a record is classified as `decision`, or when the
//! conversation is long (more than 30 user records) and falls into the 1-in-3 sample for implied
//! preferences. The sample is drawn from the conversation's id, so the same conversation is always
//! in or always out.

use super::lexicon::{self, Hit, DECISIONS, PREFERENCES, WEAK};
use crate::lessons::signals::{Speaker, Turn};
use crate::lessons::text::Norm;
use regex::Regex;
use sha2::{Digest as _, Sha256};
use std::sync::LazyLock;

/// A short answer has at most this many characters (05 §8.5).
pub const YES_NO_MAX_CHARS: usize = 40;
/// Above this many user records a conversation may be sampled (05 §10.2).
pub const LONG_USER_RECORDS: usize = 30;
/// One of this many long conversations is sampled.
pub const SAMPLE_ONE_IN: u8 = 3;
/// Base strength of a preference that says always or never (05 §10.3).
pub const BASE_ABSOLUTE: f32 = 0.9;
/// Base strength of a plain statement.
pub const BASE_CLEAR: f32 = 0.7;
/// Base strength of a preference that only follows from behaviour.
pub const BASE_IMPLIED: f32 = 0.5;

/// A preference phrase in a user record.
#[derive(Debug, Clone, PartialEq)]
pub struct PrefSignal {
    /// Index of the record in the conversation.
    pub turn: usize,
    /// Where the phrase stands.
    pub hit: Hit,
    /// 0.9 when the sentence says always or never, else 0.7 (05 §10.3).
    pub base: f32,
    /// The lexicon alone may propose it: a lasting wish, not a question. A weak phrase ("ich will",
    /// "I like") only with always or never in its sentence.
    pub candidate: bool,
}

/// A decision phrase in a user record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionSignal {
    /// Index of the record in the conversation.
    pub turn: usize,
    /// Where the phrase stands.
    pub hit: Hit,
    /// The lexicon alone may propose it (not a question).
    pub candidate: bool,
}

/// A short yes or no to a question of the assistant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YesNo {
    /// Index of the assistant record that asks.
    pub question: usize,
    /// Character offsets of the question (its last sentence) in that record.
    pub question_span: (usize, usize),
    /// Index of the user record that answers.
    pub answer: usize,
    /// Character offsets of the answer word in that record.
    pub answer_span: (usize, usize),
    /// The answer is a yes.
    pub yes: bool,
}

/// What the pre-selection found in one conversation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Selection {
    /// Preference phrases.
    pub preferences: Vec<PrefSignal>,
    /// Decision phrases.
    pub decisions: Vec<DecisionSignal>,
    /// Short answers to questions of the assistant.
    pub yes_no: Vec<YesNo>,
    /// Records classified as `decision`.
    pub decision_records: Vec<usize>,
    /// More than 30 user records, and in the sample.
    pub sampled: bool,
}

impl Selection {
    /// Does the conversation go to J7?
    #[must_use]
    pub fn selected(&self) -> bool {
        !self.preferences.is_empty()
            || !self.decisions.is_empty()
            || !self.yes_no.is_empty()
            || !self.decision_records.is_empty()
            || self.sampled
    }

    /// Why, as short names for the run log.
    #[must_use]
    pub fn reasons(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.preferences.is_empty() {
            out.push("preference_lexicon");
        }
        if !self.decisions.is_empty() {
            out.push("decision_lexicon");
        }
        if !self.yes_no.is_empty() {
            out.push("yes_no");
        }
        if !self.decision_records.is_empty() {
            out.push("kind_decision");
        }
        if self.sampled {
            out.push("long_sample");
        }
        out
    }
}

static NO: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^\s*(nein|nee|nö|no|nope)\b").ok());
static YES: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^\s*(ja|jep|jo|yes|yep|yeah|ok|okay|klar|gerne|mach das|do it)\b").ok()
});

/// Is a long conversation in the 1-in-3 sample? Decided by its id alone.
#[must_use]
pub fn in_sample(conversation_id: &str) -> bool {
    let digest = Sha256::digest(conversation_id.as_bytes());
    digest[0] % SAMPLE_ONE_IN == 0
}

/// The last sentence of an assistant message, when it is a question: its character offsets.
fn closing_question(text: &str) -> Option<(usize, usize)> {
    let norm = Norm::new(text);
    let (a, b) = *norm.sentences().last()?;
    norm.slice(a, b)
        .trim_end()
        .ends_with('?')
        .then(|| norm.origin_range(a, b))
}

/// Find the short answers of 05 §8.5: the message before is the assistant's (tool output in between
/// is skipped), it ends with a question, and the user record has at most 40 characters and begins
/// with yes or no.
fn yes_no(turns: &[Turn]) -> Vec<YesNo> {
    let mut out = Vec::new();
    for (i, t) in turns.iter().enumerate() {
        if t.speaker != Speaker::User
            || t.sealed
            || t.text.trim().chars().count() > YES_NO_MAX_CHARS
        {
            continue;
        }
        let Some(q) = turns[..i]
            .iter()
            .rposition(|p| p.speaker != Speaker::Machine)
            .filter(|q| turns[*q].speaker == Speaker::Assistant)
        else {
            continue;
        };
        let Some(question_span) = closing_question(&turns[q].text) else {
            continue;
        };
        let norm = Norm::new(&t.text);
        let word = |re: &LazyLock<Option<Regex>>| {
            re.as_ref()
                .and_then(|re| re.captures(&norm.text))
                .and_then(|c| c.get(1))
                .map(|m| norm.origin_range(norm.char_at(m.start()), norm.char_at(m.end())))
        };
        let (answer_span, yes) = match (word(&NO), word(&YES)) {
            (Some(span), _) => (span, false),
            (None, Some(span)) => (span, true),
            (None, None) => continue,
        };
        out.push(YesNo {
            question: q,
            question_span,
            answer: i,
            answer_span,
            yes,
        });
    }
    out
}

/// Run the pre-selection over one conversation.
#[must_use]
pub fn select(conversation_id: &str, turns: &[Turn]) -> Selection {
    let mut sel = Selection::default();
    let mut users = 0usize;
    for (i, t) in turns.iter().enumerate() {
        if t.kind.as_deref() == Some("decision") && !t.sealed {
            sel.decision_records.push(i);
        }
        if t.speaker != Speaker::User || t.sealed {
            continue;
        }
        users += 1;
        for hit in PREFERENCES.scan(&t.text) {
            let sentence = hit.sentence_text(&t.text);
            let absolute = lexicon::is_absolute(&sentence);
            sel.preferences.push(PrefSignal {
                turn: i,
                base: if absolute { BASE_ABSOLUTE } else { BASE_CLEAR },
                candidate: !hit.question && (hit.tag != WEAK || absolute),
                hit,
            });
        }
        for hit in DECISIONS.scan(&t.text) {
            sel.decisions.push(DecisionSignal {
                turn: i,
                candidate: !hit.question,
                hit,
            });
        }
    }
    sel.yes_no = yes_no(turns);
    sel.sampled = users > LONG_USER_RECORDS && in_sample(conversation_id);
    sel
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn turn(i: usize, who: &str, text: &str) -> Turn {
        Turn {
            id: format!("rec_{i:026}"),
            speaker: Speaker::parse(who),
            text: text.to_string(),
            at: 1_000 * i64::try_from(i).unwrap_or(0),
            kind: None,
            reaction: None,
            tool: None,
            verified: false,
            sealed: false,
            space_id: None,
            project_id: None,
        }
    }

    pub(crate) fn turns(rows: &[(&str, &str)]) -> Vec<Turn> {
        rows.iter()
            .enumerate()
            .map(|(i, (who, text))| turn(i, who, text))
            .collect()
    }

    #[test]
    fn example_11_5_is_selected_by_both_word_lists() {
        let t = turns(&[
            (
                "user",
                "wir bleiben bei sqlite + sqlcipher, postgres ist overkill für eine lokale app",
            ),
            (
                "assistant",
                "Okay. Soll ich trotzdem eine Abstraktion für Postgres vorsehen?",
            ),
            (
                "user",
                "nein. und antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe",
            ),
        ]);
        let sel = select("conv_X", &t);
        assert!(sel.selected());
        assert_eq!(sel.reasons(), ["preference_lexicon", "decision_lexicon"]);
        assert_eq!(sel.decisions[0].hit.name, "bleiben bei");
        let p = &sel.preferences[0];
        assert_eq!((p.turn, p.hit.name, p.candidate), (2, "bitte immer", true));
        assert!((p.base - BASE_ABSOLUTE).abs() < f32::EPSILON);
        // the answer is longer than 40 characters: not the short "no" of §8.5
        assert_eq!(sel.yes_no.len(), 0);
    }

    #[test]
    fn a_short_no_to_a_question_is_a_decision_signal() {
        // G03
        let t = turns(&[
            (
                "assistant",
                "Ich habe die neue Version gebaut. Soll ich die alte Version löschen?",
            ),
            ("user", "nein"),
        ]);
        let sel = select("conv_X", &t);
        assert_eq!(sel.reasons(), ["yes_no"]);
        let y = &sel.yes_no[0];
        assert_eq!(
            (y.question, y.answer, y.yes, y.answer_span),
            (0, 1, false, (0, 4))
        );
        let q: String = t[0]
            .text
            .chars()
            .skip(y.question_span.0)
            .take(y.question_span.1 - y.question_span.0)
            .collect();
        assert_eq!(q, "Soll ich die alte Version löschen?");
        // English, with tool output between question and answer; a yes
        let t = turns(&[
            ("assistant", "Shall I start the render?"),
            ("machine", "queue: empty"),
            ("user", "Yes, go"),
        ]);
        let y = &select("conv_X", &t).yes_no[0];
        assert!(y.yes && y.question == 0 && y.answer == 2);
        // no question before it, or a long answer: nothing
        assert!(!select("c", &turns(&[("assistant", "Fertig."), ("user", "nein")])).selected());
        assert!(!select(
            "c",
            &turns(&[
                ("assistant", "Soll ich das löschen?"),
                (
                    "user",
                    "nein, wobei ich mir das noch einmal in Ruhe ansehen muss"
                )
            ])
        )
        .selected());
        // the user speaks first: nothing to answer
        assert!(!select("c", &turns(&[("user", "nein")])).selected());
    }

    #[test]
    fn weak_phrases_select_but_only_lasting_ones_are_candidates() {
        let t = turns(&[
            ("user", "ich will das bild als png"),
            ("assistant", "Hier."),
            ("user", "ich will immer png, nie jpg"),
            ("assistant", "Gut."),
            ("user", "was heisst ab jetzt?"),
            ("user", "I prefer short answers"),
        ]);
        let sel = select("conv_X", &t);
        let got: Vec<(usize, &str, bool, f32)> = sel
            .preferences
            .iter()
            .map(|p| (p.turn, p.hit.name, p.candidate, p.base))
            .collect();
        assert_eq!(
            got,
            [
                (0, "ich will", false, BASE_CLEAR),
                (2, "ich will", true, BASE_ABSOLUTE),
                (4, "ab jetzt", false, BASE_ABSOLUTE),
                (5, "i prefer", true, BASE_CLEAR),
            ]
        );
    }

    #[test]
    fn long_conversations_are_sampled_by_their_id_and_decision_records_select() {
        let mut rows = Vec::new();
        for _ in 0..31 {
            rows.push(("user", "weiter"));
            rows.push(("assistant", "Erledigt."));
        }
        let t = turns(&rows);
        let ids: Vec<String> = (0..60).map(|i| format!("conv_{i:03}")).collect();
        let picked = ids.iter().filter(|id| select(id, &t).sampled).count();
        // one in three, give or take
        assert!((10..=30).contains(&picked), "{picked} of 60");
        for id in &ids {
            assert_eq!(select(id, &t).sampled, in_sample(id));
            assert_eq!(select(id, &t).selected(), in_sample(id));
        }
        // 30 user records are not long yet
        assert!(ids.iter().all(|id| !select(id, &t[..60]).sampled));
        let mut t = turns(&[("user", "tauri"), ("assistant", "Gut.")]);
        t[0].kind = Some("decision".into());
        assert_eq!(select("c", &t).reasons(), ["kind_decision"]);
        // a sealed record never selects
        let mut t = turns(&[("user", "bitte immer auf deutsch")]);
        t[0].sealed = true;
        assert!(!select("c", &t).selected());
    }
}

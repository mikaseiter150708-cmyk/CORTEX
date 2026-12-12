//! The pre-selection of 05 §13.1, in every mode: the word lists for directions (idea, hypothesis,
//! plan), dead ends and outcomes, and the open questions of the person that nobody answered.
//!
//! Hits inside code, block quotes and quotation marks do not count. For a dead end the lists also
//! give what the path without a model stores: what was tried (the words before the phrase) and why
//! it failed (the words after it). A dead end without a visible reason is not one (§13.3).

use crate::lessons::signals::{Speaker, Turn};
use crate::lessons::text::{keywords, Norm};
use crate::prefs::lexicon::{Hit, List};
use regex::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// From this cosine an answer of the assistant is about a question (§13.1).
pub const ANSWERED_COSINE: f32 = 0.6;
/// How many records after a question are looked at for its answer.
pub const ANSWER_REACH: usize = 6;
/// A question worth keeping has at least this many words.
pub const QUESTION_MIN_WORDS: usize = 4;
/// A reason has at least this many words.
pub const REASON_MIN_WORDS: usize = 2;
/// Without an embedding provider: the share of telling words two texts must have in common to be
/// about the same thing (of the shorter one's words).
pub const LEXICAL_MIN: f32 = 0.34;

/// 05 §13.1, rows "Direction": the tag is the kind.
pub static DIRECTIONS: LazyLock<List> = LazyLock::new(|| {
    List::new(&[
        ("man müsste mal", "idea", r"man müsste mal\b"),
        ("man könnte", "idea", r"man könnte\b"),
        ("was wäre, wenn", "idea", r"was wäre,? wenn\b"),
        ("idee:", "idea", r"idee:"),
        ("wäre cool, wenn", "idea", r"wäre cool,? wenn\b"),
        (
            "vielleicht sollten wir",
            "idea",
            r"vielleicht sollten wir\b",
        ),
        ("irgendwann will ich", "idea", r"irgendwann will ich\b"),
        ("what if", "idea", r"what if\b"),
        ("we could", "idea", r"we could\b"),
        ("someone should", "idea", r"someone should\b"),
        ("idea:", "idea", r"idea:"),
        ("it would be cool if", "idea", r"it would be cool if\b"),
        ("maybe we should", "idea", r"maybe we should\b"),
        ("one day i want to", "idea", r"one day i want to\b"),
        ("ich glaube, dass", "hypothesis", r"ich glaube,? dass\b"),
        ("ich vermute", "hypothesis", r"ich vermute\b"),
        (
            "wahrscheinlich liegt es an",
            "hypothesis",
            r"wahrscheinlich liegt es an\b",
        ),
        ("meine these", "hypothesis", r"meine these\b"),
        ("i think that", "hypothesis", r"i think that\b"),
        ("my guess is", "hypothesis", r"my guess is\b"),
        ("i suspect", "hypothesis", r"i suspect\b"),
        ("hypothesis:", "hypothesis", r"hypothesis:"),
        ("probably because", "hypothesis", r"probably because\b"),
        ("ich werde", "plan", r"ich werde\b"),
        ("nächste woche", "plan", r"nächste woche\b"),
        ("plan:", "plan", r"plan:"),
        ("todo", "plan", r"todo\b"),
        ("als nächstes", "plan", r"als nächstes\b"),
        ("i will", "plan", r"i will\b"),
        ("next week", "plan", r"next week\b"),
        ("next step", "plan", r"next step\b"),
    ])
});

/// 05 §13.1, row "Dead End": the tag is the kind the path without a model gives. "geht nicht, weil"
/// also matches the past tense and a bare comma before the reason ("ging nicht, ort crasht …"), the
/// wording of the spec's own example in §13.5.
pub static DEAD_ENDS: LazyLock<List> = LazyLock::new(|| {
    List::new(&[
        (
            "hat nicht funktioniert",
            "failed_attempt",
            r"ha(?:t|ben) nicht funktioniert\b",
        ),
        (
            "geht nicht, weil",
            "failed_attempt",
            r"(?:geht|ging) nicht(?:\s*,\s*weil\b|\s+weil\b|\s*,)",
        ),
        ("verworfen", "rejected_option", r"verworfen\b"),
        ("sackgasse", "failed_attempt", r"sackgasse\b"),
        ("lassen wir", "rejected_option", r"lassen wir\b"),
        ("bringt nichts", "failed_attempt", r"bringt nichts\b"),
        ("war ein fehler", "failed_attempt", r"war ein fehler\b"),
        ("aufgegeben", "abandoned_plan", r"aufgegeben\b"),
        ("didn't work", "failed_attempt", r"did(?:n't| not) work\b"),
        (
            "doesn't work because",
            "failed_attempt",
            r"does(?:n't| not) work because\b",
        ),
        ("dropped", "rejected_option", r"dropped\b"),
        ("dead end", "failed_attempt", r"dead end\b"),
        ("gave up", "abandoned_plan", r"gave up\b"),
        ("scrap that", "rejected_option", r"scrap that\b"),
        ("waste of time", "failed_attempt", r"waste of time\b"),
        ("abandoned", "abandoned_plan", r"abandoned\b"),
    ])
});

/// 05 §13.1, row "Outcome": the tag is the result the phrase suggests.
pub static OUTCOMES: LazyLock<List> = LazyLock::new(|| {
    List::new(&[
        ("hat geklappt", "implemented", r"hat geklappt\b"),
        ("funktioniert jetzt", "implemented", r"funktioniert jetzt\b"),
        ("umgesetzt", "implemented", r"umgesetzt\b"),
        ("bestätigt", "confirmed", r"bestätigt\b"),
        ("stimmt doch nicht", "disproved", r"stimmt doch nicht\b"),
        ("widerlegt", "disproved", r"widerlegt\b"),
        ("live", "implemented", r"live\b"),
        ("fertig", "implemented", r"fertig\b"),
        ("it worked", "implemented", r"it worked\b"),
        ("works now", "implemented", r"works now\b"),
        ("shipped", "implemented", r"shipped\b"),
        ("confirmed", "confirmed", r"confirmed\b"),
        ("turned out wrong", "disproved", r"turned out wrong\b"),
        ("disproved", "disproved", r"disproved\b"),
        ("done", "implemented", r"done\b"),
    ])
});

/// A direction phrase in a user record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectionSignal {
    /// Index of the record in the conversation.
    pub turn: usize,
    /// `idea`, `hypothesis`, `plan` or `question`.
    pub kind: &'static str,
    /// The lexicon entry, or `open_question`.
    pub signal: &'static str,
    /// Character offsets of the sentence in the record.
    pub sentence: (usize, usize),
}

/// A dead-end phrase in a user record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeadEndSignal {
    /// Index of the record in the conversation.
    pub turn: usize,
    /// Kind the phrase suggests.
    pub kind: &'static str,
    /// The lexicon entry.
    pub signal: &'static str,
    /// Character offsets of the sentence in the record.
    pub sentence: (usize, usize),
    /// What was tried: the words before the phrase, or the whole sentence.
    pub statement: String,
    /// Why it failed: the words after the phrase. `None`: no reason visible — the path without a
    /// model stores no dead end then.
    pub reason: Option<String>,
}

/// An outcome phrase in a user record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeSignal {
    /// Index of the record in the conversation.
    pub turn: usize,
    /// `implemented`, `confirmed` or `disproved`.
    pub result: &'static str,
    /// The lexicon entry.
    pub signal: &'static str,
    /// Character offsets of the sentence in the record.
    pub sentence: (usize, usize),
}

/// What the pre-selection found in one conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// Ideas, hypotheses, plans and open questions.
    pub directions: Vec<DirectionSignal>,
    /// Dead ends.
    pub dead_ends: Vec<DeadEndSignal>,
    /// Outcomes.
    pub outcomes: Vec<OutcomeSignal>,
}

impl Selection {
    /// Does the conversation go to J8? Outcome phrases alone count only when a direction is known
    /// that they could be about (`known_directions`).
    #[must_use]
    pub fn selected(&self, known_directions: bool) -> bool {
        !self.directions.is_empty()
            || !self.dead_ends.is_empty()
            || (known_directions && !self.outcomes.is_empty())
    }
}

static REQUEST: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"^\W*(?:(?:kannst|könntest|würdest|magst|willst|machst) du\b|(?:can|could|would|will) you\b|bitte\b|please\b)",
    )
    .ok()
});
static CONNECTOR: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^[\s,:;.\-\u{2013}\u{2014}]*(?:(?:for us|for me|für uns|für mich)\b[\s,:;.\-\u{2013}\u{2014}]*)?(?:(?:weil|da|denn|because|since|as)\b)?[\s,:]*",
    )
    .ok()
});
/// The copula before a noun phrase ("X is a dead end", "X was a waste of time", "X ist eine
/// Sackgasse"): it belongs to neither part, what was tried is X (critic 8A round 3, H4).
static COPULA: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s+(?:is|was|are|were|has been|have been|seems|turned out to be|ist|war|sind|waren)(?:\s+(?:a|an|the|just a|really a|ein|eine|einer|die|der))?\s*$",
    )
    .ok()
});

fn word_count(text: &str) -> usize {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .count()
}

fn tidy(text: &str) -> String {
    text.trim()
        .trim_matches(|c: char| matches!(c, ',' | ';' | ':' | '-' | '\u{2013}' | '\u{2014}'))
        .trim()
        .to_string()
}

/// What was tried and why it failed, from the sentence of a dead-end phrase.
fn dead_end_parts(text: &str, hit: &Hit) -> (String, Option<String>) {
    let after = hit.after(text);
    let reason = CONNECTOR
        .as_ref()
        .map_or(after.clone(), |re| re.replace(&after, "").into_owned());
    let reason = tidy(reason.trim_end_matches(['.', '!']));
    let before = hit.before(text);
    let before = COPULA
        .as_ref()
        .map_or(before.clone(), |re| re.replace(&before, "").into_owned());
    let before = tidy(&before);
    let statement = if word_count(&before) >= REASON_MIN_WORDS {
        before
    } else {
        tidy(&hit.sentence_text(text))
    };
    (
        statement,
        Some(reason).filter(|r| word_count(r) >= REASON_MIN_WORDS),
    )
}

/// The questions of a record the person did not address to the assistant as a request: character
/// offsets of each question sentence with at least four words, outside code and quotes.
fn questions(text: &str) -> Vec<(usize, usize)> {
    let norm = Norm::new(text);
    norm.sentences()
        .iter()
        .filter(|(a, b)| {
            let s = norm.slice(*a, *b);
            s.trim_end().ends_with('?')
                && !norm.is_masked(*a, *b)
                && word_count(s) >= QUESTION_MIN_WORDS
                && !REQUEST.as_ref().is_some_and(|re| re.is_match(s))
        })
        .map(|(a, b)| norm.origin_range(*a, *b))
        .collect()
}

/// Run the pre-selection over one conversation. `cosine(i, j)` is the similarity of two records if
/// vectors exist; without it a question counts as answered as soon as the assistant says anything
/// within the next records.
#[must_use]
pub fn select(turns: &[Turn], cosine: Option<&dyn Fn(usize, usize) -> Option<f32>>) -> Selection {
    let mut sel = Selection::default();
    for (i, t) in turns.iter().enumerate() {
        if t.speaker != Speaker::User || t.sealed {
            continue;
        }
        let mut taken: Vec<(usize, usize)> = Vec::new();
        for hit in DIRECTIONS.scan(&t.text) {
            if taken.contains(&hit.sentence) {
                continue;
            }
            taken.push(hit.sentence);
            sel.directions.push(DirectionSignal {
                turn: i,
                kind: hit.tag,
                signal: hit.name,
                sentence: hit.sentence,
            });
        }
        for hit in DEAD_ENDS.scan(&t.text) {
            if hit.question {
                continue;
            }
            let (statement, reason) = dead_end_parts(&t.text, &hit);
            sel.dead_ends.push(DeadEndSignal {
                turn: i,
                kind: hit.tag,
                signal: hit.name,
                sentence: hit.sentence,
                statement,
                reason,
            });
        }
        for hit in OUTCOMES.scan(&t.text) {
            if hit.question {
                continue;
            }
            sel.outcomes.push(OutcomeSignal {
                turn: i,
                result: hit.tag,
                signal: hit.name,
                sentence: hit.sentence,
            });
        }
        for span in questions(&t.text) {
            if taken.contains(&span) {
                continue;
            }
            let replies: Vec<usize> = (i + 1..turns.len().min(i + 1 + ANSWER_REACH))
                .take_while(|j| turns[*j].speaker != Speaker::User)
                .filter(|j| turns[*j].speaker == Speaker::Assistant)
                .collect();
            let answered = replies.iter().any(|j| match cosine.and_then(|c| c(i, *j)) {
                Some(c) => c >= ANSWERED_COSINE,
                None => true,
            });
            if !answered {
                sel.directions.push(DirectionSignal {
                    turn: i,
                    kind: "question",
                    signal: "open_question",
                    sentence: span,
                });
            }
        }
    }
    sel
}

/// The user records whose questions may need a cosine to tell whether they were answered, with the
/// assistant records that could answer them: pairs `(question, reply)`.
#[must_use]
pub fn answer_pairs(turns: &[Turn]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (i, t) in turns.iter().enumerate() {
        if t.speaker != Speaker::User || t.sealed || questions(&t.text).is_empty() {
            continue;
        }
        out.extend(
            (i + 1..turns.len().min(i + 1 + ANSWER_REACH))
                .take_while(|j| turns[*j].speaker != Speaker::User)
                .filter(|j| turns[*j].speaker == Speaker::Assistant)
                .map(|j| (i, j)),
        );
    }
    out
}

fn stems(text: &str) -> BTreeSet<String> {
    keywords(text, 24)
        .into_iter()
        .map(|w| w.chars().take(5).collect())
        .collect()
}

/// How much two texts share when no embedding provider can say: telling words (first five letters,
/// so "folder" meets "folders") in common, over the words of the text that has fewer.
#[must_use]
pub fn overlap(a: &str, b: &str) -> f32 {
    let (a, b) = (stems(a), stems(b));
    let least = a.len().min(b.len());
    if least == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss, reason = "word counts of one message")]
    let share = a.intersection(&b).count() as f32 / least as f32;
    share
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::signals::tests::turns;

    fn names(list: &List, text: &str) -> Vec<&'static str> {
        list.scan(text).into_iter().map(|h| h.name).collect()
    }

    #[test]
    fn every_entry_of_13_1_matches_its_own_wording() {
        let table: [(&List, &[&str]); 3] = [
            (
                &DIRECTIONS,
                &[
                    "man müsste mal",
                    "man könnte",
                    "was wäre, wenn",
                    "idee:",
                    "wäre cool, wenn",
                    "vielleicht sollten wir",
                    "irgendwann will ich",
                    "what if",
                    "we could",
                    "someone should",
                    "idea:",
                    "it would be cool if",
                    "maybe we should",
                    "one day I want to",
                    "ich glaube, dass",
                    "ich vermute",
                    "wahrscheinlich liegt es an",
                    "meine these",
                    "I think that",
                    "my guess is",
                    "I suspect",
                    "hypothesis:",
                    "probably because",
                    "ich werde",
                    "nächste woche",
                    "plan:",
                    "todo",
                    "als nächstes",
                    "I will",
                    "next week",
                    "next step",
                ],
            ),
            (
                &DEAD_ENDS,
                &[
                    "hat nicht funktioniert",
                    "geht nicht, weil",
                    "verworfen",
                    "sackgasse",
                    "lassen wir",
                    "bringt nichts",
                    "war ein fehler",
                    "aufgegeben",
                    "didn't work",
                    "doesn't work because",
                    "dropped",
                    "dead end",
                    "gave up",
                    "scrap that",
                    "waste of time",
                    "abandoned",
                ],
            ),
            (
                &OUTCOMES,
                &[
                    "hat geklappt",
                    "funktioniert jetzt",
                    "umgesetzt",
                    "bestätigt",
                    "stimmt doch nicht",
                    "widerlegt",
                    "live",
                    "fertig",
                    "it worked",
                    "works now",
                    "shipped",
                    "confirmed",
                    "turned out wrong",
                    "disproved",
                    "done",
                ],
            ),
        ];
        for (list, wordings) in table {
            assert_eq!(list.len(), wordings.len());
            for w in wordings {
                let found = names(list, &format!("also {w} das mit dem export"));
                assert!(
                    found.iter().any(|n| n.eq_ignore_ascii_case(w)),
                    "{w}: {found:?}"
                );
            }
        }
        // kinds and results
        let kind = |t: &str| DIRECTIONS.scan(t)[0].tag;
        assert_eq!(kind("was wäre wenn wir das cachen"), "idea");
        assert_eq!(kind("my guess is the cache"), "hypothesis");
        assert_eq!(kind("Plan: erst die tests"), "plan");
        assert_eq!(OUTCOMES.scan("widerlegt, leider")[0].tag, "disproved");
        assert_eq!(
            DEAD_ENDS.scan("we gave up on redis")[0].tag,
            "abandoned_plan"
        );
        // not inside other words, not in quotes
        assert_eq!(OUTCOMES.scan("delivery and undone work").len(), 0);
        assert_eq!(DEAD_ENDS.scan("er sagte \"das bringt nichts\"").len(), 0);
    }

    #[test]
    fn example_13_5_gives_an_idea_and_a_dead_end_with_its_reason() {
        let t = turns(&[
            ("user", "was wäre, wenn die notes direkt als obsidian canvas rauskommen?"),
            ("assistant", "Möglich: .canvas ist JSON mit nodes und edges …"),
            ("user", "ich hab gestern versucht die embeddings mit nomic-embed in rust direkt zu laden, ging nicht, ort crasht auf intel macs"),
        ]);
        let sel = select(&t, None);
        assert_eq!(sel.directions.len(), 1);
        let d = &sel.directions[0];
        assert_eq!((d.turn, d.kind, d.signal), (0, "idea", "was wäre, wenn"));
        assert_eq!(d.sentence, (0, t[0].text.chars().count()));
        assert_eq!(sel.dead_ends.len(), 1);
        let e = &sel.dead_ends[0];
        assert_eq!((e.turn, e.kind), (2, "failed_attempt"));
        assert_eq!(
            e.statement,
            "ich hab gestern versucht die embeddings mit nomic-embed in rust direkt zu laden"
        );
        assert_eq!(e.reason.as_deref(), Some("ort crasht auf intel macs"));
        assert_eq!(sel.outcomes.len(), 0);
        assert!(sel.selected(false));
    }

    #[test]
    fn a_dead_end_needs_a_reason_and_outcomes_need_a_known_direction() {
        let t = turns(&[("user", "redis haben wir verworfen")]);
        let sel = select(&t, None);
        assert_eq!(sel.dead_ends[0].reason, None);
        let t = turns(&[(
            "user",
            "Running Redis there doesn't work because the box has 512 MB of RAM.",
        )]);
        let e = &select(&t, None).dead_ends[0];
        assert_eq!(
            (e.statement.as_str(), e.reason.as_deref()),
            ("Running Redis there", Some("the box has 512 MB of RAM"))
        );
        // one word before the phrase says too little: the whole sentence is what was tried
        let t = turns(&[("user", "Redis doesn't work because the box is small.")]);
        assert_eq!(
            select(&t, None).dead_ends[0].statement,
            "Redis doesn't work because the box is small."
        );
        let t = turns(&[("user", "hdbscan works now, folders look right")]);
        let sel = select(&t, None);
        assert_eq!(sel.outcomes[0].result, "implemented");
        assert!(!sel.selected(false) && sel.selected(true));
    }

    #[test]
    fn a_dead_end_named_with_is_a_keeps_what_was_tried_whole() {
        // critic 8A round 3, H4: the line read "Electron for the desktop app is a — for us: …"
        let t = turns(&[(
            "user",
            "Electron for the desktop app is a dead end for us: the laptops in the field are old.",
        )]);
        let e = &select(&t, None).dead_ends[0];
        assert_eq!(
            (e.statement.as_str(), e.reason.as_deref()),
            (
                "Electron for the desktop app",
                Some("the laptops in the field are old")
            )
        );
        let t = turns(&[(
            "user",
            "The second sync server was a waste of time because nobody ran it.",
        )]);
        let e = &select(&t, None).dead_ends[0];
        assert_eq!(
            (e.statement.as_str(), e.reason.as_deref()),
            ("The second sync server", Some("nobody ran it"))
        );
        for e in &select(&t, None).dead_ends {
            assert!(!e.statement.ends_with(" a") && !e.statement.ends_with(" is"));
        }
    }

    #[test]
    fn a_question_is_open_when_nobody_answers_it() {
        // answered by the next message
        let t = turns(&[
            ("user", "warum ist der import eigentlich so langsam?"),
            ("assistant", "Weil jede Datei einzeln versiegelt wird."),
        ]);
        assert_eq!(select(&t, None).directions.len(), 0);
        // the same with vectors that say the reply is about something else
        let far = |_: usize, _: usize| Some(0.2f32);
        let d = select(&t, Some(&far)).directions;
        assert_eq!((d[0].kind, d[0].signal), ("question", "open_question"));
        let near = |_: usize, _: usize| Some(0.7f32);
        assert_eq!(select(&t, Some(&near)).directions.len(), 0);
        assert_eq!(answer_pairs(&t), [(0, 1)]);
        // the last word of the conversation, a request, a short one
        let t = turns(&[
            ("assistant", "Fertig."),
            (
                "user",
                "ok. ob das auch mit 300.000 records noch schnell genug ist?",
            ),
        ]);
        let d = select(&t, None).directions;
        assert_eq!(d.len(), 1);
        assert_eq!(
            crate::lessons::text::char_slice(&t[1].text, d[0].sentence.0, d[0].sentence.1),
            "ob das auch mit 300.000 records noch schnell genug ist?"
        );
        assert_eq!(
            select(
                &turns(&[("user", "kannst du das bitte noch exportieren?")]),
                None
            )
            .directions
            .len(),
            0
        );
        assert_eq!(
            select(&turns(&[("user", "und jetzt?")]), None)
                .directions
                .len(),
            0
        );
        // an idea phrased as a question is an idea, once
        let d = select(
            &turns(&[("user", "what if we cache the vectors on disk?")]),
            None,
        )
        .directions;
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].kind, "idea");
    }

    #[test]
    fn overlap_without_vectors() {
        let a = "let us try HDBSCAN for folder clustering";
        let b = "hdbscan works great, folders look right now";
        assert!(overlap(a, b) >= LEXICAL_MIN, "{}", overlap(a, b));
        assert!(overlap(a, "the invoice for march is paid") < LEXICAL_MIN);
        assert!(overlap("", b).abs() < f32::EPSILON);
    }
}

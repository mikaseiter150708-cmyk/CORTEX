//! The two lexicon scores the rules R6 and R7 need (05 §8.2 explicit signals, §8.4 positive signals).
//!
//! Only the lexicon part: the explicit correction signals with their weights, combined by noisy-OR, and
//! the praise signals the same way. The history signals of §8.3, the dampers of §8.5 that need the
//! conversation, and correction moments belong to the lessons step. The one damper applied here is the
//! one that needs nothing but the text: what stands in a code fence, inline code, a block quote or
//! quotation marks is not the user speaking.
//!
//! Matching runs on the normalised text of §8.2: NFKC, lower case, punctuation kept.

use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization as _;

/// One lexicon signal: its name in `lesson_signals.signal`, its weight, its pattern.
struct Signal {
    name: &'static str,
    weight: f64,
    pattern: &'static str,
    /// Short negations count only at the start of a sentence (position rule of §8.2).
    sentence_start: bool,
}

const fn sig(name: &'static str, weight: f64, pattern: &'static str) -> Signal {
    Signal {
        name,
        weight,
        pattern,
        sentence_start: false,
    }
}

/// §8.2, German (with Swiss German) and English in one pattern per signal. `caps_shout` and `interrupt`
/// are not patterns on the normalised text and are handled in [`correction_signals`].
const CORRECTION: [Signal; 6] = [
    Signal {
        name: "neg_short",
        weight: 0.45,
        // word boundary and no hyphen after: "no-code", "Nein-Stimmen" never count
        pattern: r"^(?:nein|nei|nee|falsch|stopp?|halt|no|nope|wrong|stop)\b(?:[^-]|$)",
        sentence_start: true,
    },
    sig(
        "neg_phrase",
        0.55,
        r"das ist falsch|das isch falsch|nicht so\b|nöd so\b|\bso nicht\b|das stimmt nicht|\bdu hast\b.{0,60}\bfalsch\b|das ist nicht, was ich|nicht das, was ich wollte|that['’]s wrong|not like that|that['’]s not what i\b|you got it wrong|this is incorrect|not what i asked",
    ),
    sig(
        "never_again",
        0.75,
        r"mach das nie wieder|\bnie wieder\b|hör auf (?:damit|zu)\b|\bhör uf\b|\blass das\b|das will ich nicht mehr|ab jetzt nie\b|auf keinen fall|never do that again|\bnever again\b|\bstop doing\b|\bdon['’]t ever\b|\bdon['’]t do that\b|\bquit doing\b",
    ),
    sig(
        "reminder",
        0.6,
        r"\bich habe (?:doch )?gesagt|\bich ha gseit|\bwie gesagt\b|wie schon gesagt|\bhab ich (?:dir )?(?:doch |schon (?:mal )?)?gesagt|zum (?:zweiten|dritten|x-ten) mal|\bschon wieder\b|\bi told you\b|\bi said\b|\bas i said\b|\blike i said\b|\bagain\?!|for the (?:second|third|nth) time",
    ),
    sig(
        "frustration",
        0.5,
        r"\bwtf\b|\bverdammt\b|\bscheisse\b|\bernsthaft\?|bist du blöd|was soll das|\?\?+|!!+|\bseriously\?|\bcome on\b|what the hell|are you kidding",
    ),
    sig(
        "delete_undo",
        0.55,
        r"\blösch das\b|\blösche das\b|\bmach (?:das )?rückgängig|\bweg damit\b|\bzurücksetzen\b|wieder wie vorher|\bdelete (?:that|this|it)\b|\bundo\b|\brevert\b|\broll back\b|\bput it back\b",
    ),
];

/// §8.4.
const PRAISE: [Signal; 3] = [
    sig(
        "praise_strong",
        0.6,
        r"\bperfekt\b|\bgenau so\b|\bgenau das\b|ja so bleiben|\bso lassen\b|\bmega\b|\bsuper so\b|\bexakt\b|\bhammer\b|das isch perfekt|\bperfect\b|\bexactly\b|exactly like that|keep it like this|\blove it\b|\bnailed it\b|\bspot on\b",
    ),
    sig(
        "praise_keep",
        0.7,
        r"mach das immer so|so will ich das ab jetzt|das ist der massstab|\bmerk dir das\b|always do it like this|this is how i want it from now on|\bremember this\b|\bkeep doing this\b",
    ),
    sig(
        "praise_weak",
        0.2,
        r"\bgut\b|\bdanke\b|\bok cool\b|\bpasst\b|\bgood\b|\bthanks\b|\bnice\b|\bok\b",
    ),
];

struct Compiled {
    name: &'static str,
    weight: f64,
    re: Regex,
    sentence_start: bool,
}

fn compile(list: &[Signal]) -> Vec<Compiled> {
    list.iter()
        .filter_map(|s| {
            Regex::new(s.pattern).ok().map(|re| Compiled {
                name: s.name,
                weight: s.weight,
                re,
                sentence_start: s.sentence_start,
            })
        })
        .collect()
}

static CORRECTION_RE: LazyLock<Vec<Compiled>> = LazyLock::new(|| compile(&CORRECTION));
static PRAISE_RE: LazyLock<Vec<Compiled>> = LazyLock::new(|| compile(&PRAISE));
/// Fenced code, inline code and text in quotation marks: not the user's own words (§8.5 "Zitat/Code").
static QUOTED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r#"(?s)```.*?(?:```|$)|`[^`\n]*`|"[^"\n]+"|“[^”\n]+”|„[^“”\n]+[“”]|«[^»\n]+»|(?:^|\s)'(?:[^'\n]|'[A-Za-z])+'(?:\s|[.,;:!?]|$)|(?:^|\s)‘[^’\n]+’"#).ok()
});

/// Weight of `caps_shout` (§8.2): at least 8 letters and 60 % of them upper case.
const CAPS_SHOUT: f64 = 0.3;
/// Weight of `interrupt` (§8.2): the marker a client writes when the person stops a request.
const INTERRUPT: f64 = 0.4;
const INTERRUPT_MARKERS: [&str; 2] = [
    "[Request interrupted by user]",
    "[Request interrupted by user for tool use]",
];

/// The text without what the user quotes or pastes as code, block-quote lines dropped.
fn own_words(text: &str) -> String {
    let no_quotes = match QUOTED.as_ref() {
        Some(re) => re.replace_all(text, " ").into_owned(),
        None => text.to_string(),
    };
    no_quotes
        .lines()
        .filter(|l| !l.trim_start().starts_with('>'))
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalise(text: &str) -> String {
    text.nfkc().collect::<String>().to_lowercase()
}

/// The sentences of a normalised text, trimmed: cut after `.`, `!`, `?` and at line breaks.
fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev_end = false;
    for (i, c) in text.char_indices() {
        if c == '\n' || (prev_end && c.is_whitespace()) {
            out.push(text[start..i].trim());
            start = i;
        }
        prev_end = matches!(c, '.' | '!' | '?');
    }
    out.push(text[start..].trim());
    out.retain(|s| !s.is_empty());
    out
}

fn matched(list: &[Compiled], norm: &str) -> Vec<(&'static str, f64)> {
    let sents = sentences(norm);
    list.iter()
        .filter(|s| {
            if s.sentence_start {
                sents.iter().any(|x| s.re.is_match(x))
            } else {
                s.re.is_match(norm)
            }
        })
        .map(|s| (s.name, s.weight))
        .collect()
}

fn caps_shout(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let upper = text.chars().filter(|c| c.is_uppercase()).count();
    letters >= 8 && upper * 10 >= letters * 6
}

/// `1 − Π (1 − w)`: different signals add up, the same signal counts once.
fn noisy_or(found: &[(&'static str, f64)]) -> f64 {
    1.0 - found.iter().fold(1.0, |p, (_, w)| p * (1.0 - w))
}

/// The explicit correction signals of §8.2 found in a user's text: `(signal, weight)`, each once.
#[must_use]
pub fn correction_signals(text: &str) -> Vec<(&'static str, f64)> {
    let own = own_words(text);
    let mut found = matched(&CORRECTION_RE, &normalise(&own));
    if caps_shout(&own) {
        found.push(("caps_shout", CAPS_SHOUT));
    }
    if INTERRUPT_MARKERS.iter().any(|m| text.contains(m)) {
        found.push(("interrupt", INTERRUPT));
    }
    found
}

/// `s_explicit` of §8.2 for a user's text, 0 … 1.
#[must_use]
pub fn correction_score(text: &str) -> f64 {
    noisy_or(&correction_signals(text))
}

/// The positive signals of §8.4 found in a user's text: `(signal, weight)`, each once.
#[must_use]
pub fn praise_signals(text: &str) -> Vec<(&'static str, f64)> {
    matched(&PRAISE_RE, &normalise(&own_words(text)))
}

/// The praise score of §8.4 for a user's text, 0 … 1.
#[must_use]
pub fn praise_score(text: &str) -> f64 {
    noisy_or(&praise_signals(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn every_pattern_compiles() {
        assert_eq!(CORRECTION_RE.len(), CORRECTION.len());
        assert_eq!(PRAISE_RE.len(), PRAISE.len());
        assert!(QUOTED.is_some());
    }

    #[test]
    fn weights_are_combined_by_noisy_or() {
        // neg_short 0.45 + neg_phrase 0.55
        assert!(close(correction_score("nein, nicht so"), 1.0 - 0.55 * 0.45));
        // G1: neg_short + reminder
        let g1 =
            "STOPP. frag IMMER bevor du einen langen render startest. hab ich schon mal gesagt";
        let names: Vec<_> = correction_signals(g1).iter().map(|s| s.0).collect();
        assert_eq!(names, ["neg_short", "reminder"]);
        assert!(close(correction_score(g1), 1.0 - 0.55 * 0.4));
        // the same signal twice counts once
        assert!(close(correction_score("wtf. wtf!!"), 0.5));
        assert!(close(correction_score("mach das nie wieder"), 0.75));
        assert!(close(
            correction_score("that's wrong, undo it"),
            1.0 - 0.45 * 0.45
        ));
        assert!(close(correction_score("I told you to use pnpm"), 0.6));
        assert!(close(correction_score("lösch das"), 0.55));
        assert!(close(correction_score("Looks fine, carry on."), 0.0));
    }

    #[test]
    fn short_negations_count_only_at_the_start_of_a_sentence() {
        assert!(close(correction_score("nein"), 0.45));
        assert!(close(correction_score("No. Use the other file."), 0.45));
        assert!(close(
            correction_score("Ok. Stop, that is the old branch."),
            0.45
        ));
        // mid-sentence, compound words and hyphens never count
        assert!(close(correction_score("there is no way to know"), 0.0));
        assert!(close(correction_score("no-code tools are fine"), 0.0));
        assert!(close(
            correction_score("Nein-Stimmen zählen wir später"),
            0.0
        ));
        assert!(close(correction_score("nobody knows"), 0.0));
        assert!(close(correction_score("haltbar bis morgen"), 0.0));
    }

    #[test]
    fn shouting_and_the_interrupt_marker() {
        assert!(close(correction_score("NICHT DIE GANZE DATEI"), 0.3));
        assert!(close(correction_score("OK"), 0.0), "fewer than 8 letters");
        assert!(close(
            correction_score("[Request interrupted by user]"),
            0.4
        ));
        assert!(close(
            correction_score("[Request interrupted by user for tool use]\nstop"),
            1.0 - 0.6 * 0.55
        ));
    }

    #[test]
    fn quoted_words_and_code_are_not_the_user_speaking() {
        // G11: the client is quoted
        assert!(close(
            correction_score(
                "the client said 'no, that's wrong, the logo must be blue'. can you update it?"
            ),
            0.0
        ));
        assert!(close(
            correction_score("> nein, nicht so\nwas meinte er damit"),
            0.0
        ));
        assert!(close(
            correction_score("the log says `wtf` and then\n```\nrevert undo\n```"),
            0.0
        ));
        // after a quote of the assistant's answer the negation counts
        assert!(close(
            correction_score("> I started the render\nnein"),
            0.45
        ));
        // an apostrophe inside a word is not a quotation mark
        assert!(close(correction_score("that's wrong"), 0.55));
    }

    #[test]
    fn praise_scores() {
        assert!(close(praise_score("perfekt"), 0.6));
        assert!(close(praise_score("ok"), 0.2));
        assert!(close(praise_score("danke, passt"), 0.2), "one signal, once");
        assert!(close(
            praise_score("genau so. so will ich das ab jetzt bei allen kundenseiten"),
            1.0 - 0.4 * 0.3
        ));
        assert!(close(praise_score("perfect, thanks"), 1.0 - 0.4 * 0.8));
        assert!(close(praise_score("remember this"), 0.7));
        assert!(close(praise_score("und jetzt die zweite Seite"), 0.0));
    }
}

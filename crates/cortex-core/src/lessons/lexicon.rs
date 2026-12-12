//! The lexicon of 05 §8.2 (explicit correction signals) and §8.4 (praise), German with Swiss German
//! and English, matched on the normalised text of one user record.
//!
//! Rules that come with the lexicon:
//! - **Position rule.** A short negation (`nein`, `no`, `stop` …) counts only at the start of the
//!   message, of a sentence, or right after a quote — never inside a sentence, and never as the first
//!   part of a hyphenated word ("Nein-Stimmen", "no-code").
//! - **Quote / code.** A hit inside a code fence, inline code, a block quote or quotation marks is
//!   ignored (§8.5).
//! - **Once per signal.** The same signal found several times counts once; different signals are
//!   combined by noisy-OR.
//!
//! Where the plain phrase list would misfire on everyday sentences, a hit needs a little more (each is
//! named at its pattern): `nicht so` / `so nicht` / `not like that` / `lass das` count when the phrase
//! ends there ("nicht so!" — not "nicht so wichtig", "lass das so"); praise does not count when it is
//! negated ("not exactly") or stands in a question ("what exactly …?"); and exclamation marks or
//! capitals next to clear praise are emphasis, not frustration.

use super::text::Norm;
use super::Polarity;
use regex::Regex;
use std::sync::LazyLock;

/// One signal found in a record.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// Name of the signal (`neg_short`, `reminder`, `praise_keep`, …).
    pub signal: &'static str,
    /// Its weight.
    pub weight: f32,
    /// Correction or praise.
    pub polarity: Polarity,
    /// Where it stands: character range `[start, end)` of the normalised text.
    pub start: usize,
    /// See `start`.
    pub end: usize,
}

/// Weight of `neg_short`.
pub const W_NEG_SHORT: f32 = 0.45;
/// Weight of `caps_shout`.
pub const W_CAPS: f32 = 0.3;
/// Weight of `interrupt`.
pub const W_INTERRUPT: f32 = 0.4;
/// Letters a shout needs at least.
pub const CAPS_MIN_LETTERS: usize = 8;
/// Share of capitals a shout needs at least.
pub const CAPS_MIN_SHARE: f64 = 0.6;

/// Phrase signals of §8.2: name, weight, patterns.
const AVOID: &[(&str, f32, &[&str])] = &[
    (
        "neg_phrase",
        0.55,
        &[
            r"\bdas (?:ist|isch) falsch\b",
            // counts when the phrase ends there: "nicht so!", not "nicht so wichtig"
            r"\b(?:nicht|nöd) so\b\s*(?:[.,!?;:)\n]|$)",
            r"\bso nicht\b\s*(?:[.,!?;:)\n]|$)",
            r"\bdas stimmt nicht\b",
            r"\bdu hast\b[^.!?\n]{0,80}?\bfalsch\b",
            r"\bdas ist nicht,? was ich\b",
            r"\bnicht das,? was ich wollte\b",
            r"\bthat'?s wrong\b",
            r"\bnot like that\b\s*(?:[.,!?;:)\n]|$)",
            r"\bthat'?s not what i\b",
            r"\byou got it wrong\b",
            r"\bthis is incorrect\b",
            r"\bnot what i asked\b",
        ],
    ),
    (
        "never_again",
        0.75,
        &[
            r"\bmach das nie wieder\b",
            r"\bnie wieder\b",
            r"\bhör auf (?:damit|zu)\b",
            r"\bhör uf\b",
            // "lass das." / "lass das sein" — not "lass das so"
            r"\blass das\b(?:\s*(?:[.,!?;:)\n]|$)| sein\b| bleiben\b)",
            r"\bdas will ich nicht mehr\b",
            r"\bab jetzt nie\b",
            r"\bauf keinen fall\b",
            r"\bnever do that again\b",
            r"\bnever again\b",
            r"\bstop doing\b",
            r"\bdon'?t ever\b",
            r"\bdon'?t do that\b",
            r"\bquit doing\b",
        ],
    ),
    (
        "reminder",
        0.6,
        &[
            // "ich habe (doch )?gesagt", with the small words people put in between
            // ("ich hab das schon mal gesagt", the wording of example A in §8.11)
            r"\bich habe? (?:(?:das|es|dir|euch|doch|schon|mal|ja|bereits) ){0,4}gesagt\b",
            r"\bich ha (?:(?:das|es|dir|doch|scho|mal) ){0,3}gseit\b",
            r"\bwie (?:schon |bereits )?gesagt\b",
            r"\bhabe? ich (?:(?:das|es|dir|euch|doch|schon|mal|ja|bereits) ){0,4}gesagt\b",
            r"\bzum (?:zweiten|dritten|vierten|fünften|x-ten|wiederholten|\d+\.) mal\b",
            r"\bschon wieder\b",
            r"\bi told you\b",
            r"\bi said\b",
            r"\bas i said\b",
            r"\blike i said\b",
            r"\bagain\?!",
            r"\bfor the (?:second|third|fourth|fifth|nth|\d+(?:st|nd|rd|th)) time\b",
        ],
    ),
    (
        "frustration",
        0.5,
        &[
            r"\bwtf\b",
            r"\bverdammt\b",
            r"\bscheisse\b",
            r"\bscheiße\b",
            r"\bernsthaft\?",
            r"\bbist du blöd\b",
            r"\bwas soll das\b",
            r"\bseriously\?",
            r"\bcome on\b",
            r"\bwhat the hell\b",
            r"\bare you kidding\b",
        ],
    ),
    (
        "delete_undo",
        0.55,
        &[
            r"\blösche? das\b",
            r"\bmach (?:das )?rückgängig\b",
            r"\bweg damit\b",
            r"\bzurücksetzen\b",
            r"\bwieder wie vorher\b",
            r"\bdelete (?:that|this|it)\b",
            r"\bundo\b",
            r"\brevert\b",
            r"\broll back\b",
            r"\bput it back\b",
        ],
    ),
    (
        "interrupt",
        W_INTERRUPT,
        &[r"\[request interrupted by user(?: for tool use)?\]"],
    ),
];

/// `??`, `!!`: frustration by punctuation alone (same signal, same weight as the words).
const FRUSTRATION_MARKS: &str = r"\?\?+|!!+";

/// Short negations of §8.2, matched at a segment start only.
const NEG_SHORT: &str = r"^(?:nein|nei|nee|falsch|stopp?|halt|no|nope|wrong|stop)\b";

/// Praise of §8.4.
const KEEP: &[(&str, f32, &[&str])] = &[
    (
        "praise_keep",
        0.7,
        &[
            r"\bmach das immer so\b",
            r"\bso will ich das ab jetzt\b",
            r"\bdas ist der ma(?:ss|ß)stab\b",
            r"\bmerk dir das\b",
            r"\balways do it like this\b",
            r"\bthis is how i want it from now on\b",
            r"\bremember this\b",
            r"\bkeep doing this\b",
        ],
    ),
    (
        "praise_strong",
        0.6,
        &[
            r"\bperfekt\b",
            r"\bgenau so\b",
            r"\bgenau das\b",
            r"\bja so bleiben\b",
            r"\bso lassen\b",
            r"\bmega\b",
            r"\bsuper so\b",
            r"\bexakt\b",
            r"\bhammer\b",
            r"\bdas isch perfekt\b",
            r"\bperfect\b",
            r"\bexactly\b",
            r"\bexactly like that\b",
            r"\bkeep it like this\b",
            r"\blove it\b",
            r"\bnailed it\b",
            r"\bspot on\b",
        ],
    ),
    (
        "praise_weak",
        0.2,
        &[
            r"\bgut\b",
            r"\bdanke\b",
            r"\bok cool\b",
            r"\bpasst\b",
            r"\bgood\b",
            r"\bthanks\b",
            r"\bnice\b",
            r"\bok\b",
        ],
    ),
];

/// Self-correction (§8.5): the person corrects their own words.
const SELF_CORRECTION: &str =
    r"\bich meinte\b|\bsorry,? mein fehler\b|\bi meant\b|\bmy bad\b|\btypo\b";

/// Someone else is quoted (§8.5).
const THIRD_PARTY: &str = r"\b(?:er|sie|der kunde|die kundin|mein chef|meine chefin) (?:sagt|sagte|meint|meinte|hat gesagt)\b|\b(?:he|she|the client|the customer|my boss) (?:said|says|told me)\b";

/// Words that turn praise into its opposite when they stand right before it.
const NEGATORS: &[&str] = &[
    "nicht", "not", "kein", "keine", "no", "never", "nie", "isnt", "wasnt", "aint", "isn't",
    "wasn't", "ain't", "nöd",
];

struct Compiled {
    avoid: Vec<(&'static str, f32, Regex)>,
    keep: Vec<(&'static str, f32, Regex)>,
    marks: Option<Regex>,
    neg_short: Option<Regex>,
    self_correction: Option<Regex>,
    third_party: Option<Regex>,
}

fn alternation(patterns: &[&str]) -> Option<Regex> {
    Regex::new(&format!("(?:{})", patterns.join("|"))).ok()
}

static LEXICON: LazyLock<Compiled> = LazyLock::new(|| {
    let table = |rows: &[(&'static str, f32, &[&str])]| {
        rows.iter()
            .filter_map(|(name, w, p)| alternation(p).map(|re| (*name, *w, re)))
            .collect()
    };
    Compiled {
        avoid: table(AVOID),
        keep: table(KEEP),
        marks: Regex::new(FRUSTRATION_MARKS).ok(),
        neg_short: Regex::new(NEG_SHORT).ok(),
        self_correction: Regex::new(SELF_CORRECTION).ok(),
        third_party: Regex::new(THIRD_PARTY).ok(),
    }
});

/// `1 − Π (1 − w)`: how independent signals add up (§8.2).
#[must_use]
pub fn noisy_or<I: IntoIterator<Item = f32>>(weights: I) -> f32 {
    1.0 - weights
        .into_iter()
        .fold(1.0f32, |p, w| p * (1.0 - w.clamp(0.0, 1.0)))
}

/// What the lexicon found in one text.
#[derive(Debug, Clone)]
pub struct Scan {
    /// The normalised text the hits refer to.
    pub norm: Norm,
    /// Signals that count: at most one hit per signal.
    pub hits: Vec<Hit>,
    /// Hits that did not count because they stand in code or a quote.
    pub ignored: usize,
}

impl Scan {
    /// The hits of one polarity.
    pub fn of(&self, polarity: Polarity) -> impl Iterator<Item = &Hit> {
        self.hits.iter().filter(move |h| h.polarity == polarity)
    }

    /// `s_explicit` of §8.2: noisy-OR over the correction signals.
    #[must_use]
    pub fn explicit(&self) -> f32 {
        noisy_or(self.of(Polarity::Avoid).map(|h| h.weight))
    }

    /// The same over the praise signals of §8.4.
    #[must_use]
    pub fn praise(&self) -> f32 {
        noisy_or(self.of(Polarity::KeepDoing).map(|h| h.weight))
    }

    /// Is this signal among the hits?
    #[must_use]
    pub fn has(&self, signal: &str) -> bool {
        self.hits.iter().any(|h| h.signal == signal)
    }

    /// The person corrects their own words ("sorry, I meant …").
    #[must_use]
    pub fn self_correction(&self) -> bool {
        LEXICON
            .self_correction
            .as_ref()
            .is_some_and(|re| self.unmasked(re).next().is_some())
    }

    /// Someone else's words are reported ("the client said …") before a signal of this polarity, in
    /// the same sentence — or anywhere before it when the reported words run on.
    #[must_use]
    pub fn third_party(&self, polarity: Polarity) -> bool {
        let Some(re) = LEXICON.third_party.as_ref() else {
            return false;
        };
        let Some((_, said_end)) = self.unmasked(re).next() else {
            return false;
        };
        self.of(polarity)
            .any(|h| h.signal != "caps_shout" && h.start >= said_end)
    }

    /// Unmasked matches of a pattern, as character ranges.
    fn unmasked<'a>(&'a self, re: &'a Regex) -> impl Iterator<Item = (usize, usize)> + 'a {
        re.find_iter(&self.norm.text)
            .map(|m| (self.norm.char_at(m.start()), self.norm.char_at(m.end())))
            .filter(|(a, b)| !self.norm.is_masked(*a, *b))
    }
}

fn caps_shout(original: &str, norm: &Norm) -> bool {
    let mask = norm.original_mask();
    let (mut letters, mut upper, mut in_caps_words) = (0usize, 0usize, 0usize);
    let (mut word_len, mut word_upper) = (0usize, 0usize);
    let close = |len: &mut usize, up: &mut usize, sum: &mut usize| {
        if *len >= 2 && *up == *len {
            *sum += *len;
        }
        *len = 0;
        *up = 0;
    };
    for (i, c) in original.chars().enumerate() {
        let counts = c.is_alphabetic() && !mask.get(i).copied().unwrap_or(false);
        if counts {
            letters += 1;
            word_len += 1;
            if c.is_uppercase() {
                upper += 1;
                word_upper += 1;
            }
        } else {
            close(&mut word_len, &mut word_upper, &mut in_caps_words);
        }
    }
    close(&mut word_len, &mut word_upper, &mut in_caps_words);
    #[allow(clippy::cast_precision_loss, reason = "letters of one message")]
    let whole = letters >= CAPS_MIN_LETTERS && upper as f64 >= CAPS_MIN_SHARE * letters as f64;
    whole || in_caps_words >= CAPS_MIN_LETTERS
}

fn negated(norm: &Norm, at: usize) -> bool {
    let from = norm.sentence_of(at).map_or(0, |(a, _)| a);
    let before = norm.slice(from, at);
    before
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .rev()
        .take(2)
        .any(|w| NEGATORS.contains(&w) || w.ends_with("n't"))
}

fn in_question(norm: &Norm, at: usize) -> bool {
    norm.sentence_of(at)
        .is_some_and(|(a, b)| norm.slice(a, b).ends_with('?'))
}

/// Every place where a phrase of the named signals stands in a text (all occurrences, quoted ones
/// too), as character ranges of the normalised text. The template lesson uses it to tell the words
/// that carry a rule from the words that only signal ("wtf", "hab ich schon mal gesagt").
#[must_use]
pub fn phrase_spans(norm: &Norm, signals: &[&str]) -> Vec<(usize, usize)> {
    let lex = &*LEXICON;
    let mut out = Vec::new();
    for (name, _, re) in lex.avoid.iter().chain(&lex.keep) {
        if signals.contains(name) {
            out.extend(
                re.find_iter(&norm.text)
                    .map(|m| (norm.char_at(m.start()), norm.char_at(m.end()))),
            );
        }
    }
    out
}

/// The short negation or curse a sentence starts with (plus the marks after it), as the number of
/// characters to skip — 0 when it starts with neither. Repeated ones are skipped together
/// ("nein, stopp. …").
#[must_use]
pub fn leading_negation(sentence: &str) -> usize {
    static LEAD: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"^(?:\s*(?:nein|nei|nee|falsch|stopp?|halt|no|nope|wrong|stop|wtf|verdammt|scheisse|scheiße)\b[\s,.!?:;\u{2013}\u{2014}]*)+",
        )
        .ok()
    });
    let Some(m) = LEAD.as_ref().and_then(|re| re.find(sentence)) else {
        return 0;
    };
    // "no-code" is a word, not a negation
    let glued = sentence[m.end()..].starts_with('-')
        && sentence[..m.end()]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
    if glued {
        0
    } else {
        sentence[..m.end()].chars().count()
    }
}

/// Run the lexicon over one text.
#[must_use]
pub fn scan(text: &str) -> Scan {
    let norm = Norm::new(text);
    let lex = &*LEXICON;
    let mut hits: Vec<Hit> = Vec::new();
    let mut ignored = 0;
    let first = |re: &Regex, ignored: &mut usize, keep: &dyn Fn(usize) -> bool| {
        let mut found = None;
        for m in re.find_iter(&norm.text) {
            let (a, b) = (norm.char_at(m.start()), norm.char_at(m.end()));
            if norm.is_masked(a, b) {
                *ignored += 1;
            } else if keep(a) && found.is_none() {
                found = Some((a, b));
            }
        }
        found
    };
    // praise first: clear praise turns exclamation marks and capitals into emphasis
    for (signal, weight, re) in &lex.keep {
        let ok = |at: usize| !negated(&norm, at) && !in_question(&norm, at);
        if let Some((start, end)) = first(re, &mut ignored, &ok) {
            hits.push(Hit {
                signal,
                weight: *weight,
                polarity: Polarity::KeepDoing,
                start,
                end,
            });
        }
    }
    let clear_praise = hits.iter().any(|h| h.signal != "praise_weak");
    let mut hard = false;
    for (signal, weight, re) in &lex.avoid {
        if let Some((start, end)) = first(re, &mut ignored, &|_| true) {
            hard = true;
            hits.push(Hit {
                signal,
                weight: *weight,
                polarity: Polarity::Avoid,
                start,
                end,
            });
        }
    }
    // short negations: only where a segment starts, and not as the head of a hyphenated word
    if let Some(re) = &lex.neg_short {
        for start in norm.segment_starts() {
            let rest = norm.slice(start, norm.len());
            let Some(m) = re.find(rest) else { continue };
            let end = start + rest[..m.end()].chars().count();
            if norm.slice(end, end + 1) == "-" {
                continue;
            }
            if norm.is_masked(start, end) {
                ignored += 1;
                continue;
            }
            hard = true;
            hits.push(Hit {
                signal: "neg_short",
                weight: W_NEG_SHORT,
                polarity: Polarity::Avoid,
                start,
                end,
            });
            break;
        }
    }
    let emphasis_only = clear_praise && !hard;
    if !emphasis_only {
        if !hits.iter().any(|h| h.signal == "frustration") {
            if let Some((start, end)) = lex
                .marks
                .as_ref()
                .and_then(|re| first(re, &mut ignored, &|_| true))
            {
                hits.push(Hit {
                    signal: "frustration",
                    weight: 0.5,
                    polarity: Polarity::Avoid,
                    start,
                    end,
                });
            }
        }
        if caps_shout(text, &norm) {
            hits.push(Hit {
                signal: "caps_shout",
                weight: W_CAPS,
                polarity: Polarity::Avoid,
                start: 0,
                end: norm.len(),
            });
        }
    }
    Scan {
        norm,
        hits,
        ignored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str, p: Polarity) -> Vec<&'static str> {
        let mut n: Vec<&str> = scan(text).of(p).map(|h| h.signal).collect();
        n.sort_unstable();
        n
    }

    fn avoid(text: &str) -> Vec<&'static str> {
        names(text, Polarity::Avoid)
    }

    fn keep(text: &str) -> Vec<&'static str> {
        names(text, Polarity::KeepDoing)
    }

    #[test]
    fn every_pattern_compiles() {
        let lex = &*LEXICON;
        assert_eq!(lex.avoid.len(), AVOID.len());
        assert_eq!(lex.keep.len(), KEEP.len());
        assert!(lex.marks.is_some() && lex.neg_short.is_some());
        assert!(lex.self_correction.is_some() && lex.third_party.is_some());
        // each pattern on its own, so a broken one is named
        for (name, _, patterns) in AVOID.iter().chain(KEEP) {
            for p in *patterns {
                assert!(Regex::new(p).is_ok(), "{name}: {p}");
            }
        }
    }

    #[test]
    fn weights_of_the_spec_table() {
        let w = |name: &str| {
            AVOID
                .iter()
                .chain(KEEP)
                .find(|r| r.0 == name)
                .map(|r| r.1)
                .unwrap()
        };
        assert_eq!(
            [
                W_NEG_SHORT,
                w("neg_phrase"),
                w("never_again"),
                w("reminder"),
                w("frustration"),
                W_CAPS,
                w("delete_undo"),
                w("interrupt")
            ],
            [0.45, 0.55, 0.75, 0.6, 0.5, 0.3, 0.55, 0.4]
        );
        assert_eq!(
            [w("praise_strong"), w("praise_keep"), w("praise_weak")],
            [0.6, 0.7, 0.2]
        );
    }

    #[test]
    fn short_negations_count_only_where_a_sentence_starts() {
        for t in [
            "nein",
            "Nein, so nicht",
            "nei",
            "nee, anders",
            "Falsch.",
            "STOPP",
            "stop",
            "Halt, warte",
            "No, use pnpm",
            "nope",
            "Wrong. It is 400.",
            "ok. nein, lieber blau",
        ] {
            assert!(avoid(t).contains(&"neg_short"), "{t}");
        }
        // test case 26: never inside a hyphenated word, never in the middle of a sentence
        for t in [
            "Nein-Stimmen zählen wir morgen",
            "no-code tools are fine",
            "die Nein-Stimmen",
            "there is no way around it",
            "ich sage nein dazu",
            "nonsense",
            "notes for tomorrow",
            "haltbar bis morgen",
        ] {
            assert!(!avoid(t).contains(&"neg_short"), "{t}");
        }
        // after a quote of the assistant's answer
        assert!(avoid("\"Ich nehme npm\" nein, nimm pnpm").contains(&"neg_short"));
        assert!(avoid("> Ich nehme npm\nnein, nimm pnpm").contains(&"neg_short"));
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one row per phrase of the spec tables"
    )]
    fn phrases_of_both_languages() {
        let table: &[(&str, &str)] = &[
            ("das ist falsch", "neg_phrase"),
            ("das isch falsch", "neg_phrase"),
            ("nicht so!", "neg_phrase"),
            ("nöd so", "neg_phrase"),
            ("so nicht.", "neg_phrase"),
            ("das stimmt nicht", "neg_phrase"),
            ("du hast die farbe falsch gesetzt", "neg_phrase"),
            ("das ist nicht, was ich wollte", "neg_phrase"),
            ("nicht das, was ich wollte", "neg_phrase"),
            ("that's wrong", "neg_phrase"),
            ("thats wrong", "neg_phrase"),
            ("that\u{2019}s wrong", "neg_phrase"),
            ("not like that", "neg_phrase"),
            ("that's not what I meant", "neg_phrase"),
            ("you got it wrong", "neg_phrase"),
            ("this is incorrect", "neg_phrase"),
            ("not what I asked", "neg_phrase"),
            ("mach das nie wieder", "never_again"),
            ("nie wieder ohne fragen", "never_again"),
            ("hör auf damit", "never_again"),
            ("hör auf zu raten", "never_again"),
            ("hör uf", "never_again"),
            ("lass das.", "never_again"),
            ("lass das sein", "never_again"),
            ("das will ich nicht mehr", "never_again"),
            ("ab jetzt nie mehr force push", "never_again"),
            ("auf keinen fall", "never_again"),
            ("never do that again", "never_again"),
            ("never again", "never_again"),
            ("stop doing that", "never_again"),
            ("don't ever push to main", "never_again"),
            ("dont do that", "never_again"),
            ("quit doing this", "never_again"),
            ("ich habe gesagt, kein npm", "reminder"),
            ("ich habe doch gesagt", "reminder"),
            ("ich hab das schon mal gesagt", "reminder"),
            ("ich ha gseit", "reminder"),
            ("wie gesagt", "reminder"),
            ("wie schon gesagt", "reminder"),
            ("hab ich dir doch gesagt", "reminder"),
            ("hab ich schon mal gesagt", "reminder"),
            ("zum dritten mal", "reminder"),
            ("schon wieder", "reminder"),
            ("I told you", "reminder"),
            ("I said no tabs", "reminder"),
            ("as I said", "reminder"),
            ("like I said", "reminder"),
            ("again?!", "reminder"),
            ("for the third time", "reminder"),
            ("wtf", "frustration"),
            ("verdammt", "frustration"),
            ("scheisse", "frustration"),
            ("Scheiße", "frustration"),
            ("ernsthaft?", "frustration"),
            ("bist du blöd", "frustration"),
            ("was soll das", "frustration"),
            ("warum??", "frustration"),
            ("nicht schon!!", "frustration"),
            ("seriously?", "frustration"),
            ("come on", "frustration"),
            ("what the hell", "frustration"),
            ("are you kidding", "frustration"),
            ("lösch das", "delete_undo"),
            ("lösche das wieder", "delete_undo"),
            ("mach das rückgängig", "delete_undo"),
            ("mach rückgängig", "delete_undo"),
            ("weg damit", "delete_undo"),
            ("bitte zurücksetzen", "delete_undo"),
            ("wieder wie vorher", "delete_undo"),
            ("delete that", "delete_undo"),
            ("undo", "delete_undo"),
            ("revert the change", "delete_undo"),
            ("roll back", "delete_undo"),
            ("put it back", "delete_undo"),
        ];
        for (text, signal) in table {
            assert!(
                avoid(text).contains(signal),
                "{text} -> {signal}: {:?}",
                avoid(text)
            );
        }
        let praise: &[(&str, &str)] = &[
            ("perfekt", "praise_strong"),
            ("genau so", "praise_strong"),
            ("genau das", "praise_strong"),
            ("ja so bleiben", "praise_strong"),
            ("so lassen", "praise_strong"),
            ("mega", "praise_strong"),
            ("super so", "praise_strong"),
            ("exakt", "praise_strong"),
            ("hammer", "praise_strong"),
            ("das isch perfekt", "praise_strong"),
            ("perfect", "praise_strong"),
            ("exactly", "praise_strong"),
            ("exactly like that", "praise_strong"),
            ("keep it like this", "praise_strong"),
            ("love it", "praise_strong"),
            ("nailed it", "praise_strong"),
            ("spot on", "praise_strong"),
            ("mach das immer so", "praise_keep"),
            ("so will ich das ab jetzt", "praise_keep"),
            ("das ist der Massstab", "praise_keep"),
            ("das ist der Maßstab", "praise_keep"),
            ("merk dir das", "praise_keep"),
            ("always do it like this", "praise_keep"),
            ("this is how I want it from now on", "praise_keep"),
            ("remember this", "praise_keep"),
            ("keep doing this", "praise_keep"),
            ("gut", "praise_weak"),
            ("danke", "praise_weak"),
            ("ok cool", "praise_weak"),
            ("passt", "praise_weak"),
            ("good", "praise_weak"),
            ("thanks", "praise_weak"),
            ("nice", "praise_weak"),
            ("ok", "praise_weak"),
        ];
        for (text, signal) in praise {
            assert!(
                keep(text).contains(signal),
                "{text} -> {signal}: {:?}",
                keep(text)
            );
        }
    }

    #[test]
    fn everyday_sentences_do_not_fire() {
        assert!(
            avoid("das ist nicht so wichtig").is_empty(),
            "nothing is expected here"
        );
        assert!(
            avoid("lass das so, sieht gut aus").is_empty(),
            "nothing is expected here"
        );
        assert!(
            avoid("kannst du die notizen zusammenfassen?").is_empty(),
            "nothing is expected here"
        );
        assert!(
            avoid("the staging database migration is ready").is_empty(),
            "nothing is expected here"
        );
        // negated praise and praise words in a question are not praise
        assert!(
            keep("that's not exactly what I need").is_empty(),
            "nothing is expected here"
        );
        assert!(
            keep("what exactly does this flag do?").is_empty(),
            "nothing is expected here"
        );
        assert!(keep("nicht perfekt").is_empty(), "nothing is expected here");
        assert_eq!(keep("perfekt, genau so"), ["praise_strong"]);
    }

    #[test]
    fn hits_in_quotes_and_code_are_ignored() {
        let s = scan("the client said \u{2018}no, that\u{2019}s wrong, the logo must be blue\u{2019}. can you update it?");
        assert!(s.of(Polarity::Avoid).next().is_none(), "{:?}", s.hits);
        assert!(s.ignored >= 1);
        assert!(s.explicit().abs() < f32::EPSILON);
        let s = scan("run `git revert` and then\n```\nundo\nnever again\n```\nplease");
        assert!(s.of(Polarity::Avoid).next().is_none(), "{:?}", s.hits);
        assert!(
            avoid("> das ist falsch\nwas meinst du dazu").is_empty(),
            "nothing is expected here"
        );
        assert!(
            keep("er schrieb \"perfekt\" in die mail").is_empty(),
            "nothing is expected here"
        );
    }

    #[test]
    fn interrupt_marker_of_claude_code() {
        // test case 27
        assert_eq!(avoid("[Request interrupted by user]"), ["interrupt"]);
        assert_eq!(
            avoid("[Request interrupted by user for tool use]"),
            ["interrupt"]
        );
        assert!((scan("[Request interrupted by user]").explicit() - 0.4).abs() < 1e-6);
    }

    #[test]
    fn shouting_needs_eight_letters_in_capitals() {
        assert!(avoid("DAS IST DOCH KLAR").contains(&"caps_shout"));
        assert!(avoid("STOPP. frag IMMER zuerst").contains(&"caps_shout"));
        assert!(!avoid("STOPP").contains(&"caps_shout"), "five letters");
        assert!(!avoid("Bitte die Datei README öffnen").contains(&"caps_shout"));
        assert!(!avoid("ok").contains(&"caps_shout"));
        // capitals inside code do not count
        assert!(!avoid("setze `MAX_RETRIES` und `TIMEOUT_MS`").contains(&"caps_shout"));
    }

    #[test]
    fn noisy_or_combines_different_signals_once() {
        // 05 §8.11 example A: neg_short 0.45, caps_shout 0.3, reminder 0.6 -> 0.846 (test case 25)
        let s = scan(
            "STOPP. frag bitte IMMER bevor du einen langen render startest, das blockiert mir den mac. \
             ich hab das schon mal gesagt",
        );
        let mut n: Vec<&str> = s.of(Polarity::Avoid).map(|h| h.signal).collect();
        n.sort_unstable();
        assert_eq!(n, ["caps_shout", "neg_short", "reminder"]);
        assert!((s.explicit() - 0.846).abs() < 0.001, "{}", s.explicit());
        // the same signal twice counts once
        let s = scan("nie wieder. NIE WIEDER! mach das nie wieder");
        assert_eq!(
            s.of(Polarity::Avoid)
                .filter(|h| h.signal == "never_again")
                .count(),
            1
        );
        // example D: praise_strong 0.6 + praise_keep 0.7 -> 0.88
        let s = scan("genau so. so will ich das ab jetzt bei allen kundenseiten");
        assert!((s.praise() - 0.88).abs() < 0.001, "{}", s.praise());
        assert!(s.explicit().abs() < f32::EPSILON);
        assert!((noisy_or([0.5, 0.5]) - 0.75).abs() < 1e-6);
        assert!(noisy_or([]).abs() < f32::EPSILON);
    }

    #[test]
    fn praise_with_exclamation_marks_is_not_frustration() {
        let s = scan("PERFEKT!! genau so");
        assert!(s.of(Polarity::Avoid).next().is_none(), "{:?}", s.hits);
        assert!(s.praise() >= 0.6);
        // a real complaint next to the word stays a complaint
        let s = scan("nein!! das ist nicht perfekt");
        assert!(s.has("neg_short") && s.has("frustration"));
        assert!(s.of(Polarity::KeepDoing).next().is_none());
    }

    #[test]
    fn leading_negations_and_curses_are_measured() {
        assert_eq!(leading_negation("nein, frag bitte immer"), 6);
        assert_eq!(leading_negation("stopp. nein! frag zuerst"), 13);
        assert_eq!(leading_negation("wtf, nein. so nicht"), 11);
        assert_eq!(leading_negation("frag zuerst"), 0);
        assert_eq!(leading_negation("no-code tools"), 0);
        assert_eq!(leading_negation("nein - frag zuerst"), 5);
        assert_eq!(leading_negation("notes first"), 0);
        let n = Norm::new("wtf. das hab ich schon mal gesagt, wie gesagt");
        let spans = phrase_spans(&n, &["reminder", "frustration"]);
        assert_eq!(spans.len(), 3, "{spans:?}");
    }

    #[test]
    fn dampers_that_need_only_the_text() {
        assert!(scan("sorry, I meant thursday").self_correction());
        assert!(scan("ich meinte den anderen ordner").self_correction());
        assert!(scan("my bad, typo").self_correction());
        assert!(!scan("no, I mean it").self_correction());
        assert!(scan("mein chef sagt das ist falsch").third_party(Polarity::Avoid));
        assert!(scan("he said never again").third_party(Polarity::Avoid));
        assert!(!scan("das ist falsch, der kunde sagt nichts dazu").third_party(Polarity::Avoid));
        assert!(!scan("das ist falsch").third_party(Polarity::Avoid));
    }
}

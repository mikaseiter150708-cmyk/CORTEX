//! Content phrases: the rules that pick what a rules-made card or quiz question may ask about
//! (D-090, phase-8 critic round 2 G2, L6, S1).
//!
//! A card made without a model asks about one *content phrase* of a sentence: a number with its
//! unit ("148 MB", "90 days"), a named thing ("SQLite", "Tauri 2"), or a noun phrase that follows
//! a determiner ("the change log", "a conflict copy"). Stop words, verbs, adverbs and fragments
//! ("between", "read", "Nothing", "Since the replay") are never an answer, an option or a subject.
//! The question is the source sentence itself with the phrase taken out, so it reads as a full
//! sentence; a definition card ("What is the relay?") is only made from "X is a/the Y". When the
//! rules find nothing good in a passage they make nothing: without a model an empty result beats
//! junk. Learn proposals, the Notebooks "Cards" tile, and the Notebooks and Studio quizzes all use
//! these rules.

use serde::Serialize;
use std::collections::HashSet;

/// What a phrase is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A number with its unit: "148 MB", "two minutes".
    Number,
    /// A named thing: "SQLite", "Tauri 2", "Ben".
    Named,
    /// A noun phrase after a determiner: "the change log" → "change log".
    Noun,
}

/// A content phrase of a sentence (byte offsets into the sentence).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phrase {
    /// Start, bytes.
    pub start: usize,
    /// End, bytes (exclusive).
    pub end: usize,
    /// The words, verbatim.
    pub text: String,
    /// What it is.
    pub kind: Kind,
    /// For a number: its unit, lower case and without a plural "s" ("minute", "mb").
    pub unit: Option<String>,
}

#[derive(Debug, Clone)]
struct Tok {
    a: usize,
    b: usize,
    w: String,
    l: String,
}

fn tokens(s: &str) -> Vec<Tok> {
    let cs: Vec<(usize, char)> = s.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if !cs[i].1.is_alphanumeric() {
            i += 1;
            continue;
        }
        let a = cs[i].0;
        let mut j = i + 1;
        while j < cs.len() {
            let c = cs[j].1;
            let next_alnum = cs.get(j + 1).is_some_and(|n| n.1.is_alphanumeric());
            let prev_digit = cs[j - 1].1.is_ascii_digit();
            let next_digit = cs.get(j + 1).is_some_and(|n| n.1.is_ascii_digit());
            if c.is_alphanumeric()
                || (matches!(c, '-' | '\'' | '\u{2019}' | '_') && next_alnum)
                || (matches!(c, '.' | ',') && prev_digit && next_digit)
                || (matches!(c, '+' | '#') && !next_alnum)
            {
                j += 1;
            } else {
                break;
            }
        }
        let b = cs.get(j).map_or(s.len(), |c| c.0);
        let w = s[a..b].to_string();
        out.push(Tok {
            a,
            b,
            l: w.to_lowercase(),
            w,
        });
        i = j;
    }
    out
}

/// Only white space between two tokens (no comma, colon, bracket …).
fn joined(s: &str, x: &Tok, y: &Tok) -> bool {
    s[x.b..y.a].chars().all(char::is_whitespace) && !s[x.b..y.a].is_empty()
}

const DETERMINERS: &[&str] = &[
    // not "that": mostly it opens a clause ("the engine that comes with …")
    "the", "a", "an", "this", "these", "those", "each", "every", "its", "their", "our", "his",
    "her", "your", "my", "any", "another", "no",
];

const NUMBER_WORDS: &[&str] = &[
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
    "thousand",
    "million",
    "billion",
];

/// Closed-class words: never part of a content phrase.
const FUNCTION: &[&str] = &[
    // prepositions
    "about",
    "above",
    "across",
    "after",
    "against",
    "along",
    "among",
    "around",
    "as",
    "at",
    "before",
    "behind",
    "below",
    "beneath",
    "beside",
    "besides",
    "between",
    "beyond",
    "by",
    "down",
    "during",
    "except",
    "for",
    "from",
    "in",
    "inside",
    "into",
    "like",
    "near",
    "of",
    "off",
    "on",
    "onto",
    "out",
    "outside",
    "over",
    "past",
    "per",
    "since",
    "through",
    "throughout",
    "till",
    "to",
    "toward",
    "towards",
    "under",
    "until",
    "up",
    "upon",
    "via",
    "with",
    "within",
    "without",
    "versus",
    "vs",
    // conjunctions and subordinators
    "and",
    "or",
    "but",
    "nor",
    "so",
    "yet",
    "because",
    "although",
    "though",
    "while",
    "whereas",
    "if",
    "unless",
    "when",
    "whenever",
    "where",
    "wherever",
    "whether",
    "than",
    "then",
    "once",
    "that",
    "which",
    "who",
    "whom",
    "whose",
    "what",
    "how",
    "why",
    "however",
    "therefore",
    "otherwise",
    "instead",
    // pronouns
    "i",
    "me",
    "you",
    "he",
    "she",
    "it",
    "we",
    "they",
    "him",
    "her",
    "us",
    "them",
    "myself",
    "yourself",
    "himself",
    "herself",
    "itself",
    "ourselves",
    "themselves",
    "mine",
    "yours",
    "ours",
    "theirs",
    "nothing",
    "something",
    "anything",
    "everything",
    "nobody",
    "somebody",
    "anybody",
    "everybody",
    "everyone",
    "someone",
    "anyone",
    "none",
    "one's",
    "it's",
    "that's",
    "there's",
    "here's",
    "what's",
    "let's",
    "i'm",
    "we're",
    "you're",
    "they're",
    "i'd",
    "we'd",
    // auxiliaries and modals
    "is",
    "are",
    "was",
    "were",
    "be",
    "been",
    "being",
    "am",
    "do",
    "does",
    "did",
    "done",
    "have",
    "has",
    "had",
    "having",
    "can",
    "could",
    "will",
    "would",
    "shall",
    "should",
    "may",
    "might",
    "must",
    "isn't",
    "aren't",
    "wasn't",
    "don't",
    "doesn't",
    "didn't",
    "can't",
    "won't",
    "wouldn't",
    "shouldn't",
    // adverbs, quantifiers and fillers
    "not",
    "never",
    "always",
    "also",
    "only",
    "just",
    "even",
    "still",
    "already",
    "again",
    "too",
    "very",
    "quite",
    "rather",
    "much",
    "more",
    "most",
    "less",
    "least",
    "now",
    "here",
    "there",
    "today",
    "tomorrow",
    "yesterday",
    "tonight",
    "later",
    "soon",
    "often",
    "ever",
    "almost",
    "all",
    "both",
    "some",
    "few",
    "many",
    "several",
    "such",
    "own",
    "same",
    "other",
    "else",
    "enough",
    "less",
    "yes",
    "no",
    "ok",
    "okay",
    "sure",
    "please",
    "thanks",
    "maybe",
    "perhaps",
    "probably",
    "actually",
    "really",
    "well",
    "away",
    "back",
    "far",
    "first",
    "last",
    "next",
    "least",
    "each",
    "every",
    "any",
    "either",
    "neither",
    "whole",
    "half",
    "so-called",
    "cannot",
    "can't",
    "won't",
    "little",
    "lot",
    "lots",
    "biggest",
    "longest",
    "strongest",
    "smallest",
    "largest",
    "fastest",
    "slowest",
    "best",
    "worst",
    "latest",
    "easiest",
    "hardest",
    "highest",
    "lowest",
    "oldest",
    "newest",
    "cheapest",
    "simplest",
    "shortest",
    "nearest",
    "earliest",
    "main",
];

/// Nouns too vague to be asked about on their own ("What is the risk?"; critic 8A L8).
const VAGUE: &[&str] = &[
    "risk",
    "option",
    "problem",
    "issue",
    "point",
    "idea",
    "plan",
    "thing",
    "answer",
    "question",
    "reason",
    "goal",
    "step",
    "catch",
    "trick",
    "difference",
    "result",
    "way",
    "part",
    "fix",
    "change",
    "choice",
    "alternative",
    "approach",
    "solution",
    "downside",
    "upside",
    "benefit",
    "number",
    "rest",
    "truth",
    "aim",
    "concern",
    "worry",
    "decision",
    "bit",
    "case",
    "trouble",
    "time",
    "lot",
    "kind",
    "sort",
    "place",
    "end",
    "start",
    "side",
    "fact",
    "example",
    "moment",
    "while",
    "people",
    "person",
    "someone",
    "stuff",
    "work",
    "use",
    "sense",
    "cost",
    "costs",
];

/// Common verbs (base forms). A word whose base is here is a verb unless a determiner or a number
/// puts it in a noun's place ("the replay", "500 changes").
const VERBS: &[&str] = &[
    "add",
    "allow",
    "appear",
    "apply",
    "ask",
    "batch",
    "become",
    "begin",
    "block",
    "break",
    "bring",
    "build",
    "call",
    "cause",
    "change",
    "check",
    "choose",
    "clean",
    "close",
    "come",
    "commit",
    "compare",
    "confuse",
    "connect",
    "contain",
    "count",
    "cover",
    "create",
    "cut",
    "decide",
    "delete",
    "depend",
    "drop",
    "estimate",
    "fail",
    "feel",
    "fetch",
    "find",
    "fit",
    "fix",
    "flicker",
    "follow",
    "forward",
    "get",
    "give",
    "go",
    "grow",
    "guess",
    "handle",
    "happen",
    "help",
    "hold",
    "include",
    "keep",
    "know",
    "land",
    "leave",
    "let",
    "live",
    "load",
    "look",
    "lose",
    "make",
    "match",
    "mean",
    "meet",
    "merge",
    "move",
    "name",
    "need",
    "open",
    "pay",
    "play",
    "punish",
    "put",
    "rank",
    "read",
    "reach",
    "remain",
    "remove",
    "rewrite",
    "run",
    "save",
    "say",
    "see",
    "seem",
    "send",
    "set",
    "show",
    "shrink",
    "sit",
    "sound",
    "stand",
    "start",
    "stay",
    "stop",
    "store",
    "suggest",
    "support",
    "sync",
    "take",
    "tell",
    "test",
    "think",
    "touch",
    "try",
    "turn",
    "understand",
    "use",
    "wait",
    "want",
    "win",
    "work",
    "wrap",
    "write",
    "replay",
    "turn",
    "talk",
    "ship",
    "sleep",
    "lead",
    "spend",
    "argue",
    "reorder",
    "bake",
    "like",
    "liked",
    "offer",
    "sign",
    "accept",
    "repeat",
    "explain",
];

/// Irregular verb forms.
const VERB_FORMS: &[&str] = &[
    "took",
    "taken",
    "made",
    "went",
    "gone",
    "got",
    "gotten",
    "kept",
    "ran",
    "wrote",
    "written",
    "built",
    "said",
    "told",
    "knew",
    "known",
    "saw",
    "seen",
    "showed",
    "shown",
    "found",
    "gave",
    "given",
    "sent",
    "brought",
    "came",
    "thought",
    "meant",
    "left",
    "lost",
    "won",
    "met",
    "paid",
    "held",
    "sat",
    "stood",
    "broke",
    "broken",
    "began",
    "begun",
    "felt",
    "grew",
    "grown",
    "chose",
    "chosen",
    "led",
    "sold",
    "spent",
    "understood",
    "shrank",
    "fell",
    "fallen",
];

/// Units after which a number phrase ends.
const UNITS: &[&str] = &[
    "mb", "kb", "gb", "tb", "km", "m", "cm", "mm", "kg", "g", "chf", "usd", "eur", "ms", "s", "px",
    "pt", "hz", "mhz", "ghz", "kbit", "mbit", "percent", "fps", "°c", "x",
];

fn is_function(l: &str) -> bool {
    FUNCTION.contains(&l) || crate::recall::query::is_stop(l) && !NUMBER_WORDS.contains(&l)
}

fn is_number(l: &str) -> bool {
    NUMBER_WORDS.contains(&l)
        || (l.chars().next().is_some_and(|c| c.is_ascii_digit())
            && l.chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == ','))
}

/// Is `l` (lower case) a verb form: a listed base with -s/-es/-ed/-d/-ing, or an irregular form?
#[must_use]
pub fn is_verb(l: &str) -> bool {
    if VERB_FORMS.contains(&l) || VERBS.contains(&l) {
        return true;
    }
    let base = |b: &str| VERBS.contains(&b);
    let dedouble = |b: &str| {
        let cs: Vec<char> = b.chars().collect();
        if cs.len() >= 2 && cs[cs.len() - 1] == cs[cs.len() - 2] {
            Some(cs[..cs.len() - 1].iter().collect::<String>())
        } else {
            None
        }
    };
    for suf in ["s", "es", "ed", "d", "ing"] {
        if let Some(b) = l.strip_suffix(suf) {
            if base(b) || dedouble(b).is_some_and(|d| base(&d)) {
                return true;
            }
            if suf == "ing" && base(&format!("{b}e")) {
                return true;
            }
        }
    }
    false
}

/// A past form or participle ("encrypted", "batched", "built"): no head of a noun phrase.
fn is_participle(l: &str) -> bool {
    VERB_FORMS.contains(&l)
        || (l.len() > 4 && (l.ends_with("ed") || l.ends_with("ing")) && !l.ends_with("eed"))
}

fn has_letters(l: &str, n: usize) -> bool {
    l.chars().filter(|c| c.is_alphabetic()).count() >= n
}

/// A name-like spelling: capitalised, or with an inner capital or digit ("SQLite", "iOS", "NAT").
fn is_named_spelling(w: &str, sentence_start: bool) -> bool {
    let cs: Vec<char> = w.chars().collect();
    let Some(first) = cs.first() else {
        return false;
    };
    let inner_cap = cs.iter().skip(1).any(|c| c.is_uppercase());
    let has_alpha = cs.iter().any(|c| c.is_alphabetic());
    if !has_alpha || w == "I" {
        return false;
    }
    if inner_cap {
        return true;
    }
    first.is_uppercase() && !sentence_start
}

fn unit_of(l: &str) -> String {
    let l = l.trim_end_matches(['\'', '\u{2019}']);
    if UNITS.contains(&l) || l.len() <= 3 {
        return l.to_string();
    }
    l.strip_suffix('s').unwrap_or(l).to_string()
}

/// The content phrases of one sentence, in order. Phrases do not overlap.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one pass per kind of phrase")]
pub fn phrases(s: &str) -> Vec<Phrase> {
    let t = tokens(s);
    let mut out: Vec<Phrase> = Vec::new();
    let mut taken = vec![false; t.len()];
    let push = |out: &mut Vec<Phrase>, a: usize, b: usize, kind: Kind, unit: Option<String>| {
        out.push(Phrase {
            start: t[a].a,
            end: t[b].b,
            text: s[t[a].a..t[b].b].to_string(),
            kind,
            unit,
        });
    };
    // numbers with their unit
    let mut i = 0;
    while i < t.len() {
        // "one" is mostly a pronoun ("the other one"), and "a few hundred" is no amount
        let lone_scale = matches!(
            t[i].l.as_str(),
            "hundred" | "thousand" | "million" | "billion"
        );
        if is_number(&t[i].l) && t[i].l != "one" && !lone_scale {
            // a percent sign right after the number
            let tail = &s[t[i].b..];
            if tail.starts_with('%') || tail.starts_with(" %") {
                let end = t[i].b + tail.find('%').unwrap_or(0) + 1;
                out.push(Phrase {
                    start: t[i].a,
                    end,
                    text: s[t[i].a..end].to_string(),
                    kind: Kind::Number,
                    unit: Some("%".into()),
                });
                taken[i] = true;
                i += 1;
                continue;
            }
            // "40,000", "two thousand": numbers in a row are one number
            let mut j = i;
            while j + 1 < t.len() && is_number(&t[j + 1].l) && joined(s, &t[j], &t[j + 1]) {
                j += 1;
            }
            let unit_ok = |k: usize| {
                k < t.len()
                    && joined(s, &t[k - 1], &t[k])
                    && !is_function(&t[k].l)
                    && !is_number(&t[k].l)
                    && has_letters(&t[k].l, 1)
                    && !t[k].l.ends_with("ly")
                    && !is_participle(&t[k].l)
                    && (!is_named_spelling(&t[k].w, false) || UNITS.contains(&t[k].l.as_str()))
                    // "five read": a verb's base form is no unit ("500 changes" is)
                    && (!is_verb(&t[k].l) || t[k].l.ends_with('s'))
                    && !t[k].l.ends_with("'s")
                    && !t[k].l.ends_with("\u{2019}s")
            };
            let unit_word = |k: usize| UNITS.contains(&t[k].l.as_str()) || t[k].l.ends_with('s');
            let more_than_one = t[i].l != "1" && t[i].l != "1.0";
            if unit_ok(j + 1) {
                let mut end = j + 1;
                // "2,000 active devices": one more word when the first is no unit and no plural
                if !unit_word(end) && unit_ok(end + 1) && !is_verb(&t[end + 1].l) {
                    end += 1;
                }
                // more than one takes a plural or a unit ("three fresh" is a fragment)
                let tail_quote = s[t[end].b..].starts_with(['\'', '\u{2019}']);
                if (more_than_one && !unit_word(end)) || tail_quote {
                    i = end + 1;
                    continue;
                }
                let unit = unit_of(&t[end].l);
                taken[i..=end].fill(true);
                push(&mut out, i, end, Kind::Number, Some(unit));
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    // named things
    let mut i = 0;
    while i < t.len() {
        let possessive = t[i].l.ends_with("'s") || t[i].l.ends_with("\u{2019}s");
        if !taken[i] && !possessive && is_named_spelling(&t[i].w, i == 0) && !is_function(&t[i].l) {
            let mut j = i;
            while j + 1 < t.len()
                && !taken[j + 1]
                && joined(s, &t[j], &t[j + 1])
                && (is_named_spelling(&t[j + 1].w, false)
                    || (t[j + 1].l.chars().all(|c| c.is_ascii_digit()) && t[j + 1].l.len() <= 2))
                && !is_function(&t[j + 1].l)
            {
                j += 1;
            }
            taken[i..=j].fill(true);
            push(&mut out, i, j, Kind::Named, None);
            i = j + 1;
            continue;
        }
        i += 1;
    }
    // noun phrases after a determiner
    for d in 0..t.len() {
        if !DETERMINERS.contains(&t[d].l.as_str())
            || d + 1 >= t.len()
            || !joined(s, &t[d], &t[d + 1])
        {
            continue;
        }
        let mut words = Vec::new();
        let mut k = d + 1;
        while k < t.len() && words.len() < 4 {
            let l = &t[k].l;
            let ok = !taken[k]
                && !is_function(l)
                && !is_number(l)
                && has_letters(l, 2)
                && !l.ends_with("ly")
                // a verb form after the first word ends the phrase ("the resolver keeps …",
                // "the devices meet")
                && (words.is_empty()
                    || !is_verb(l)
                    || !(l.ends_with('s')
                        || is_participle(l)
                        || words.last().is_some_and(|&w: &usize| t[w].l.ends_with('s'))));
            if !ok || (k > d + 1 && !joined(s, &t[k - 1], &t[k])) {
                break;
            }
            words.push(k);
            k += 1;
        }
        // the head is a noun: no participle, no possessive, no vague word, at least three letters;
        // a last word in -s right before "the"/"that"/a pronoun, or right before another content
        // word, is a verb ("the essay argues that", "the sync server relays encrypted changes")
        let verb_next = |h: usize| {
            t.get(h + 1).is_some_and(|n| {
                DETERMINERS.contains(&n.l.as_str())
                    || ["that", "it", "them", "what", "how", "whether", "to"]
                        .contains(&n.l.as_str())
                    || (joined(s, &t[h], n) && !is_function(&n.l) && has_letters(&n.l, 2))
            })
        };
        while let Some(&h) = words.last() {
            let l = &t[h].l;
            let possessive = l.ends_with("'s")
                || l.ends_with("\u{2019}s")
                || s[t[h].b..].starts_with(['\'', '\u{2019}']);
            let verb_s = words.len() > 1 && l.ends_with('s') && !l.ends_with("ss") && verb_next(h);
            let adjective = ["able", "ible"].iter().any(|x| l.ends_with(x)) && l.len() > 5;
            if is_participle(l)
                || possessive
                || adjective
                || verb_s
                || !has_letters(l, 3)
                || (words.len() == 1 && VAGUE.contains(&l.trim_end_matches('s')))
            {
                words.pop();
            } else {
                break;
            }
        }
        if let (Some(&a), Some(&b)) = (words.first(), words.last()) {
            if VAGUE.contains(&t[b].l.as_str()) && words.len() == 1 {
                continue;
            }
            taken[a..=b].fill(true);
            push(&mut out, a, b, Kind::Noun, None);
        }
    }
    out.sort_by_key(|p| p.start);
    out
}

/// The kind of a lone phrase (an answer or an option), if it is a content phrase at all.
#[must_use]
pub fn kind_of(phrase: &str) -> Option<Kind> {
    let p = phrase.trim();
    // as the object of a determiner, the way a noun phrase stands in a sentence
    let probe = format!("Notes on the {p} here.");
    let found = phrases(&probe)
        .into_iter()
        .find(|q| q.text == p)
        .or_else(|| {
            phrases(&format!("We saw {p} here."))
                .into_iter()
                .find(|q| q.text == p)
        })?;
    // a lone verb ("read", "run", "add") is no topic and no answer, even where "the" could stand
    let single = !p.contains(char::is_whitespace);
    if found.kind == Kind::Noun && single && (is_verb(&p.to_lowercase()) || p.chars().count() < 4) {
        return None;
    }
    Some(found.kind)
}

/// Words that carry content (not function words, not verbs-only fillers, three letters or more).
fn content_words(s: &str) -> usize {
    tokens(s)
        .iter()
        .filter(|t| !is_function(&t.l) && (has_letters(&t.l, 3) || is_number(&t.l)))
        .count()
}

/// A sentence of talk rather than a fact to learn: the assistant offering or explaining its plan,
/// speaking to the person, pointing back at the conversation, or opening with a word that needs the
/// sentence before it (critic 8A L6).
#[must_use]
pub fn is_talk(sentence: &str) -> bool {
    let lower = sentence.to_lowercase();
    let w: Vec<String> = tokens(&lower).into_iter().map(|t| t.l).collect();
    let has = |x: &str| w.iter().any(|y| y == x);
    [
        "i", "me", "my", "you", "your", "yours", "let", "us", "let's", "i'd", "i'm", "we'd",
    ]
    .iter()
    .any(|x| has(x))
        || [
            "here is",
            "here's",
            "short answer",
            "want me",
            "good question",
            "last time",
            "mentioned",
            "worth keeping",
            "sounds good",
            "makes sense",
            "fair point",
        ]
        .iter()
        .any(|p| lower.contains(p))
        || [
            "sure",
            "ok",
            "okay",
            "yes",
            "no",
            "right",
            "so",
            "and",
            "but",
            "then",
            "also",
            "that",
            "this",
            "these",
            "those",
            "it",
            "they",
            "both",
            "which",
            "agreed",
            "done",
            "noted",
            "good",
            "fine",
            "there",
            "here",
            "nothing",
            "everything",
            "something",
        ]
        .contains(&w.first().map_or("", String::as_str))
}

/// Is the sentence fit to make a card from at all (a statement of 6–40 words that is no talk)?
#[must_use]
pub fn card_sentence(s: &str) -> bool {
    let wc = s.split_whitespace().count();
    (6..=40).contains(&wc)
        && !s.trim_end().ends_with('?')
        && !s.trim_end().ends_with(':')
        && !is_talk(s)
}

/// The phrase a gap card or a gap question should hide: a number with its unit first, then a named
/// thing, then a noun phrase of two or more words, then a single noun. The phrase stands once in the
/// sentence, and what is left keeps at least three content words (so the question has context).
#[must_use]
pub fn best_gap(s: &str) -> Option<Phrase> {
    if !card_sentence(s) {
        return None;
    }
    let lower = s.to_lowercase();
    let rank = |p: &Phrase| match p.kind {
        Kind::Number => 0,
        Kind::Named => 1,
        Kind::Noun if p.text.split_whitespace().count() >= 2 => 2,
        Kind::Noun => 3,
    };
    let mut ps: Vec<Phrase> = phrases(s)
        .into_iter()
        .filter(|p| {
            let pl = p.text.to_lowercase();
            let once = lower.matches(&pl).count() == 1;
            let rest = format!("{}{}", &s[..p.start], &s[p.end..]);
            let words = p.text.split_whitespace().count();
            once && content_words(&rest) >= 3
                && words <= 4
                && !(p.kind == Kind::Noun
                    && words == 1
                    && (p.text.chars().count() < 5 || is_verb(&pl)))
                // a gap at the very start reads badly ("_____ is too long …")
                && p.start > 0
        })
        .collect();
    ps.sort_by_key(|p| (rank(p), p.start));
    ps.into_iter().next()
}

/// The sentence with `p` replaced by a blank ("_____").
#[must_use]
pub fn with_blank(s: &str, p: &Phrase) -> String {
    format!("{}_____{}", &s[..p.start], &s[p.end..])
}

/// The cloze text of a gap card: the sentence with `{{c1::…}}` around the phrase.
#[must_use]
pub fn cloze(s: &str, p: &Phrase) -> String {
    format!("{}{{{{c1::{}}}}}{}", &s[..p.start], p.text, &s[p.end..])
}

/// A definition card from "X is a/an/the Y" (also "are", "means", "refers to", "stands for"): the
/// subject must be a content phrase at the start of the sentence (a noun phrase or a named thing,
/// not a number, a pronoun or a clause) and the answer must open like a definition. Returns
/// (question, answer).
#[must_use]
pub fn definition(s: &str) -> Option<(String, String)> {
    // a long answer is shortened (or the card dropped) by the checks of 15 A4 later
    let wc = s.split_whitespace().count();
    if !(4..=60).contains(&wc) || s.trim_end().ends_with('?') || is_talk(s) {
        return None;
    }
    let t = tokens(s);
    let lower = s.to_lowercase();
    for (verb, ask) in [
        (" is ", "What is"),
        (" are ", "What are"),
        (" means ", "What does"),
        (" refers to ", "What does"),
        (" stands for ", "What does"),
    ] {
        let Some(at) = lower.find(verb) else {
            continue;
        };
        let subject = s[..at].trim();
        let rest = s[at + verb.len()..].trim().trim_end_matches(['.', '!']);
        // one fact: the definition ends at the next clause ("a 4.2 MB photo, and the page …")
        let rest = [", and ", ", but ", ", so ", ", which ", ", while "]
            .iter()
            .filter_map(|c| rest.find(c))
            .min()
            .map_or(rest, |k| &rest[..k]);
        let rest_lower = rest.to_lowercase();
        let defining = ["a ", "an ", "the ", "one of "]
            .iter()
            .any(|d| rest_lower.starts_with(d));
        let rest_words = rest.split_whitespace().count();
        if !defining || !(2..=60).contains(&rest_words) || rest.contains(';') {
            continue;
        }
        // the subject is one content phrase that covers it all (an article may open it)
        let sub_toks: Vec<&Tok> = t.iter().filter(|x| x.b <= at).collect();
        if sub_toks.is_empty() || sub_toks.len() > 5 {
            return None;
        }
        let first = sub_toks[0].l.as_str();
        let has_det = ["the", "a", "an"].contains(&first);
        let probe = if has_det {
            format!("{subject} here.")
        } else {
            format!("Notes on {subject} here.")
        };
        let ps = phrases(&probe);
        let head_text = if has_det {
            subject.split_once(' ').map_or("", |x| x.1).trim()
        } else {
            subject
        };
        let fits = ps
            .iter()
            .any(|p| p.text == head_text && matches!(p.kind, Kind::Noun | Kind::Named));
        let named_alone = !has_det
            && sub_toks
                .iter()
                .all(|x| is_named_spelling(&x.w, false) || x.l.chars().all(|c| c.is_ascii_digit()));
        if !(fits || named_alone) || sub_toks.iter().any(|x| is_number(&x.l)) {
            return None;
        }
        let head = sub_toks.last().map_or("", |x| x.l.as_str());
        if VAGUE.contains(&head.trim_end_matches('s')) {
            return None;
        }
        // a plain capitalised word at the start is capitalised for the sentence only
        // ("Mitochondria are …" → "What are mitochondria?"); "SQLite" keeps its spelling
        let plain_cap = sub_toks.len() == 1
            && !sub_toks[0]
                .w
                .chars()
                .skip(1)
                .any(|c| c.is_uppercase() || c.is_ascii_digit());
        let subject_q = if has_det {
            format!("{first} {head_text}")
        } else if named_alone && !plain_cap {
            subject.to_string()
        } else {
            subject.to_lowercase()
        };
        let q = if ask == "What does" {
            format!(
                "What does {subject_q} {}?",
                verb.trim()
                    .replace("means", "mean")
                    .replace("refers", "refer")
                    .replace("stands", "stand")
            )
        } else {
            format!("{ask} {subject_q}?")
        };
        // the answer must not just repeat the subject
        let sub_words: HashSet<String> = tokens(head_text).into_iter().map(|x| x.l).collect();
        let ans_words: Vec<String> = tokens(rest)
            .into_iter()
            .map(|x| x.l)
            .filter(|w| !is_function(w) && w.len() >= 4)
            .collect();
        if ans_words.is_empty() || ans_words.iter().all(|w| sub_words.contains(w)) {
            return None;
        }
        return Some((q, rest.to_string()));
    }
    None
}

/// How often each word (lower case) stands right after a determiner in `texts` ("the replay").
#[must_use]
pub fn after_determiner<'a>(
    texts: impl IntoIterator<Item = &'a str>,
) -> std::collections::HashMap<String, usize> {
    let mut m = std::collections::HashMap::new();
    for s in texts {
        let t = tokens(s);
        for w in t.windows(2) {
            if DETERMINERS.contains(&w[0].l.as_str()) && joined(s, &w[0], &w[1]) {
                *m.entry(w[1].l.clone()).or_insert(0) += 1;
            }
        }
    }
    m
}

/// Can `label` stand as a topic (a mind map node, a slide title, a quiz option)? A content phrase,
/// or a single word of five letters or more that the sources use as a noun at least twice ("the
/// replay"). Never a stop word, a lone verb or a fragment ("between", "read", "relays encrypted").
#[must_use]
pub fn topic_ok<S: std::hash::BuildHasher>(
    label: &str,
    nouns: &std::collections::HashMap<String, usize, S>,
) -> bool {
    if kind_of(label).is_some() {
        return true;
    }
    let l = label.trim().to_lowercase();
    !l.contains(char::is_whitespace)
        && l.chars().count() >= 5
        && !is_function(&l)
        && !is_participle(&l)
        && nouns.get(&l).copied().unwrap_or(0) >= 2
}

/// Words after a name that show it names a person ("Ben thinks", "Kofi sent").
const PERSON_NEXT: &[&str] = &[
    "says",
    "said",
    "thinks",
    "thought",
    "wants",
    "wanted",
    "asked",
    "asks",
    "sent",
    "estimated",
    "mentioned",
    "suggested",
    "liked",
    "offered",
    "wrote",
    "agreed",
    "bakes",
    "told",
    "knows",
];

/// The content phrases of many sentences, each once (case-insensitive), in first-seen order. A
/// named thing carries its class in `unit`: `person` (a name that says, thinks, wants … or owns
/// something), `acronym` (all capitals) or `name`, so a quiz never offers a person for a product.
#[must_use]
pub fn pool<'a>(sentences: impl IntoIterator<Item = &'a str>) -> Vec<Phrase> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut persons: HashSet<String> = HashSet::new();
    for s in sentences {
        let t = tokens(s);
        for w in t.windows(2) {
            if is_named_spelling(&w[0].w, false) && PERSON_NEXT.contains(&w[1].l.as_str()) {
                persons.insert(w[0].l.clone());
            }
        }
        for x in &t {
            if let Some(n) =
                x.l.strip_suffix("'s")
                    .or_else(|| x.l.strip_suffix("\u{2019}s"))
            {
                if is_named_spelling(&x.w, false) {
                    persons.insert(n.to_string());
                }
            }
        }
        for p in phrases(s) {
            if seen.insert(p.text.to_lowercase()) {
                out.push(p);
            }
        }
    }
    for p in &mut out {
        // "Two points" at the start of a sentence is "two points" as an option
        if p.kind == Kind::Number && p.text.chars().next().is_some_and(char::is_uppercase) {
            let mut cs = p.text.chars();
            if let Some(f) = cs.next() {
                p.text = f.to_lowercase().chain(cs).collect();
            }
        }
        if p.kind == Kind::Named {
            let l = p.text.to_lowercase();
            let acronym = p
                .text
                .chars()
                .filter(|c| c.is_alphabetic())
                .all(char::is_uppercase)
                && p.text.chars().count() >= 2;
            p.unit = Some(
                if persons.contains(&l) {
                    "person"
                } else if acronym {
                    "acronym"
                } else {
                    "name"
                }
                .into(),
            );
        }
    }
    out
}

fn number_value(p: &str) -> Option<f64> {
    let first = p.split_whitespace().next()?;
    first.replace(',', "").parse::<f64>().ok()
}

fn format_like(v: f64, like: &str) -> String {
    let first = like.split_whitespace().next().unwrap_or_default();
    let decimals = first.split_once('.').map_or(0, |(_, d)| d.len());
    let s = if decimals > 0 {
        format!("{v:.decimals$}")
    } else {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a whole number for display"
        )]
        let n = v.round() as i64;
        if first.contains(',') {
            let raw = n.to_string();
            let mut out = String::new();
            for (i, c) in raw.chars().enumerate() {
                if i > 0 && (raw.len() - i).is_multiple_of(3) {
                    out.push(',');
                }
                out.push(c);
            }
            out
        } else {
            n.to_string()
        }
    };
    let tail = like.split_once(' ').map_or("", |x| x.1);
    if tail.is_empty() {
        s
    } else {
        format!("{s} {tail}")
    }
}

/// Up to three wrong options of the same kind as `answer`, from `pool`, none of them in `sentence`.
/// Numbers take numbers with the same unit (from the record first, then the answer's value halved,
/// doubled and multiplied by four); named things take named things; noun phrases take noun phrases.
/// Fewer than three means the question should be a short answer instead.
#[must_use]
pub fn distractors(
    answer: &Phrase,
    sentence: &str,
    pool: &[Phrase],
    key: impl Fn(&str) -> u64,
) -> Vec<String> {
    let lower_s = sentence.to_lowercase();
    let al = answer.text.to_lowercase();
    // a named answer's class (person, acronym, name) as the pool knows it
    let class = |p: &Phrase| {
        pool.iter()
            .find(|q| q.kind == Kind::Named && q.text.eq_ignore_ascii_case(&p.text))
            .and_then(|q| q.unit.clone())
    };
    let answer_class = if answer.kind == Kind::Named {
        class(answer)
    } else {
        None
    };
    let mut cands: Vec<&Phrase> = pool
        .iter()
        .filter(|p| {
            let pl = p.text.to_lowercase();
            p.kind == answer.kind
                && pl != al
                && !lower_s.contains(&pl)
                && !pl.contains(&al)
                && !al.contains(&pl)
                && match answer.kind {
                    Kind::Number => p.unit == answer.unit,
                    Kind::Noun => {
                        let n = answer.text.split_whitespace().count();
                        let m = p.text.split_whitespace().count();
                        // a lone short or verb-like noun ("run", "log") makes a poor option
                        // a phrase of several words takes phrases of several words
                        (if n > 1 { m > 1 && m <= n + 1 } else { m <= 2 })
                            && (m > 1 || (p.text.chars().count() >= 5 && !is_verb(&pl)))
                    }
                    Kind::Named => answer_class.is_none() || p.unit == answer_class,
                }
        })
        .collect();
    cands.sort_by_key(|p| key(&p.text));
    let mut out: Vec<String> = Vec::new();
    for p in cands {
        if out.len() >= 3 {
            break;
        }
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&p.text)) {
            out.push(p.text.clone());
        }
    }
    if answer.kind == Kind::Number && out.len() < 3 {
        if let Some(v) = number_value(&answer.text) {
            for f in [2.0, 0.5, 4.0, 3.0] {
                if out.len() >= 3 {
                    break;
                }
                let w = v * f;
                if w <= 0.0 || (w.fract() != 0.0 && !answer.text.contains('.')) {
                    continue;
                }
                let o = format_like(w, &answer.text);
                if !o.eq_ignore_ascii_case(&answer.text)
                    && !out.iter().any(|x| x.eq_ignore_ascii_case(&o))
                    && !lower_s.contains(&o.to_lowercase())
                {
                    out.push(o);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(s: &str) -> Vec<(String, Kind)> {
        phrases(s).into_iter().map(|p| (p.text, p.kind)).collect()
    }

    #[test]
    fn content_phrases_are_numbers_names_and_noun_phrases() {
        // a verb the lists do not know is still cut off before the next content word
        let t =
            texts("The sync server relays encrypted changes, so a stolen server holds nothing.");
        assert!(t.contains(&("sync server".into(), Kind::Noun)), "{t:?}");
        let s = "The installer is 148 MB, and most of it is the browser engine that comes with Electron.";
        let t = texts(s);
        assert!(t.contains(&("148 MB".into(), Kind::Number)), "{t:?}");
        assert!(t.contains(&("browser engine".into(), Kind::Noun)), "{t:?}");
        assert!(t.contains(&("Electron".into(), Kind::Named)), "{t:?}");
        assert!(t.contains(&("installer".into(), Kind::Noun)), "{t:?}");
        let t = texts(
            "When the devices meet, the conflict resolver keeps the edit with the later clock.",
        );
        assert!(
            t.contains(&("conflict resolver".into(), Kind::Noun)),
            "{t:?}"
        );
        let t = texts("Ben estimated it stays there until about 2,000 active devices.");
        assert!(
            t.contains(&("2,000 active devices".into(), Kind::Number)),
            "{t:?}"
        );
        assert!(t.contains(&("Ben".into(), Kind::Named)) || t.iter().all(|x| x.0 != "Ben"));
        // stop words, verbs and fragments never come out
        for bad in [
            "between",
            "read",
            "run",
            "add",
            "built",
            "relays encrypted",
            "Nothing",
        ] {
            assert!(kind_of(bad).is_none(), "{bad} is no content phrase");
        }
        assert_eq!(kind_of("SQLite"), Some(Kind::Named));
        assert_eq!(kind_of("90 days"), Some(Kind::Number));
        assert_eq!(kind_of("change log"), Some(Kind::Noun));
    }

    #[test]
    fn the_critics_bad_cards_are_not_made() {
        // round 2 G2 / L6: "What is Nothing?", "What are Two points?", "What is Since the replay?",
        // "What is Ninety days?", "What are Attachments wait until notes?", "What is Staying?",
        // "What is Monthly first?"
        for s in [
            "Nothing is thrown away; both versions stay in the note's history.",
            "Two points are open.",
            "Two points are open. The check you wanted to run before deciding, and the message you wanted to send afterwards.",
            "Since the replay is batched, the replication test takes two minutes on my laptop.",
            "Ninety days is too long for phones with little space.",
            "Attachments wait until notes are stable.",
            "Staying is cheaper this month.",
            "Monthly first is clearer for people who only want to try it.",
        ] {
            assert_eq!(definition(s), None, "{s}");
        }
        // gap answers are never a stop word or a bare fragment
        for s in [
            "Nothing is thrown away; both versions stay in the note's history.",
            "Two points are open.",
            "Agreed. Attachments wait until notes are stable.",
        ] {
            if let Some(p) = best_gap(s) {
                assert!(kind_of(&p.text).is_some(), "{s} → {}", p.text);
                assert_ne!(p.text, "Two points");
                assert_ne!(p.text, "Nothing");
            }
        }
        assert_eq!(best_gap("Two points are open."), None);
    }

    #[test]
    fn good_cards_read_as_full_sentences() {
        let s = "The installer is 148 MB, and most of it is the browser engine that comes with Electron.";
        let p = best_gap(s).expect("a gap");
        assert_eq!(p.text, "148 MB");
        assert_eq!(
            with_blank(s, &p),
            "The installer is _____, and most of it is the browser engine that comes with Electron."
        );
        assert_eq!(
            definition("The relay is a small server that only forwards encrypted change batches."),
            Some((
                "What is the relay?".into(),
                "a small server that only forwards encrypted change batches".into()
            ))
        );
        assert_eq!(
            definition("A tombstone is a row with a deleted flag and the clock of the deletion."),
            Some((
                "What is a tombstone?".into(),
                "a row with a deleted flag and the clock of the deletion".into()
            ))
        );
        assert_eq!(definition("The risk is a matter of the sleep score."), None);
    }

    #[test]
    fn distractors_are_of_the_same_kind() {
        let sents = [
            "The installer is 148 MB, and most of it is the browser engine that comes with Electron.",
            "Moving to Tauri would cut the installer to about 12 MB in the same process.",
            "The tide tables are small, about 2 MB per region, so the move is cheap.",
            "The hero image is a 4.2 MB photo, and the page loads it before any text.",
            "The log now lives in SQLite as one row per change.",
            "Direct connections failed on about half of the test networks because of NAT.",
        ];
        let pool = pool(sents.iter().copied());
        let s = sents[0];
        let ans = best_gap(s).expect("gap");
        let d = distractors(&ans, s, &pool, |x| x.len() as u64);
        assert_eq!(d.len(), 3, "{d:?}");
        assert!(d.iter().all(|o| o.ends_with("MB")), "{d:?}");
        let named = Phrase {
            start: 0,
            end: 6,
            text: "SQLite".into(),
            kind: Kind::Named,
            unit: None,
        };
        let d = distractors(&named, sents[4], &pool, |x| x.len() as u64);
        assert!(d.iter().all(|o| kind_of(o) == Some(Kind::Named)), "{d:?}");
        assert!(!d.iter().any(|o| o == "between" || o == "read"));
    }
}

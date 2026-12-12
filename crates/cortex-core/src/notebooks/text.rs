//! Text tools of the notebooks: sentences with their exact place in the passage, word stems, the
//! sentence index with document frequencies, terms (topics) and footnotes.
//!
//! Every quote a notebook shows is a span of a passage's own text (`text[start..end]`, byte offsets
//! on char boundaries); the footnote carries the span in characters too, so the page can mark it.

use super::Passage;
use crate::recall::query;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Shortest sentence worth quoting (words).
pub const MIN_WORDS: usize = 3;
/// Longest quote (characters); longer sentences are cut at a word boundary inside the passage.
pub const MAX_QUOTE: usize = 400;

/// A sentence of a passage.
#[derive(Debug, Clone, PartialEq)]
pub struct Sent {
    /// Index into the passages.
    pub p: usize,
    /// Byte offsets in the passage's text.
    pub start: usize,
    /// Byte offsets in the passage's text (exclusive).
    pub end: usize,
    /// Stems of its content words, in order (with repeats).
    pub toks: Vec<String>,
}

/// A light stem: lower case, plural `-s`/`-es`/`-ies` folded, so "notebooks" finds "notebook".
#[must_use]
pub fn stem(w: &str) -> String {
    let w = w.to_lowercase();
    let n = w.chars().count();
    if n > 4 && w.ends_with("ies") {
        return format!("{}y", &w[..w.len() - 3]);
    }
    if n > 4
        && (w.ends_with("sses") || w.ends_with("xes") || w.ends_with("ches") || w.ends_with("shes"))
    {
        return w[..w.len() - 2].to_string();
    }
    if n > 3 && w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") && !w.ends_with("is") {
        return w[..w.len() - 1].to_string();
    }
    w
}

/// Content stems of a text (stop words out).
#[must_use]
pub fn stems(text: &str) -> Vec<String> {
    query::content_tokens(text)
        .into_iter()
        .filter(|w| !w.chars().all(|c| c.is_ascii_punctuation()))
        .map(|w| stem(&w))
        .collect()
}

fn trim_span(text: &str, mut a: usize, mut b: usize) -> (usize, usize) {
    // strip whitespace and markdown leaders (`#`, `-`, `*`, `>`, `1.`) at the start, spaces at the end
    loop {
        let rest = &text[a..b];
        let Some(c) = rest.chars().next() else { break };
        if c.is_whitespace() || matches!(c, '#' | '>' | '*' | '-' | '\u{2022}') {
            a += c.len_utf8();
            continue;
        }
        if c.is_ascii_digit() {
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            let after = &rest[digits..];
            if after.starts_with(". ") || after.starts_with(") ") {
                a += digits + 2;
                continue;
            }
        }
        break;
    }
    while b > a {
        let Some(c) = text[a..b].chars().next_back() else {
            break;
        };
        if c.is_whitespace() {
            b -= c.len_utf8();
        } else {
            break;
        }
    }
    (a, b)
}

/// Sentence spans of a text: ends at `.`, `!`, `?` before whitespace, and at line breaks. Code
/// fences are skipped (no quote is taken from code).
#[must_use]
pub fn split(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut in_code = false;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let push = |a: usize, b: usize, out: &mut Vec<(usize, usize)>| {
        let (a, b) = trim_span(text, a, b);
        if b > a {
            out.push((a, b));
        }
    };
    while i < bytes.len() {
        // bytes, not `text[i..]`: `i` walks bytes and may sit inside a multi-byte character
        if bytes[i..].starts_with(b"```") {
            if !in_code {
                push(start, i, &mut out);
            }
            in_code = !in_code;
            i += 3;
            start = i;
            continue;
        }
        let c = bytes[i];
        if in_code {
            i += 1;
            continue;
        }
        if c == b'\n' {
            push(start, i, &mut out);
            start = i + 1;
        } else if matches!(c, b'.' | b'!' | b'?') {
            let next = bytes.get(i + 1).copied();
            if next.is_none_or(|n| n == b' ' || n == b'\n' || n == b'\t' || n == b'\r') {
                push(start, i + 1, &mut out);
                start = i + 1;
            }
        }
        i += 1;
    }
    if !in_code && start < text.len() {
        push(start, text.len(), &mut out);
    }
    // a quote stays short: cut long sentences at a word boundary
    out.into_iter()
        .map(|(a, b)| {
            if b - a <= MAX_QUOTE {
                return (a, b);
            }
            let mut cut = a + MAX_QUOTE;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            let space = text[a..cut].rfind(' ').map_or(cut, |s| a + s);
            (a, if space > a { space } else { cut })
        })
        .collect()
}

/// The sentence index of a notebook's passages.
#[derive(Debug, Clone)]
pub struct Index {
    /// The passages.
    pub passages: Vec<Passage>,
    /// Their sentences (at least [`MIN_WORDS`] words, at least one content word).
    pub sents: Vec<Sent>,
    /// Stem → number of sentences that hold it.
    pub df: HashMap<String, u32>,
}

impl Index {
    /// Split and count.
    #[must_use]
    pub fn new(passages: Vec<Passage>) -> Self {
        let mut sents = Vec::new();
        let mut df: HashMap<String, u32> = HashMap::new();
        for (pi, p) in passages.iter().enumerate() {
            for (a, b) in split(&p.text) {
                let s = &p.text[a..b];
                if s.split_whitespace().count() < MIN_WORDS {
                    continue;
                }
                let toks = stems(s);
                if toks.is_empty() {
                    continue;
                }
                let uniq: HashSet<&String> = toks.iter().collect();
                for t in uniq {
                    *df.entry(t.clone()).or_default() += 1;
                }
                sents.push(Sent {
                    p: pi,
                    start: a,
                    end: b,
                    toks,
                });
            }
        }
        Self {
            passages,
            sents,
            df,
        }
    }

    /// The sentence's text.
    #[must_use]
    pub fn text(&self, s: usize) -> &str {
        let x = &self.sents[s];
        &self.passages[x.p].text[x.start..x.end]
    }

    /// The passage of a sentence.
    #[must_use]
    pub fn passage(&self, s: usize) -> &Passage {
        &self.passages[self.sents[s].p]
    }

    /// Inverse document frequency over sentences (BM25 form, never below 0.1).
    #[must_use]
    pub fn idf(&self, t: &str) -> f64 {
        let n = self.sents.len().max(1) as f64;
        let d = f64::from(self.df.get(t).copied().unwrap_or(0));
        ((n - d + 0.5) / (d + 0.5) + 1.0).ln().max(0.1)
    }

    /// Sentence score for a set of query stems: summed idf of the stems it holds, and the share of
    /// the query it covers.
    #[must_use]
    pub fn score(&self, s: usize, q: &[String]) -> (f64, f64) {
        if q.is_empty() {
            return (0.0, 0.0);
        }
        let have: HashSet<&str> = self.sents[s].toks.iter().map(String::as_str).collect();
        let mut sc = 0.0;
        let mut hit = 0usize;
        for t in q {
            if have.contains(t.as_str()) {
                sc += self.idf(t);
                hit += 1;
            }
        }
        // short sentences that hold the words beat long ones (BM25's length part, simplified)
        let len = self.sents[s].toks.len() as f64;
        let norm = 1.0 / (0.75 + 0.25 * (len / 12.0).max(0.5));
        (sc * norm, hit as f64 / q.len() as f64)
    }

    /// The sentences of one passage.
    pub fn of_passage(&self, p: usize) -> impl Iterator<Item = usize> + '_ {
        self.sents
            .iter()
            .enumerate()
            .filter(move |(_, s)| s.p == p)
            .map(|(i, _)| i)
    }

    /// Centrality of a sentence: the mean idf-weighted frequency of its stems in the notebook, so a
    /// sentence about what the sources keep returning to ranks high. Used where there is no question.
    #[must_use]
    pub fn centrality(&self, s: usize) -> f64 {
        let toks = &self.sents[s].toks;
        if toks.is_empty() {
            return 0.0;
        }
        let uniq: HashSet<&String> = toks.iter().collect();
        let sum: f64 = uniq
            .iter()
            .map(|t| {
                let d = f64::from(self.df.get(*t).copied().unwrap_or(0));
                if d < 2.0 {
                    0.0
                } else {
                    d.ln() * self.idf(t).sqrt()
                }
            })
            .sum();
        let len = uniq.len() as f64;
        sum / (len + 4.0)
    }
}

/// A topic of the notebook: a frequent word or two-word phrase, with the sentences that hold it.
#[derive(Debug, Clone, PartialEq)]
pub struct Term {
    /// As written in the sources (the most frequent spelling).
    pub label: String,
    /// The stems it stands for.
    pub stems: Vec<String>,
    /// Weight.
    pub score: f64,
    /// Sentences holding it.
    pub sents: Vec<usize>,
    /// Passages holding it.
    pub passages: Vec<usize>,
}

/// Is this word worth a topic? (Not a number, at least three letters.)
fn topical(w: &str) -> bool {
    w.chars().filter(|c| c.is_alphabetic()).count() >= 3
        && !w.chars().all(|c| c.is_ascii_digit() || c == '.')
        && !WEAK.contains(&w)
}

/// Words that are no topic on their own: verbs, adverbs and fillers of conversation (a mind map of
/// "mind", "time", "mentioned" told nothing, phase-8 critic N5).
const WEAK: &[&str] = &[
    "make",
    "makes",
    "made",
    "need",
    "needs",
    "mostly",
    "rest",
    "yet",
    "still",
    "really",
    "thing",
    "things",
    "way",
    "part",
    "first",
    "let",
    "lets",
    "let's",
    "go",
    "ahead",
    "keep",
    "write",
    "think",
    "want",
    "now",
    "today",
    "tonight",
    "last",
    "week",
    "small",
    "sure",
    "good",
    "option",
    "step",
    "one",
    "two",
    "three",
    "also",
    "maybe",
    "something",
    "everything",
    "nothing",
    "much",
    "many",
    "more",
    "less",
    "fine",
    "okay",
    "done",
    "use",
    "using",
    "used",
    "said",
    "says",
    "say",
    "like",
    "look",
    "looks",
    "next",
    "again",
    "back",
    "right",
    "well",
    "enough",
    "mind",
    "time",
    "times",
    "mentioned",
    "mention",
    "after",
    "before",
    "down",
    "up",
    "existing",
    "short",
    "answer",
    "answers",
    "summary",
    "point",
    "points",
    "fair",
    "idea",
    "ideas",
    "help",
    "helps",
    "tell",
    "know",
    "plan",
    "plans",
    "work",
    "works",
    "worth",
    "case",
    "cases",
    "same",
    "other",
    "every",
    "about",
    "around",
    "most",
    "least",
    "real",
    "simple",
    "simpler",
    "cleaner",
    "current",
    "currently",
    "quick",
    "update",
    "remind",
    "check",
    "change",
    "changes",
    "take",
    "takes",
    "give",
    "gives",
    "set",
    "put",
    "get",
    "gets",
    "come",
    "comes",
    "goes",
    "went",
    "see",
    "seen",
    "new",
    "old",
    "long",
    "longer",
    "big",
    "bigger",
    "smaller",
    "better",
    "worse",
    "high",
    "low",
    "open",
    "close",
    "start",
    "starts",
    "stop",
    "end",
    "since",
    "while",
    "until",
    "instead",
    "whole",
    "full",
    "half",
    "able",
    "noted",
    "agreed",
    "question",
    "questions",
    "below",
    "above",
    "own",
    "day",
    "days",
    "month",
    "months",
    "year",
    "years",
    "minute",
    "minutes",
    "hour",
    "hours",
    "second",
    "seconds",
    "place",
    "places",
    "kind",
    "sort",
    "lot",
    "bit",
    "few",
    "several",
    "far",
    "near",
    "once",
    "twice",
    "always",
    "never",
    "often",
    "usually",
    "already",
    "probably",
    "perhaps",
    "actually",
    "basically",
    "just",
    "even",
    "only",
    "very",
    "quite",
    "rather",
    "pretty",
    "told",
    "asked",
    "wrote",
    "fits",
    "fit",
    "whether",
    "therefore",
    "though",
    "although",
    "because",
    "without",
    "within",
    "each",
    "both",
    "either",
    "neither",
    "another",
    "such",
];

/// Spellings of the content words of a sentence, in order (original case kept).
fn spelled(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '+' | '#')))
        .map(|w| w.trim_matches(|c: char| matches!(c, '-' | '_')))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// stem key → (count, spelling counts, sentences, passages)
type Acc = (u32, BTreeMap<String, u32>, Vec<usize>, Vec<usize>);

/// The notebook's topics, strongest first, over the sentences in `scope` (all when `None`).
/// Two-word phrases that occur at least twice beat their single words.
#[must_use]
pub fn terms(ix: &Index, scope: Option<&[usize]>, max: usize) -> Vec<Term> {
    let all: Vec<usize> = (0..ix.sents.len()).collect();
    let scope = scope.unwrap_or(&all);
    let mut acc: HashMap<Vec<String>, Acc> = HashMap::new();
    for &s in scope {
        let text = ix.text(s);
        let words = spelled(text);
        let mut prev: Option<(String, String)> = None; // (stem, spelling)
        let mut seen: HashSet<Vec<String>> = HashSet::new();
        for w in words {
            let lw = w.to_lowercase();
            if lw.chars().count() < 2 || query::is_stop(&lw) || !topical(&lw) {
                prev = None;
                continue;
            }
            let st = stem(&lw);
            let mut keys = vec![(vec![st.clone()], w.clone())];
            if let Some((ps, pw)) = &prev {
                keys.push((vec![ps.clone(), st.clone()], format!("{pw} {w}")));
            }
            for (k, spelling) in keys {
                let e = acc.entry(k.clone()).or_default();
                e.0 += 1;
                *e.1.entry(spelling).or_default() += 1;
                if seen.insert(k) {
                    e.2.push(s);
                    let p = ix.sents[s].p;
                    if !e.3.contains(&p) {
                        e.3.push(p);
                    }
                }
            }
            prev = Some((st, w));
        }
    }
    // topics are content phrases, never a verb, a stop word or a fragment (D-090, critic N5/G6)
    let nouns = crate::learn::phrase::after_determiner(scope.iter().map(|&s| ix.text(s)));
    let mut out: Vec<Term> = acc
        .into_iter()
        .filter(|(k, v)| {
            if k.len() == 2 {
                v.2.len() >= 2
            } else {
                v.2.len() >= 2 || scope.len() <= 3
            }
        })
        .map(|(k, (count, spellings, sents, passages))| {
            let idf: f64 = k.iter().map(|t| ix.idf(t)).sum::<f64>() / k.len() as f64;
            let bonus = if k.len() == 2 { 1.6 } else { 1.0 };
            let spread = 1.0 + (passages.len() as f64).ln();
            let score = f64::from(count).ln_1p() * idf.sqrt() * bonus * spread;
            // the most frequent spelling; capitalised only when the sources write it so mid-sentence
            let label = spellings
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                .map(|(s, _)| s.clone())
                .unwrap_or_default();
            Term {
                label,
                stems: k,
                score,
                sents,
                passages,
            }
        })
        .filter(|t| crate::learn::phrase::topic_ok(&t.label, &nouns))
        .collect();
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.label.cmp(&b.label))
    });
    // a single word that only lives inside a stronger phrase goes
    let phrases: Vec<Vec<String>> = out
        .iter()
        .filter(|t| t.stems.len() == 2)
        .map(|t| t.stems.clone())
        .collect();
    let mut kept: Vec<Term> = Vec::new();
    for t in out {
        if t.stems.len() == 1 {
            let inside = phrases.iter().any(|p| p.contains(&t.stems[0]));
            if inside
                && kept.iter().any(|k| {
                    k.stems.len() == 2
                        && k.stems.contains(&t.stems[0])
                        && k.sents.len() + 1 >= t.sents.len()
                })
            {
                continue;
            }
        }
        kept.push(t);
        if kept.len() >= max {
            break;
        }
    }
    kept
}

/// A footnote: the exact words of a source, and where they sit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Footnote {
    /// The marker number (`[n]`).
    pub n: usize,
    /// The notebook source.
    pub source_type: String,
    /// The notebook source.
    pub source_id: String,
    /// The source's label.
    pub label: String,
    /// `record`, `note`, `lesson`.
    pub unit_type: String,
    /// The entry, note or lesson the words are in.
    pub unit_id: String,
    /// The words, verbatim.
    pub quote: String,
    /// Where they start in the unit's text (characters).
    pub start_char: usize,
    /// Where they end (characters, exclusive).
    pub end_char: usize,
    /// `YYYY-MM-DD`.
    pub date: Option<String>,
    /// The date is claimed by an import.
    pub claimed: bool,
    /// `user`, `assistant`, … for entries.
    pub speaker: Option<String>,
    /// PDF page.
    pub page: Option<i64>,
    /// Start in the audio, ms.
    pub time_ms: Option<i64>,
}

/// Numbers footnotes, each span once.
#[derive(Debug, Clone)]
pub struct Notes<'a> {
    ix: &'a Index,
    tz: jiff::tz::TimeZone,
    by_span: HashMap<(usize, usize, usize), usize>,
    /// The footnotes so far.
    pub list: Vec<Footnote>,
}

impl<'a> Notes<'a> {
    /// Empty.
    #[must_use]
    pub fn new(ix: &'a Index, tz: jiff::tz::TimeZone) -> Self {
        Self {
            ix,
            tz,
            by_span: HashMap::new(),
            list: Vec::new(),
        }
    }

    /// The footnote number of sentence `s` (made on first use).
    pub fn of(&mut self, s: usize) -> usize {
        let x = &self.ix.sents[s];
        self.span(x.p, x.start, x.end)
    }

    /// The footnote number of a span of passage `p`.
    pub fn span(&mut self, p: usize, start: usize, end: usize) -> usize {
        if let Some(n) = self.by_span.get(&(p, start, end)) {
            return *n;
        }
        let pass = &self.ix.passages[p];
        let n = self.list.len() + 1;
        self.list.push(Footnote {
            n,
            source_type: pass.source_type.clone(),
            source_id: pass.source_id.clone(),
            label: pass.label.clone(),
            unit_type: pass.unit_type.clone(),
            unit_id: pass.unit_id.clone(),
            quote: pass.text[start..end].to_string(),
            start_char: pass.text[..start].chars().count(),
            end_char: pass.text[..end].chars().count(),
            date: Some(crate::recall::pack::day(pass.at, &self.tz)),
            claimed: pass.claimed,
            speaker: pass.speaker.clone(),
            page: pass.page,
            time_ms: pass.time_ms,
        });
        self.by_span.insert((p, start, end), n);
        n
    }
}

/// Does the sentence make sense on its own? Not when it opens with a word that points back
/// ("Then the device database is the truth…", phase-8 critic S4) or is a bare reply.
#[must_use]
pub fn stands_alone(s: &str) -> bool {
    const BACK: &[&str] = &[
        "then",
        "so",
        "and",
        "but",
        "also",
        "or",
        "that",
        "this",
        "these",
        "those",
        "it",
        "its",
        "they",
        "them",
        "he",
        "she",
        "which",
        "because",
        "however",
        "still",
        "otherwise",
        "instead",
        "yes",
        "no",
        "ok",
        "okay",
        "done",
        "good",
        "fine",
        "noted",
        "agreed",
        "both",
        "there",
        "here",
        "same",
        "dann",
        "also,",
        "aber",
        "und",
        "das",
        "dies",
    ];
    let first = s
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    s.split_whitespace().count() >= 5 && !BACK.contains(&first.as_str())
}

/// Is the sentence a question?
#[must_use]
pub fn is_question(s: &str) -> bool {
    s.trim_end().ends_with('?')
}

const NEGATIONS: [&str; 22] = [
    "not", "no", "never", "don't", "doesn't", "didn't", "won't", "isn't", "aren't", "wasn't",
    "weren't", "can't", "cannot", "without", "nothing", "none", "neither", "nor", "nicht", "kein",
    "keine", "nie",
];

/// Does the sentence negate (a `not`, `never`, `kein` …)?
#[must_use]
pub fn negates(s: &str) -> bool {
    s.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '\u{2019}'))
        .map(|w| w.to_lowercase().replace('\u{2019}', "'"))
        .any(|w| NEGATIONS.contains(&w.as_str()) || w.ends_with("n't"))
}

/// Numbers in a sentence (as written).
#[must_use]
pub fn numbers(s: &str) -> Vec<String> {
    s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .map(|w| w.trim_matches(|c| c == '.' || c == ','))
        .filter(|w| !w.is_empty() && w.chars().any(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

/// Opposite words: one side in one sentence and the other in the other is a contradiction.
pub const OPPOSITES: [(&str, &str); 16] = [
    ("increase", "decrease"),
    ("more", "less"),
    ("faster", "slower"),
    ("better", "worse"),
    ("before", "after"),
    ("keep", "drop"),
    ("use", "avoid"),
    ("yes", "no"),
    ("always", "never"),
    ("higher", "lower"),
    ("cheaper", "expensive"),
    ("start", "stop"),
    ("add", "remove"),
    ("open", "closed"),
    ("true", "false"),
    ("rise", "fall"),
];

/// The stem sets of two sentences: Jaccard overlap.
#[must_use]
pub fn overlap(a: &[String], b: &[String]) -> (f64, usize) {
    let sa: HashSet<&String> = a.iter().collect();
    let sb: HashSet<&String> = b.iter().collect();
    let inter = sa.intersection(&sb).count();
    let union = sa.union(&sb).count().max(1);
    (inter as f64 / union as f64, inter)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    #[test]
    fn split_survives_characters_of_several_bytes() {
        let t = "\u{201c}works offline\u{201d} \u{2014} Caf\u{e9} notes. Second sentence here.";
        let spans = split(t);
        assert_eq!(spans.len(), 2);
        for (a, b) in spans {
            assert!(t.is_char_boundary(a) && t.is_char_boundary(b));
        }
    }

    #[test]
    fn sentences_keep_their_place() {
        let t = "# Plan\nWe use SQLite. It is small!\n- Rust is fast? Yes.\n```\nlet x = 1.\n```\nDone now.";
        let spans = split(t);
        let words: Vec<&str> = spans.iter().map(|(a, b)| &t[*a..*b]).collect();
        assert_eq!(
            words,
            vec![
                "Plan",
                "We use SQLite.",
                "It is small!",
                "Rust is fast?",
                "Yes.",
                "Done now."
            ]
        );
    }

    #[test]
    fn stems_fold_plurals() {
        assert_eq!(stem("Notebooks"), "notebook");
        assert_eq!(stem("libraries"), "library");
        assert_eq!(stem("class"), "class");
        assert_eq!(stem("boxes"), "box");
        assert_eq!(stem("status"), "status");
    }

    #[test]
    fn negation_and_numbers() {
        assert!(negates("We don't use Postgres."));
        assert!(negates("Das geht nicht."));
        assert!(!negates("We use Postgres."));
        assert_eq!(numbers("It costs 400 or 4,000 CHF."), vec!["400", "4,000"]);
    }
}

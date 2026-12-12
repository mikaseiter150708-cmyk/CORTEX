//! Text helpers of the lessons step: the normalised form the lexicon matches on (05 §8.2: lower
//! case, NFKC, punctuation kept) with the way back to character offsets of the stored text, the
//! regions a hit does not count in (code, block quotes, quotation marks — §8.5), sentences, word
//! sets for the repeat check and the keywords of the template lesson.

use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization as _;

/// A text in normalised form, with the way back to the original.
#[derive(Debug, Clone)]
pub struct Norm {
    /// Lower case, NFKC; typographic apostrophes are plain ones.
    pub text: String,
    /// For every character of `text`: the index of the original character it came from.
    origin: Vec<usize>,
    /// Byte offset of every character of `text`, and the length of `text` at the end.
    starts: Vec<usize>,
    /// For every character of `text`: it stands in code, a block quote or quotation marks.
    masked: Vec<bool>,
    /// Sentences as character ranges `[start, end)` of `text`, without surrounding blanks.
    sentences: Vec<(usize, usize)>,
    /// Characters of the original.
    original_len: usize,
}

fn is_open_quote(c: char) -> bool {
    matches!(c, '"' | '\u{201e}' | '\u{201c}' | '\u{ab}' | '\u{bb}')
}

fn closes(open: char, c: char) -> bool {
    match open {
        '"' => c == '"',
        '\u{201e}' | '\u{201c}' => matches!(c, '\u{201c}' | '\u{201d}' | '"'),
        '\u{ab}' => c == '\u{bb}',
        '\u{bb}' => c == '\u{ab}',
        _ => false,
    }
}

fn is_single_open(c: char) -> bool {
    matches!(c, '\'' | '\u{2018}' | '\u{201a}')
}

fn is_single_close(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '\u{2018}')
}

/// Mark code fences, inline code, block-quote lines and text in quotation marks.
fn mask(chars: &[char]) -> Vec<bool> {
    let len = chars.len();
    let mut masked = vec![false; len];
    // code fences: from ``` to the next ``` (or the end)
    let mut i = 0;
    while i + 2 < len {
        if chars[i] == '`' && chars[i + 1] == '`' && chars[i + 2] == '`' {
            let mut j = i + 3;
            while j + 2 < len && !(chars[j] == '`' && chars[j + 1] == '`' && chars[j + 2] == '`') {
                j += 1;
            }
            let end = if j + 2 < len { j + 3 } else { len };
            masked[i..end].fill(true);
            i = end;
        } else {
            i += 1;
        }
    }
    // block-quote lines
    let mut line_start = 0;
    while line_start < len {
        let line_end = chars[line_start..]
            .iter()
            .position(|c| *c == '\n')
            .map_or(len, |p| line_start + p);
        let first = chars[line_start..line_end]
            .iter()
            .position(|c| !c.is_whitespace())
            .map(|p| line_start + p);
        if first.is_some_and(|f| chars[f] == '>') {
            masked[line_start..line_end].fill(true);
        }
        line_start = line_end + 1;
    }
    // inline code, quotation marks
    let mut i = 0;
    while i < len {
        if masked[i] {
            i += 1;
            continue;
        }
        let ch = chars[i];
        let close = if ch == '`' {
            // on the same line
            chars[i + 1..]
                .iter()
                .position(|x| *x == '`' || *x == '\n')
                .filter(|p| chars[i + 1 + p] == '`')
                .map(|p| i + 1 + p)
        } else if is_open_quote(ch) {
            // within the paragraph
            let mut j = i + 1;
            let mut found = None;
            while j < len {
                if chars[j] == '\n' && chars.get(j + 1) == Some(&'\n') {
                    break;
                }
                if closes(ch, chars[j]) {
                    found = Some(j);
                    break;
                }
                j += 1;
            }
            found
        } else if is_single_open(ch)
            && (i == 0
                || chars[i - 1].is_whitespace()
                || matches!(chars[i - 1], '(' | '[' | '{' | ':'))
            && chars.get(i + 1).is_some_and(|x| !x.is_whitespace())
        {
            // a closing mark is not followed by a letter (that would be an apostrophe), same line
            let mut j = i + 1;
            let mut found = None;
            while j < len && chars[j] != '\n' {
                if is_single_close(chars[j])
                    && !chars[j - 1].is_whitespace()
                    && chars.get(j + 1).is_none_or(|x| !x.is_alphanumeric())
                {
                    found = Some(j);
                    break;
                }
                j += 1;
            }
            found
        } else {
            None
        };
        if let Some(end) = close {
            masked[i..=end].fill(true);
            i = end + 1;
        } else {
            i += 1;
        }
    }
    masked
}

fn split_sentences(chars: &[char]) -> Vec<(usize, usize)> {
    let n = chars.len();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let push = |a: usize, b: usize, out: &mut Vec<(usize, usize)>| {
        let mut a = a;
        let mut b = b;
        while a < b && chars[a].is_whitespace() {
            a += 1;
        }
        while b > a && chars[b - 1].is_whitespace() {
            b -= 1;
        }
        if a < b {
            out.push((a, b));
        }
    };
    while i < n {
        let c = chars[i];
        if c == '\n' {
            push(start, i, &mut out);
            start = i + 1;
        } else if matches!(c, '.' | '!' | '?' | '\u{2026}') {
            // the whole run of end marks, then a blank or the end
            let mut j = i;
            while j + 1 < n && matches!(chars[j + 1], '.' | '!' | '?' | '\u{2026}') {
                j += 1;
            }
            if j + 1 >= n || chars[j + 1].is_whitespace() {
                push(start, j + 1, &mut out);
                start = j + 1;
            }
            i = j;
        }
        i += 1;
    }
    push(start, n, &mut out);
    out
}

impl Norm {
    /// Normalise a text.
    #[must_use]
    pub fn new(original: &str) -> Self {
        let mut chars: Vec<char> = Vec::with_capacity(original.len());
        let mut origin = Vec::with_capacity(original.len());
        let mut original_len = 0;
        for (i, c) in original.chars().enumerate() {
            original_len = i + 1;
            for d in std::iter::once(c).nfkc() {
                for l in d.to_lowercase() {
                    chars.push(l);
                    origin.push(i);
                }
            }
        }
        let masked = mask(&chars);
        let sentences = split_sentences(&chars);
        let mut text = String::with_capacity(original.len());
        let mut starts = Vec::with_capacity(chars.len() + 1);
        for c in &chars {
            starts.push(text.len());
            text.push(match c {
                '\u{2019}' | '\u{2018}' | '\u{2bc}' => '\'',
                other => *other,
            });
        }
        starts.push(text.len());
        Self {
            text,
            origin,
            starts,
            masked,
            sentences,
            original_len,
        }
    }

    /// Characters of the normalised text.
    #[must_use]
    pub fn len(&self) -> usize {
        self.origin.len()
    }

    /// No character at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.origin.is_empty()
    }

    /// Character index of a byte offset of `text` (as a regex match reports it).
    #[must_use]
    pub fn char_at(&self, byte: usize) -> usize {
        self.starts.partition_point(|s| *s < byte)
    }

    /// The normalised text of a character range.
    #[must_use]
    pub fn slice(&self, start: usize, end: usize) -> &str {
        let a = self.starts.get(start).copied().unwrap_or(self.text.len());
        let b = self.starts.get(end).copied().unwrap_or(self.text.len());
        self.text.get(a..b).unwrap_or_default()
    }

    /// Is any character of the range in code, a block quote or quotation marks?
    #[must_use]
    pub fn is_masked(&self, start: usize, end: usize) -> bool {
        self.masked
            .get(start..end.min(self.masked.len()))
            .is_some_and(|m| m.iter().any(|x| *x))
    }

    /// The character range `[start, end)` of the original text a normalised range came from.
    #[must_use]
    pub fn origin_range(&self, start: usize, end: usize) -> (usize, usize) {
        if start >= end || start >= self.origin.len() {
            return (self.original_len, self.original_len);
        }
        let a = self.origin[start];
        let b = self.origin[end.min(self.origin.len()) - 1] + 1;
        (a, b)
    }

    /// For every character of the original: it stands in code, a block quote or quotation marks.
    #[must_use]
    pub fn original_mask(&self) -> Vec<bool> {
        let mut out = vec![false; self.original_len];
        for (k, o) in self.origin.iter().enumerate() {
            if self.masked[k] {
                out[*o] = true;
            }
        }
        out
    }

    /// Sentences, as character ranges of the normalised text.
    #[must_use]
    pub fn sentences(&self) -> &[(usize, usize)] {
        &self.sentences
    }

    /// The sentence a character stands in.
    #[must_use]
    pub fn sentence_of(&self, at: usize) -> Option<(usize, usize)> {
        self.sentences
            .iter()
            .copied()
            .find(|(a, b)| *a <= at && at < *b)
    }

    /// Where a short negation may stand (§8.2 position rule): at the start of the message, of a
    /// sentence, or right after a quote. Leading blanks and list or dash marks are skipped.
    #[must_use]
    pub fn segment_starts(&self) -> Vec<usize> {
        let chars: Vec<char> = self.text.chars().collect();
        let skip = |mut i: usize| {
            while i < chars.len()
                && (chars[i].is_whitespace()
                    || matches!(
                        chars[i],
                        ',' | ':' | ';' | '-' | '\u{2013}' | '\u{2014}' | '*'
                    ))
                && !self.masked[i]
            {
                i += 1;
            }
            i
        };
        let mut out: BTreeSet<usize> = self.sentences.iter().map(|(a, _)| skip(*a)).collect();
        for i in 1..chars.len() {
            if self.masked[i - 1] && !self.masked[i] {
                out.insert(skip(i));
            }
        }
        out.into_iter().filter(|i| *i < chars.len()).collect()
    }
}

/// The characters `[start, end)` of a text.
#[must_use]
pub fn char_slice(text: &str, start: usize, end: usize) -> String {
    text.chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

/// The first `n` characters.
#[must_use]
pub fn first_chars(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

/// At most `n` characters, cut at a word border with `…` when something is left out.
#[must_use]
pub fn clip(text: &str, n: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= n {
        return text.to_string();
    }
    let head: Vec<char> = text.chars().take(n.saturating_sub(1)).collect();
    let cut = head
        .iter()
        .rposition(|c| c.is_whitespace())
        .filter(|p| *p > n / 2)
        .unwrap_or(head.len());
    let mut out: String = head[..cut].iter().collect();
    out.truncate(out.trim_end().len());
    out.push('\u{2026}');
    out
}

/// The same text with its first letter in upper case.
#[must_use]
pub fn capitalise(text: &str) -> String {
    let mut it = text.chars();
    match it.next() {
        Some(c) => c.to_uppercase().chain(it).collect(),
        None => String::new(),
    }
}

/// The distinct words of a text, lower case.
#[must_use]
pub fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Token Jaccard of two texts (§8.3): shared words over all words.
#[must_use]
pub fn jaccard(a: &str, b: &str) -> f32 {
    let (a, b) = (words(a), words(b));
    let union = a.union(&b).count();
    if union == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss, reason = "word counts of one message")]
    let j = a.intersection(&b).count() as f32 / union as f32;
    j
}

const STOPWORDS: &[&str] = &[
    // German
    "aber", "alle", "allen", "aller", "alles", "als", "also", "auch", "auf", "aus", "bei", "bin",
    "bis", "bitte", "dann", "das", "dass", "dein", "deine", "dem", "den", "denn", "der", "des",
    "die", "dies", "diese", "diesem", "diesen", "dieser", "dieses", "doch", "dort", "durch", "ein",
    "eine", "einem", "einen", "einer", "eines", "euch", "für", "gegen", "hab", "habe", "haben",
    "hat", "hatte", "hier", "ich", "ihr", "ihre", "immer", "ist", "jetzt", "kann", "kein", "keine",
    "können", "mal", "man", "mehr", "mein", "meine", "mich", "mir", "mit", "muss", "nach", "nicht",
    "noch", "nun", "nur", "oder", "ohne", "schon", "sein", "seine", "sich", "sie", "sind", "soll",
    "über", "und", "uns", "unser", "unter", "vom", "von", "vor", "wann", "war", "was", "weil",
    "wenn", "wer", "werden", "wie", "wieder", "will", "wir", "wird", "wurde", "zum", "zur",
    "jetzt", "starte", "ca", // English
    "about", "after", "again", "all", "also", "and", "any", "are", "because", "been", "before",
    "being", "but", "can", "could", "did", "does", "doing", "done", "each", "for", "from", "had",
    "has", "have", "her", "here", "him", "his", "how", "into", "its", "just", "more", "most",
    "not", "now", "only", "other", "our", "out", "over", "please", "should", "some", "such",
    "than", "that", "the", "their", "them", "then", "there", "these", "they", "this", "those",
    "through", "under", "until", "very", "was", "were", "what", "when", "where", "which", "while",
    "who", "will", "with", "would", "you", "your", "running", "using",
];

/// The `n` most telling single words of a text, best first — the single-word score of YAKE
/// (casing, position, frequency, relatedness to the context, spread over sentences; lower is
/// better), computed here without a model. Words of fewer than three letters, numbers and common
/// German and English function words are left out.
#[must_use]
pub fn keywords(text: &str, n: usize) -> Vec<String> {
    #[derive(Default)]
    struct Term {
        tf: f64,
        upper: f64,
        sentences: BTreeSet<usize>,
        left: BTreeSet<String>,
        right: BTreeSet<String>,
        first: usize,
    }
    let norm = Norm::new(text);
    let original: Vec<char> = text.chars().collect();
    let mut terms: BTreeMap<String, Term> = BTreeMap::new();
    let mut order = 0usize;
    for (si, (a, b)) in norm.sentences().iter().enumerate() {
        let (oa, ob) = norm.origin_range(*a, *b);
        let sentence: String = original[oa..ob.min(original.len())].iter().collect();
        let tokens: Vec<&str> = sentence
            .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
            .filter(|w| !w.is_empty())
            .collect();
        for (ti, raw) in tokens.iter().enumerate() {
            let word = raw.trim_matches(|c| c == '-' || c == '_').to_lowercase();
            order += 1;
            if word.chars().count() < 3
                || !word.chars().any(char::is_alphabetic)
                || STOPWORDS.contains(&word.as_str())
            {
                continue;
            }
            let t = terms.entry(word).or_insert_with(|| Term {
                first: order,
                ..Term::default()
            });
            t.tf += 1.0;
            if ti > 0 && raw.chars().next().is_some_and(char::is_uppercase) {
                t.upper += 1.0;
            }
            t.sentences.insert(si);
            if ti > 0 {
                t.left.insert(tokens[ti - 1].to_lowercase());
            }
            if let Some(next) = tokens.get(ti + 1) {
                t.right.insert(next.to_lowercase());
            }
        }
    }
    if terms.is_empty() {
        return Vec::new();
    }
    #[allow(clippy::cast_precision_loss, reason = "counts of one message")]
    let (count, n_sent) = (terms.len() as f64, norm.sentences().len().max(1) as f64);
    let mean = terms.values().map(|t| t.tf).sum::<f64>() / count;
    let var = terms.values().map(|t| (t.tf - mean).powi(2)).sum::<f64>() / count;
    let max_tf = terms.values().map(|t| t.tf).fold(1.0, f64::max);
    let mut scored: Vec<(f64, usize, String)> = terms
        .into_iter()
        .map(|(word, t)| {
            #[allow(clippy::cast_precision_loss, reason = "counts of one message")]
            let (wl, wr, spread, median) = (
                t.left.len() as f64 / t.tf,
                t.right.len() as f64 / t.tf,
                t.sentences.len() as f64 / n_sent,
                t.sentences
                    .iter()
                    .nth(t.sentences.len() / 2)
                    .copied()
                    .unwrap_or(0) as f64,
            );
            let case = t.upper / (1.0 + t.tf.ln());
            let pos = (3.0 + median).ln().ln();
            let freq = t.tf / (mean + var.sqrt());
            let rel = 1.0 + (wl + wr) * t.tf / max_tf;
            let score = rel * pos / (case + freq / rel + spread / rel);
            (score, t.first, word)
        })
        .collect();
    scored.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(n).map(|(_, _, w)| w).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_lead_back_to_the_original() {
        // NFKC turns the ligature into two letters; both point at the one original character
        let n = Norm::new("Die ﬁnale Fassung. NEIN, so nicht!");
        assert_eq!(n.text, "die finale fassung. nein, so nicht!");
        let at = n.text.find("nein").unwrap();
        let c = n.char_at(at);
        let (a, b) = n.origin_range(c, c + 4);
        assert_eq!(
            char_slice("Die ﬁnale Fassung. NEIN, so nicht!", a, b),
            "NEIN"
        );
        assert_eq!(n.sentences().len(), 2);
        assert_eq!(
            n.slice(n.sentences()[1].0, n.sentences()[1].1),
            "nein, so nicht!"
        );
        assert_eq!(n.origin_range(5, 5), (34, 34));
    }

    #[test]
    fn code_quotes_and_block_quotes_are_masked() {
        let n = Norm::new("she wrote \"no, that's wrong\" and `stop` then\n> never again\nfine");
        let hit = |word: &str| {
            let at = n.char_at(n.text.find(word).unwrap());
            n.is_masked(at, at + word.chars().count())
        };
        assert!(hit("wrong") && hit("stop") && hit("never again"));
        assert!(!hit("fine") && !hit("she wrote") && !hit("then"));
        // an apostrophe inside a word opens nothing
        let n = Norm::new("that's wrong, it's not what I asked");
        assert!(!n.is_masked(0, n.len()));
        // typographic single quotes around a sentence with an apostrophe in it
        let n = Norm::new(
            "the client said \u{2018}no, that\u{2019}s wrong, make it blue\u{2019}. can you?",
        );
        let at = n.char_at(n.text.find("wrong").unwrap());
        assert!(n.is_masked(at, at + 5));
        let at = n.char_at(n.text.find("can you").unwrap());
        assert!(!n.is_masked(at, at + 3));
        // a fence without an end masks the rest
        let n = Norm::new("look:\n```\nno\nwrong");
        let at = n.char_at(n.text.find("wrong").unwrap());
        assert!(n.is_masked(at, at + 5));
        // an opening mark that never closes masks nothing
        let n = Norm::new("5\" screen, wrong size");
        let at = n.char_at(n.text.find("wrong").unwrap());
        assert!(!n.is_masked(at, at + 5));
    }

    #[test]
    fn sentences_end_at_marks_followed_by_a_blank_and_at_line_ends() {
        let n = Norm::new("STOPP. frag IMMER bevor du drift.blend renderst!! ok?\nzweite zeile");
        let s: Vec<&str> = n.sentences().iter().map(|(a, b)| n.slice(*a, *b)).collect();
        assert_eq!(
            s,
            [
                "stopp.",
                "frag immer bevor du drift.blend renderst!!",
                "ok?",
                "zweite zeile"
            ]
        );
        assert_eq!(n.segment_starts(), vec![0, 7, 50, 54]);
        // after a quote a new segment starts
        let n = Norm::new("\"I will use npm\" no, use pnpm");
        let starts = n.segment_starts();
        assert!(starts.contains(&n.char_at(n.text.find("no,").unwrap())));
    }

    #[test]
    fn jaccard_of_the_spec_example() {
        // 05 §8.11 example B: five shared words of six
        let j = jaccard("use pnpm for this repo", "use pnpm for this repo please");
        assert!((j - 0.8333).abs() < 0.001, "{j}");
        assert!(jaccard("", "").abs() < f32::EPSILON);
        assert!((jaccard("Use PNPM", "use pnpm!") - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn clip_and_capitalise() {
        assert_eq!(clip("short", 10), "short");
        let c = clip("one two three four five six seven", 16);
        assert_eq!(c, "one two three\u{2026}");
        assert!(c.chars().count() <= 16);
        assert_eq!(capitalise("frag immer"), "Frag immer");
        assert_eq!(capitalise("über alles"), "Über alles");
        assert_eq!(capitalise(""), "");
        assert_eq!(first_chars("äöü", 2), "äö");
    }

    #[test]
    fn keywords_prefer_content_words() {
        let k = keywords(
            "Starte jetzt: blender -b drift.blend -a (4096 samples, ca. 3 h 40 min). Der Render \
             läuft mit Cycles, der Render blockiert die GPU.",
            3,
        );
        assert_eq!(k.len(), 3);
        // early content words win, as in YAKE; function words never appear
        assert!(k.contains(&"blender".to_string()), "{k:?}");
        assert!(
            !k.iter()
                .any(|w| w == "der" || w == "mit" || w == "jetzt" || w == "starte"),
            "{k:?}"
        );
        // German nouns: content words only, each once
        let k = keywords(
            "Der Export ist fertig, der Export liegt im Ordner, Export geprüft.",
            5,
        );
        let mut sorted = k.clone();
        sorted.sort();
        assert_eq!(sorted, ["export", "fertig", "geprüft", "liegt", "ordner"]);
        assert!(keywords("", 3).is_empty(), "no words, no keywords");
        assert!(
            keywords("a an to 12 34", 3).is_empty(),
            "nothing is expected here"
        );
    }
}

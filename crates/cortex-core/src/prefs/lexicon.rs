//! The word lists of 05 §10.2 (preferences) and §11.1 (decisions), and the matcher the lists of
//! §13.1 use as well.
//!
//! A list entry is matched on the normalised text (lower case, NFKC) at word boundaries. A hit
//! inside code, a block quote or quotation marks does not count (05 §8.5 "Zitat/Code"): quoted
//! words are somebody else's. Every hit knows its sentence, as character offsets of the stored
//! text — that sentence is the evidence a candidate keeps.

use crate::lessons::text::{char_slice, Norm};
use regex::Regex;
use std::sync::LazyLock;

/// One entry of a word list.
#[derive(Debug)]
pub struct Entry {
    /// The entry as the spec writes it (`bitte immer`, `let's go with`).
    pub name: &'static str,
    /// What the entry stands for in its list (a strength, a kind, a result).
    pub tag: &'static str,
    re: Regex,
}

/// A word list.
#[derive(Debug, Default)]
pub struct List(Vec<Entry>);

impl List {
    /// Build a list from `(name, tag, pattern)`; the pattern is a regular expression over the
    /// normalised text and is anchored at a word start. An entry whose pattern does not compile is
    /// left out (a unit test compiles every list).
    #[must_use]
    pub fn new(entries: &[(&'static str, &'static str, &str)]) -> Self {
        Self(
            entries
                .iter()
                .filter_map(|(name, tag, pattern)| {
                    Regex::new(&format!(r"(?:^|[^\p{{L}}\p{{N}}])({pattern})"))
                        .ok()
                        .map(|re| Entry { name, tag, re })
                })
                .collect(),
        )
    }

    /// Number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// No entry.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every hit of the list in a text, in the order of the text; one hit per entry and sentence.
    #[must_use]
    pub fn scan(&self, text: &str) -> Vec<Hit> {
        let norm = Norm::new(text);
        let mut out: Vec<Hit> = Vec::new();
        for e in &self.0 {
            for caps in e.re.captures_iter(&norm.text) {
                let Some(m) = caps.get(1) else { continue };
                let (a, b) = (norm.char_at(m.start()), norm.char_at(m.end()));
                if norm.is_masked(a, b) {
                    continue;
                }
                let (sa, sb) = norm.sentence_of(a).unwrap_or((a, b));
                let sentence = norm.origin_range(sa, sb.max(b));
                if out
                    .iter()
                    .any(|h| h.name == e.name && h.sentence == sentence)
                {
                    continue;
                }
                let (start, end) = norm.origin_range(a, b);
                out.push(Hit {
                    name: e.name,
                    tag: e.tag,
                    start,
                    end,
                    sentence,
                    question: norm.slice(sa, sb).trim_end().ends_with('?'),
                });
            }
        }
        out.sort_by_key(|h| (h.start, h.end));
        out
    }
}

/// One place where an entry stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// The entry.
    pub name: &'static str,
    /// Its tag.
    pub tag: &'static str,
    /// Character offsets `[start, end)` of the phrase in the stored text.
    pub start: usize,
    /// See `start`.
    pub end: usize,
    /// Character offsets `[start, end)` of the sentence the phrase stands in.
    pub sentence: (usize, usize),
    /// The sentence is a question.
    pub question: bool,
}

impl Hit {
    /// The sentence, as written.
    #[must_use]
    pub fn sentence_text(&self, text: &str) -> String {
        char_slice(text, self.sentence.0, self.sentence.1)
    }

    /// What follows the phrase in its sentence.
    #[must_use]
    pub fn after(&self, text: &str) -> String {
        char_slice(text, self.end, self.sentence.1)
    }

    /// What stands before the phrase in its sentence.
    #[must_use]
    pub fn before(&self, text: &str) -> String {
        char_slice(text, self.sentence.0, self.start)
    }
}

/// Tag of a preference entry that states a lasting wish by itself.
pub const STRONG: &str = "strong";
/// Tag of a preference entry that is often a wish for the task at hand ("ich will", "I like"): it
/// selects the conversation, but only becomes a candidate without a model when the sentence also
/// says always or never.
pub const WEAK: &str = "weak";

/// 05 §10.2, word for word.
pub static PREFERENCES: LazyLock<List> = LazyLock::new(|| {
    List::new(&[
        ("ich will", WEAK, r"ich will\b"),
        ("ich möchte immer", STRONG, r"ich möchte immer\b"),
        ("ich mag", WEAK, r"ich mag(?: keine?[nrs]?)?\b"),
        ("ich bevorzuge", STRONG, r"ich bevorzuge\b"),
        ("mir ist wichtig", STRONG, r"mir ist wichtig\b"),
        ("bitte immer", STRONG, r"bitte immer\b"),
        ("bitte nie", STRONG, r"bitte nie(?:mals)?\b"),
        ("ich hasse", STRONG, r"ich hasse\b"),
        ("ab jetzt", STRONG, r"ab jetzt\b"),
        ("grundsätzlich", STRONG, r"grundsätzlich\b"),
        ("für mich gilt", STRONG, r"für mich gilt\b"),
        ("i prefer", STRONG, r"i prefer\b"),
        ("i like", WEAK, r"i like\b"),
        ("i hate", STRONG, r"i hate\b"),
        ("i always", STRONG, r"i always\b"),
        ("i never", STRONG, r"i never\b"),
        ("please always", STRONG, r"please always\b"),
        ("please never", STRONG, r"please never\b"),
        ("from now on", STRONG, r"from now on\b"),
        ("going forward", STRONG, r"going forward\b"),
        ("my rule is", STRONG, r"my rule is\b"),
    ])
});

/// The words of 05 §10.3 that make a preference absolute (base 0.9). "ab jetzt" is the German
/// "from now on".
pub static ABSOLUTE: LazyLock<List> = LazyLock::new(|| {
    List::new(&[
        ("immer", "", r"immer\b"),
        ("nie", "", r"nie(?:mals)?\b"),
        ("always", "", r"always\b"),
        ("never", "", r"never\b"),
        ("grundsätzlich", "", r"grundsätzlich\b"),
        ("from now on", "", r"from now on\b"),
        ("ab jetzt", "", r"ab jetzt\b"),
    ])
});

/// The words of 05 §10.4 that say an earlier preference no longer holds.
pub static NO_LONGER: LazyLock<List> = LazyLock::new(|| {
    List::new(&[
        ("nicht mehr", "", r"nicht mehr\b"),
        ("no longer", "", r"no longer\b"),
        ("lieber doch", "", r"(?:lieber doch|doch lieber)\b"),
    ])
});

/// 05 §11.1, word for word (with the unshortened English forms next to the contractions).
pub static DECISIONS: LazyLock<List> = LazyLock::new(|| {
    List::new(&[
        ("wir nehmen", "", r"wir nehmen\b"),
        ("wir machen es mit", "", r"wir machen es mit\b"),
        ("entschieden", "", r"entschieden\b"),
        (
            "ich habe mich entschieden",
            "",
            r"ich hab(?:e|') mich entschieden\b",
        ),
        ("machen wir so", "", r"machen wir so\b"),
        ("bleiben bei", "", r"bleiben bei\b"),
        ("gehen mit", "", r"gehen mit\b"),
        ("final:", "", r"final:"),
        ("beschlossen", "", r"beschlossen\b"),
        ("let's go with", "", r"let'?s go with\b"),
        ("we'll use", "", r"we(?:'ll| will) use\b"),
        ("decided", "", r"decided\b"),
        ("we're going with", "", r"we(?:'re| are) going with\b"),
        ("final answer", "", r"final answer\b"),
        ("sticking with", "", r"sticking with\b"),
        ("the decision is", "", r"the decision is\b"),
    ])
});

/// Does a text say always or never (05 §10.3)?
#[must_use]
pub fn is_absolute(text: &str) -> bool {
    !ABSOLUTE.scan(text).is_empty()
}

/// Does a text take an earlier wish back (05 §10.4)?
#[must_use]
pub fn takes_back(text: &str) -> bool {
    !NO_LONGER.scan(text).is_empty()
}

/// A text reduced to what makes two wordings the same: lower case, NFKC, letters and digits, one
/// blank between words.
#[must_use]
pub fn text_key(text: &str) -> String {
    let norm = Norm::new(text);
    let mut out = String::with_capacity(norm.text.len());
    for word in norm
        .text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &List, text: &str) -> Vec<&'static str> {
        list.scan(text).into_iter().map(|h| h.name).collect()
    }

    #[test]
    fn every_entry_of_the_spec_compiles_and_matches_its_own_wording() {
        // 05 §10.2, in the spec's wording
        let prefs = [
            "ich will",
            "ich möchte immer",
            "ich mag",
            "ich bevorzuge",
            "mir ist wichtig",
            "bitte immer",
            "bitte nie",
            "ich hasse",
            "ab jetzt",
            "grundsätzlich",
            "für mich gilt",
            "I prefer",
            "I like",
            "I hate",
            "I always",
            "I never",
            "please always",
            "please never",
            "from now on",
            "going forward",
            "my rule is",
        ];
        assert_eq!(PREFERENCES.len(), prefs.len());
        for p in prefs {
            let found = names(&PREFERENCES, &format!("also {p} kurze Antworten"));
            assert!(
                found.iter().any(|n| n.eq_ignore_ascii_case(p)),
                "{p}: {found:?}"
            );
        }
        assert_eq!(names(&PREFERENCES, "ich mag keine Emojis"), ["ich mag"]);
        // 05 §11.1
        let decisions = [
            ("wir nehmen", "wir nehmen"),
            ("wir machen es mit", "wir machen es mit"),
            ("entschieden", "entschieden"),
            ("ich habe mich entschieden", "ich habe mich entschieden"),
            ("machen wir so", "machen wir so"),
            ("bleiben bei", "bleiben bei"),
            ("gehen mit", "gehen mit"),
            ("final:", "final:"),
            ("beschlossen", "beschlossen"),
            ("let's go with", "let's go with"),
            ("we'll use", "we'll use"),
            ("decided", "decided"),
            ("we're going with", "we're going with"),
            ("final answer", "final answer"),
            ("sticking with", "sticking with"),
            ("the decision is", "the decision is"),
        ];
        assert_eq!(DECISIONS.len(), decisions.len());
        for (name, wording) in decisions {
            let found = names(&DECISIONS, &format!("ok, {wording} sqlite"));
            assert!(found.contains(&name), "{wording}: {found:?}");
        }
        // typographic apostrophe, capitals
        assert_eq!(
            names(&DECISIONS, "Let\u{2019}s go with Tauri."),
            ["let's go with"]
        );
        assert_eq!(names(&DECISIONS, "We will use pnpm"), ["we'll use"]);
    }

    #[test]
    fn a_hit_knows_its_sentence_and_quoted_words_do_not_count() {
        let text =
            "nein. und antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe";
        let hits = PREFERENCES.scan(text);
        assert_eq!(hits.len(), 1);
        let h = &hits[0];
        assert_eq!((h.name, h.tag, h.question), ("bitte immer", STRONG, false));
        assert_eq!(char_slice(text, h.start, h.end), "bitte immer");
        assert_eq!(
            h.sentence_text(text),
            "und antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe"
        );
        assert_eq!(h.before(text), "und antworte mir ");
        assert!(h.after(text).starts_with(" auf deutsch"));
        // words of somebody else, code, and words inside other words
        assert_eq!(
            PREFERENCES
                .scan("der kunde schrieb \"bitte immer mit logo\"")
                .len(),
            0
        );
        assert_eq!(PREFERENCES.scan("`from now on` is a flag").len(), 0);
        assert_eq!(DECISIONS.scan("das ist unentschieden").len(), 0);
        assert!(PREFERENCES.scan("was heisst grundsätzlich?")[0].question);
        assert!(is_absolute("frag IMMER vorher") && !is_absolute("frag vorher"));
        assert!(takes_back("ich will das nicht mehr") && takes_back("doch lieber englisch"));
        assert_eq!(
            text_key("  Bitte IMMER auf Deutsch!  "),
            "bitte immer auf deutsch"
        );
    }
}

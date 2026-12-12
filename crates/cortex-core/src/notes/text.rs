//! Text helpers of the notes step: the strict quote check of 05 §12.2 (exact or normalised, never
//! fuzzy), sentences, a small `TextRank`, dates as a note shows them, slugs.

use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization as _;

/// Shortest sentence that can stand as a statement.
pub const SENTENCE_MIN: usize = 20;
/// Longest sentence that can stand as a statement and as its own quote (quotes: at most 200).
pub const SENTENCE_MAX: usize = 200;

/// A note body as it is stored and sealed: `norm_seal_v1` (03 §4.1) — no BOM, LF line ends, NFC, no
/// white space at the end — and no empty lines at the start.
#[must_use]
pub fn norm_body(text: &str) -> String {
    let t = cortex_verify::hash::normalize(text).replace('\u{0}', "");
    t.trim_end().trim_start_matches('\n').to_string()
}

/// `SHA-256` of a normalised body (`note_versions.body_hash`, `notes.file_hash`).
#[must_use]
pub fn body_hash(body: &str) -> [u8; 32] {
    Sha256::digest(norm_body(body).as_bytes()).into()
}

fn straight(c: char) -> char {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}' | '\u{2032}' => '\'',
        '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{201f}' | '\u{00ab}' | '\u{00bb}'
        | '\u{2033}' => '"',
        other => other,
    }
}

/// Normalised characters of a text (NFKC, runs of white space as one blank, typographic quotes
/// straight, lower case) and, for each of them, the index of the character it came from.
fn normalise(text: &str) -> (Vec<char>, Vec<usize>) {
    let mut out = Vec::new();
    let mut origin = Vec::new();
    let mut blank = true;
    for (i, c) in text.chars().enumerate() {
        for n in std::iter::once(c).nfkc() {
            if n.is_whitespace() {
                if !blank {
                    out.push(' ');
                    origin.push(i);
                    blank = true;
                }
                continue;
            }
            blank = false;
            for l in straight(n).to_lowercase() {
                out.push(l);
                origin.push(i);
            }
        }
    }
    if out.last() == Some(&' ') {
        out.pop();
        origin.pop();
    }
    (out, origin)
}

/// A text reduced to what makes two statements "the same text" (the comparison of 05 §12.8).
#[must_use]
pub fn same_key(text: &str) -> String {
    normalise(text).0.into_iter().collect()
}

/// Where a quote stands in a record text, as character offsets `[start, end)`: word for word, or
/// after the normalisation of 05 §3.3 steps 1–2. Never by similarity: a note shows a quote as the
/// person's own words (05 §12.2).
#[must_use]
pub fn find_strict(quote: &str, text: &str) -> Option<(usize, usize)> {
    if quote.trim().is_empty() {
        return None;
    }
    if let Some(b) = text.find(quote) {
        let start = text[..b].chars().count();
        return Some((start, start + quote.chars().count()));
    }
    let (hay, origin) = normalise(text);
    let (needle, _) = normalise(quote);
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let at = hay.windows(needle.len()).position(|w| w == needle)?;
    let last = *origin.get(at + needle.len() - 1)?;
    Some((*origin.get(at)?, last + 1))
}

/// The characters `[start, end)` of a text.
#[must_use]
pub fn slice_chars(text: &str, start: usize, end: usize) -> String {
    text.chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

/// Sentences of a text as character ranges `[start, end)`, without the white space around them.
/// A sentence ends at `.`, `!`, `?` followed by white space, or at a line break.
#[must_use]
pub fn sentences(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    let mut push = |from: usize, to: usize| {
        let mut a = from;
        let mut b = to;
        while a < b && chars[a].is_whitespace() {
            a += 1;
        }
        while b > a && chars[b - 1].is_whitespace() {
            b -= 1;
        }
        if b > a {
            out.push((a, b));
        }
    };
    for (i, c) in chars.iter().enumerate() {
        let ends = match c {
            '\n' => true,
            '.' | '!' | '?' => chars.get(i + 1).is_none_or(|n| n.is_whitespace()),
            _ => false,
        };
        if ends {
            push(start, i + 1);
            start = i + 1;
        }
    }
    push(start, chars.len());
    out
}

/// Lower-case words of a text (letters and digits), for overlap measures.
#[must_use]
pub fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(str::to_lowercase)
        .collect()
}

/// May this sentence stand as a statement that quotes itself?
#[must_use]
pub fn quotable(sentence: &str) -> bool {
    let n = sentence.chars().count();
    (SENTENCE_MIN..=SENTENCE_MAX).contains(&n)
        && words(sentence).len() >= 4
        && !sentence.contains('\n')
        && !sentence.starts_with(['#', '|', '`', '<', '{', '['])
}

/// `TextRank` over sentences: similarity is the number of shared words over the sum of the logs of
/// both lengths; thirty rounds with damping 0.85. Returns one score per sentence.
#[must_use]
pub fn textrank(sentences: &[&str]) -> Vec<f64> {
    let n = sentences.len();
    if n == 0 {
        return Vec::new();
    }
    let bags: Vec<BTreeSet<String>> = sentences.iter().map(|s| words(s)).collect();
    // word -> sentences, so only pairs that share a word are looked at
    let mut by_word: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, bag) in bags.iter().enumerate() {
        for w in bag {
            by_word.entry(w.as_str()).or_default().push(i);
        }
    }
    let mut shared: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for list in by_word.values() {
        for (k, a) in list.iter().enumerate() {
            for b in &list[k + 1..] {
                *shared.entry((*a, *b)).or_default() += 1;
            }
        }
    }
    let len_log = |i: usize| -> f64 {
        let l = u32::try_from(bags[i].len()).unwrap_or(u32::MAX);
        f64::from(l.max(2)).ln()
    };
    let mut edges: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    let mut out_sum = vec![0.0_f64; n];
    for ((a, b), count) in &shared {
        let w = f64::from(*count) / (len_log(*a) + len_log(*b));
        edges[*a].push((*b, w));
        edges[*b].push((*a, w));
        out_sum[*a] += w;
        out_sum[*b] += w;
    }
    let mut score = vec![1.0_f64; n];
    for _ in 0..30 {
        let mut next = vec![0.15_f64; n];
        for (i, list) in edges.iter().enumerate() {
            for (j, w) in list {
                if out_sum[*j] > 0.0 {
                    next[i] += 0.85 * w / out_sum[*j] * score[*j];
                }
            }
        }
        score = next;
    }
    score
}

/// Civil date `(year, month, day)` of a moment at an offset in minutes.
#[must_use]
pub fn civil(ms: i64, tz_min: i64) -> (i64, u32, u32) {
    let days = (ms + tz_min * 60_000).div_euclid(86_400_000);
    // days since 1970-01-01 to a civil date (proleptic Gregorian)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A date as a note shows it: "14 December 2020" (English, no leading zero).
#[must_use]
pub fn long_date(ms: i64, tz_min: i64) -> String {
    let (y, m, d) = civil(ms, tz_min);
    let name = MONTHS
        .get(usize::try_from(m).unwrap_or(1).saturating_sub(1))
        .copied()
        .unwrap_or("January");
    format!("{d} {name} {y}")
}

/// A date as `YYYY-MM-DD`.
#[must_use]
pub fn iso_day(ms: i64, tz_min: i64) -> String {
    let (y, m, d) = civil(ms, tz_min);
    format!("{y:04}-{m:02}-{d:02}")
}

/// A name as a path part or slug: lower case, letters and digits, single hyphens.
#[must_use]
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
    {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_matches('-');
    let cut: String = out.chars().take(60).collect();
    let cut = cut.trim_matches('-');
    if cut.is_empty() {
        "note".to_string()
    } else {
        cut.to_string()
    }
}

/// A text cut to `max` characters, with an ellipsis when something was cut.
#[must_use]
pub fn clip(text: &str, max: usize) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        return one_line;
    }
    let mut cut: String = one_line.chars().take(max.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('\u{2026}');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_quotes_are_exact_or_normalised_never_similar() {
        let text = "Nein, nimm  Tauri, nicht „Electron“. Electron ist zu fett.";
        assert_eq!(find_strict("nimm  Tauri", text), Some((6, 17)));
        // white space, typographic quotes and case are normalised
        let (a, b) = find_strict("nimm tauri, nicht \"electron\"", text).unwrap();
        assert_eq!(slice_chars(text, a, b), "nimm  Tauri, nicht „Electron“");
        // one wrong letter: not a quote (the fuzzy step of 05 §3.3 does not apply to notes)
        assert_eq!(find_strict("nimm Tauri, nicht Elektron", text), None);
        assert_eq!(find_strict("   ", text), None);
    }

    #[test]
    fn sentences_and_their_offsets() {
        let text = "Wir nehmen Tauri 2. Electron ist zu fett!\nNoch offen: Signierung";
        let s: Vec<String> = sentences(text)
            .into_iter()
            .map(|(a, b)| slice_chars(text, a, b))
            .collect();
        assert_eq!(
            s,
            [
                "Wir nehmen Tauri 2.",
                "Electron ist zu fett!",
                "Noch offen: Signierung"
            ]
        );
        // a version number does not end a sentence
        assert_eq!(sentences("Version 2.1 ist da.").len(), 1);
    }

    #[test]
    fn textrank_prefers_the_sentence_the_others_talk_about() {
        let s = [
            "Der Render der Drift Szene dauert in Blender zu lange.",
            "Blender Render der Szene bitte nur nachts starten.",
            "Die Drift Szene braucht in Blender weniger Samples.",
            "Morgen kaufe ich Brot und Milch beim Laden.",
        ];
        let r = textrank(&s);
        assert!(r[0] > r[3] && r[1] > r[3] && r[2] > r[3]);
        assert_eq!(textrank(&[]), Vec::<f64>::new());
    }

    #[test]
    fn dates_as_a_note_shows_them() {
        // 2026-11-30 23:30 UTC is 1 December in Zurich
        let ms = 1_796_081_400_000;
        assert_eq!(iso_day(ms, 0), "2026-11-30");
        assert_eq!(long_date(ms, 60), "1 December 2026");
        assert_eq!(long_date(0, 0), "1 January 1970");
        assert_eq!(iso_day(951_782_400_000, 0), "2000-02-29");
    }

    #[test]
    fn slugs_bodies_and_clips() {
        assert_eq!(slug("Tauri vs. Electron"), "tauri-vs-electron");
        assert_eq!(slug("Zürich – Büro"), "zurich-buro");
        assert_eq!(slug("///"), "note");
        assert_eq!(norm_body("\n\n# A\r\nb  \n\n"), "# A\nb");
        assert_eq!(body_hash("# A\nb\n"), body_hash("# A\nb"));
        assert_eq!(clip("a  b\nc", 10), "a b c");
        assert_eq!(clip("abcdefghij", 5), "abcd\u{2026}");
        assert!(quotable("Wir bleiben bei SQLite mit SQLCipher."));
        assert!(!quotable("ok danke"));
    }
}

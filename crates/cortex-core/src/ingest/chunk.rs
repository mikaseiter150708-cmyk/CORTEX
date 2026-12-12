//! Chunking (04 §5): chunks are the unit of embeddings. Target 512 tokens, minimum 300 (unless the record
//! is shorter), hard maximum 800, 64 tokens of overlap taken from the end of the previous chunk at a
//! sentence boundary (at most 96). A record of at most 800 tokens is exactly one chunk.
//!
//! The split hierarchy — the first level that divides a too-long part wins, parts still too long go to
//! the next level: Markdown headings, fenced code blocks as units, paragraphs (blank lines), list items
//! and code definition lines, sentences, hard cut at a word boundary. Parts under 300 tokens merge with
//! their neighbour while the sum stays within 800. Placeholders (`‹secret:type›`, `[binary data: …]`)
//! are never cut.
//!
//! Pure: text in, character ranges out. Storing chunks and the job around it live elsewhere.
use unicode_segmentation::UnicodeSegmentation as _;

/// Target size in tokens.
pub const TARGET: usize = 512;
/// Minimum size in tokens (unless the record itself is shorter).
pub const MIN: usize = 300;
/// Hard maximum in tokens.
pub const MAX: usize = 800;
/// Overlap in tokens, taken from the end of the previous chunk.
pub const OVERLAP: usize = 64;
/// Upper bound of the overlap when it is aligned to a sentence boundary.
pub const OVERLAP_MAX: usize = 96;
/// Records shorter than this get a chunk but no embedding (`ok`, `ja`).
pub const MIN_EMBED: usize = 4;

/// Counts tokens the way the embedding model does.
pub trait Tokens {
    /// Number of tokens of `text`.
    fn count(&self, text: &str) -> usize;
}

/// `cl100k_base`, the fallback tokenizer of 04 §5 when the embedding model brings none.
pub struct Cl100k(tiktoken_rs::CoreBPE);

impl Cl100k {
    /// Load the encoder (a few hundred milliseconds; keep one per process).
    pub fn new() -> crate::Result<Self> {
        tiktoken_rs::cl100k_base()
            .map(Cl100k)
            .map_err(|e| crate::Error::Invalid(format!("tokenizer: {e}")))
    }
}

impl Tokens for Cl100k {
    fn count(&self, text: &str) -> usize {
        self.0.encode_ordinary(text).len()
    }
}

/// One chunk of a record's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// 0-based index within the record.
    pub idx: u32,
    /// First character (not byte) of the chunk in the record text, including its overlap.
    pub start_char: usize,
    /// One past the last character.
    pub end_char: usize,
    /// Tokens of the chunk text, overlap included.
    pub token_count: usize,
    /// Too short to embed (`embed_status = 'skipped'`).
    pub skipped_short: bool,
}

/// Byte ranges of fenced code blocks (three backticks or three tildes), fence lines included.
fn fences(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, &str)> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        let mark = if t.starts_with("```") {
            Some("```")
        } else if t.starts_with("~~~") {
            Some("~~~")
        } else {
            None
        };
        match (open, mark) {
            (None, Some(m)) => open = Some((at, m)),
            (Some((start, m)), Some(n)) if m == n => {
                out.push((start, at + line.len()));
                open = None;
            }
            _ => {}
        }
        at += line.len();
    }
    if let Some((start, _)) = open {
        out.push((start, text.len())); // an unclosed fence runs to the end
    }
    out
}

/// Byte ranges of placeholders that count as one word.
fn placeholders(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (open, close) in [("\u{2039}secret:", "\u{203a}"), ("[binary data:", "]")] {
        let mut from = 0;
        while let Some(i) = text[from..].find(open) {
            let start = from + i;
            match text[start..].find(close) {
                Some(j) => {
                    let end = start + j + close.len();
                    out.push((start, end));
                    from = end;
                }
                None => break,
            }
        }
    }
    out
}

struct Cx<'a> {
    text: &'a str,
    tok: &'a dyn Tokens,
    fences: Vec<(usize, usize)>,
    holds: Vec<(usize, usize)>,
}

impl Cx<'_> {
    fn count(&self, a: usize, b: usize) -> usize {
        self.tok.count(&self.text[a..b])
    }

    /// The fence strictly containing `pos` (a split there would cut a code block), unless the segment
    /// `[a, b)` lies inside that fence itself (then the block is what is being divided).
    fn in_fence(&self, pos: usize, a: usize, b: usize) -> bool {
        self.fences
            .iter()
            .any(|&(s, e)| pos > s && pos < e && !(a >= s && b <= e))
    }

    /// Line starts in `[a, b)` (excluding `a`) for which `pred(line)` holds.
    fn line_starts(&self, a: usize, b: usize, pred: impl Fn(&str) -> bool) -> Vec<usize> {
        let mut out = Vec::new();
        let mut at = a;
        for line in self.text[a..b].split_inclusive('\n') {
            if at > a && pred(line) {
                out.push(at);
            }
            at += line.len();
        }
        out
    }

    /// Split points of `[a, b)` at `level` (1–5), in byte offsets strictly inside the segment.
    fn points(&self, a: usize, b: usize, level: u8) -> Vec<usize> {
        let keep = |v: Vec<usize>| -> Vec<usize> {
            v.into_iter()
                .filter(|&p| p > a && p < b && !self.in_fence(p, a, b))
                .collect()
        };
        match level {
            // Markdown headings
            1 => keep(self.line_starts(a, b, |l| {
                let h = l.bytes().take_while(|c| *c == b'#').count();
                (1..=6).contains(&h) && l.as_bytes().get(h) == Some(&b' ')
            })),
            // fenced code blocks as units: a point before and after each block
            2 => {
                let mut v = Vec::new();
                for &(s, e) in &self.fences {
                    if s > a && s < b {
                        v.push(s);
                    }
                    if e > a && e < b {
                        v.push(e);
                    }
                }
                v.sort_unstable();
                v.dedup();
                v
            }
            // paragraphs: the line after a blank line
            3 => {
                let mut v = Vec::new();
                let mut at = a;
                let mut blank = false;
                for line in self.text[a..b].split_inclusive('\n') {
                    let is_blank = line.trim().is_empty();
                    if blank && !is_blank {
                        v.push(at);
                    }
                    blank = is_blank;
                    at += line.len();
                }
                keep(v)
            }
            // list items and code definition lines
            4 => keep(self.line_starts(a, b, |l| {
                let t = l.trim_start();
                let list = t.starts_with("- ")
                    || t.starts_with("* ")
                    || t.starts_with("+ ")
                    || t.split_once(". ").is_some_and(|(n, _)| {
                        !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())
                    });
                let def = ["fn ", "def ", "class ", "function ", "pub ", "export "]
                    .iter()
                    .any(|k| t.starts_with(k));
                list || def
            })),
            // sentences
            _ => {
                let mut v = Vec::new();
                for (i, _) in self.text[a..b].split_sentence_bound_indices() {
                    v.push(a + i);
                }
                keep(v).into_iter().filter(|&p| !self.in_hold(p)).collect()
            }
        }
    }

    fn in_hold(&self, pos: usize) -> bool {
        self.holds.iter().any(|&(s, e)| pos > s && pos < e)
    }

    /// Pieces of `[a, b)` of at most `MAX` tokens each, in order.
    fn split(&self, a: usize, b: usize, level: u8, out: &mut Vec<(usize, usize)>) {
        if a >= b {
            return;
        }
        if self.count(a, b) <= MAX {
            out.push((a, b));
            return;
        }
        for lv in level..=5 {
            let pts = self.points(a, b, lv);
            if pts.is_empty() {
                continue;
            }
            let mut from = a;
            for p in pts.into_iter().chain(std::iter::once(b)) {
                self.split(from, p, lv + 1, out);
                from = p;
            }
            return;
        }
        self.hard_cut(a, b, out);
    }

    /// Level 6: cut after at most `MAX` tokens at the last word boundary; placeholders stay whole.
    fn hard_cut(&self, a: usize, b: usize, out: &mut Vec<(usize, usize)>) {
        // word starts (after whitespace), never inside a placeholder
        let mut starts: Vec<usize> = Vec::new();
        let mut prev_ws = false;
        for (i, ch) in self.text[a..b].char_indices() {
            let p = a + i;
            if prev_ws && !ch.is_whitespace() && !self.in_hold(p) {
                starts.push(p);
            }
            prev_ws = ch.is_whitespace();
        }
        starts.push(b);
        let mut from = a;
        let mut last_ok = a;
        for &p in &starts {
            if self.count(from, p) > MAX {
                if last_ok > from {
                    out.push((from, last_ok));
                    from = last_ok;
                } else {
                    // one word longer than MAX tokens: cut it by characters
                    let mut end = from;
                    for (i, ch) in self.text[from..p].char_indices() {
                        let q = from + i + ch.len_utf8();
                        if self.count(from, q) > MAX {
                            break;
                        }
                        end = q;
                    }
                    let end = if end == from { p } else { end };
                    out.push((from, end));
                    from = end;
                }
            }
            last_ok = p;
        }
        if from < b {
            if self.count(from, b) <= MAX {
                out.push((from, b));
            } else {
                self.hard_cut_tail(from, b, out);
            }
        }
    }

    fn hard_cut_tail(&self, a: usize, b: usize, out: &mut Vec<(usize, usize)>) {
        let mut from = a;
        while from < b {
            let mut end = from;
            for (i, ch) in self.text[from..b].char_indices() {
                let q = from + i + ch.len_utf8();
                if self.count(from, q) > MAX {
                    break;
                }
                end = q;
            }
            let end = if end == from { b } else { end };
            out.push((from, end));
            from = end;
        }
    }

    /// Start of the overlap for a chunk beginning at `start`: whole sentences from the end of the previous
    /// chunk `[pa, start)` adding up to at least `OVERLAP` tokens and at most `OVERLAP_MAX`; if the last
    /// sentence alone is longer, the last `OVERLAP` tokens at a word boundary.
    fn overlap_start(&self, pa: usize, start: usize) -> usize {
        let mut bounds: Vec<usize> = self.text[pa..start]
            .split_sentence_bound_indices()
            .map(|(i, _)| pa + i)
            .collect();
        bounds.retain(|&p| !self.in_hold(p));
        let mut best = start;
        for &p in bounds.iter().rev() {
            let n = self.count(p, start);
            if n > OVERLAP_MAX {
                break;
            }
            best = p;
            if n >= OVERLAP {
                return best;
            }
        }
        if best < start && self.count(best, start) >= OVERLAP / 2 {
            return best;
        }
        // word boundary giving about OVERLAP tokens
        let mut cut = start;
        let mut prev_ws = true;
        let words: Vec<usize> = self.text[pa..start]
            .char_indices()
            .filter_map(|(i, ch)| {
                let is_start = prev_ws && !ch.is_whitespace();
                prev_ws = ch.is_whitespace();
                is_start.then_some(pa + i)
            })
            .filter(|&p| !self.in_hold(p))
            .collect();
        for &p in words.iter().rev() {
            if self.count(p, start) > OVERLAP {
                break;
            }
            cut = p;
        }
        cut
    }
}

/// Chunk a record's text. Offsets are in characters, as SQLite's `substr` counts them.
pub fn chunk(text: &str, tok: &dyn Tokens) -> Vec<Chunk> {
    let total = tok.count(text);
    let chars = text.chars().count();
    if chars == 0 {
        return Vec::new();
    }
    if total <= MAX {
        return vec![Chunk {
            idx: 0,
            start_char: 0,
            end_char: chars,
            token_count: total,
            skipped_short: total < MIN_EMBED,
        }];
    }
    let cx = Cx {
        text,
        tok,
        fences: fences(text),
        holds: placeholders(text),
    };
    let mut pieces = Vec::new();
    cx.split(0, text.len(), 1, &mut pieces);

    // merge towards the target: a part under MIN always takes its neighbour while the sum fits; a part
    // under the target takes the next one when that brings it closer to the target
    let mut merged: Vec<(usize, usize, usize)> = Vec::new(); // (a, b, tokens)
    for (a, b) in pieces {
        let n = cx.count(a, b);
        match merged.last_mut() {
            Some(last) => {
                let sum = cx.count(last.0, b);
                let closer = sum.abs_diff(TARGET) < last.2.abs_diff(TARGET);
                if sum <= MAX && (last.2 < MIN || n < MIN && closer || closer && last.2 < TARGET) {
                    last.1 = b;
                    last.2 = sum;
                } else {
                    merged.push((a, b, n));
                }
            }
            None => merged.push((a, b, n)),
        }
    }
    // a short tail joins the chunk before it when that fits
    if merged.len() >= 2 {
        let last = merged[merged.len() - 1];
        let prev = merged[merged.len() - 2];
        if last.2 < MIN {
            let sum = cx.count(prev.0, last.1);
            if sum <= MAX {
                merged.pop();
                if let Some(p) = merged.last_mut() {
                    p.1 = last.1;
                    p.2 = sum;
                }
            }
        }
    }

    // overlap, then character offsets
    let mut byte_to_char = vec![0_usize; text.len() + 1];
    let mut c = 0;
    for (i, ch) in text.char_indices() {
        for k in 0..ch.len_utf8() {
            byte_to_char[i + k] = c;
        }
        c += 1;
    }
    byte_to_char[text.len()] = c;

    let mut out = Vec::with_capacity(merged.len());
    for (k, &(a, b, _)) in merged.iter().enumerate() {
        let mut start = a;
        if k > 0 {
            let prev_a = merged[k - 1].0;
            let s = cx.overlap_start(prev_a, a);
            // the overlap must not push the chunk over the hard maximum
            if cx.count(s, b) <= MAX {
                start = s;
            }
        }
        let tokens = cx.count(start, b);
        out.push(Chunk {
            idx: u32::try_from(k).unwrap_or(u32::MAX),
            start_char: byte_to_char[start],
            end_char: byte_to_char[b],
            token_count: tokens,
            skipped_short: false,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One token per whitespace-separated word: sizes in the tests are exact.
    struct Words;
    impl Tokens for Words {
        fn count(&self, text: &str) -> usize {
            text.split_whitespace().count()
        }
    }

    fn words(n: usize, w: &str) -> String {
        vec![w; n].join(" ")
    }

    fn text_of(text: &str, c: &Chunk) -> String {
        text.chars()
            .skip(c.start_char)
            .take(c.end_char - c.start_char)
            .collect()
    }

    #[test]
    fn short_record_is_one_chunk_without_overlap() {
        let t = words(800, "a");
        let c = chunk(&t, &Words);
        assert_eq!(c.len(), 1);
        assert_eq!(
            (c[0].start_char, c[0].end_char, c[0].token_count),
            (0, t.chars().count(), 800)
        );
        assert!(!c[0].skipped_short);
    }

    #[test]
    fn tiny_record_gets_a_chunk_but_no_embedding() {
        let c = chunk("ok", &Words);
        assert_eq!(c.len(), 1);
        assert!(c[0].skipped_short);
        assert_eq!(chunk("", &Words).len(), 0);
    }

    /// The example of 04 §5: intro 120, code block 900 (480 + 420 at a blank line), explanation 1,130
    /// (two paragraphs) → four chunks, all within 300–800.
    #[test]
    fn spec_example_gives_four_chunks() {
        // the fence lines count as words too: 478 + fence = 479 … keep the parts close to the example
        let code = format!("```\n{}\n\n{}\n```", words(479, "c"), words(419, "d"));
        let expl = format!("{}.\n\n{}.", words(560, "e"), words(570, "f"));
        let t = format!("{}\n\n{}\n\n{}", words(120, "i"), code, expl);
        let c = chunk(&t, &Words);
        assert_eq!(c.len(), 4, "{c:?}");
        for ch in &c {
            assert!((MIN..=MAX).contains(&ch.token_count), "{ch:?}");
        }
        // chunk 0 = intro + first code part, no overlap
        assert_eq!(c[0].start_char, 0);
        assert_eq!(c[0].token_count, 600);
        // later chunks begin inside the previous one (overlap) and never before its start
        for k in 1..c.len() {
            assert!(
                c[k].start_char < c[k - 1].end_char,
                "chunk {k} has no overlap: {c:?}"
            );
            assert!(c[k].start_char > c[k - 1].start_char);
            assert_eq!(c[k].idx as usize, k);
        }
        // the whole text is covered
        assert_eq!(c[c.len() - 1].end_char, t.chars().count());
    }

    #[test]
    fn headings_win_over_paragraphs() {
        let t = format!(
            "# One\n{}\n\n{}\n# Two\n{}",
            words(300, "a"),
            words(300, "b"),
            words(500, "c")
        );
        let c = chunk(&t, &Words);
        assert_eq!(c.len(), 2, "{c:?}");
        assert!(text_of(&t, &c[0]).starts_with("# One"));
        assert!(text_of(&t, &c[1]).contains("# Two"));
    }

    #[test]
    fn overlap_is_whole_sentences_within_bounds() {
        // real sentences: a capital after the full stop (UAX #29 sees no break before a lower-case letter)
        let sentence = |w: &str| format!("{} {}.", w.to_uppercase(), words(19, w));
        let para = |w: &str| (0..25).map(|_| sentence(w)).collect::<Vec<_>>().join(" "); // 500 tokens
        let t = format!("{}\n\n{}\n\n{}", para("a"), para("b"), para("c"));
        let c = chunk(&t, &Words);
        assert_eq!(c.len(), 3, "{c:?}");
        let own = 500;
        for k in 1..c.len() {
            let ov = c[k].token_count - own;
            assert!(
                (OVERLAP..=OVERLAP_MAX).contains(&ov),
                "overlap {ov} in {c:?}"
            );
            // starts at a sentence start of the previous paragraph
            let lead = if k == 1 { "A a a" } else { "B b b" };
            assert!(
                text_of(&t, &c[k]).starts_with(lead),
                "{:.40}",
                text_of(&t, &c[k])
            );
        }
    }

    #[test]
    fn code_block_within_the_maximum_is_never_divided() {
        let code = format!("```\n{}\n\n{}\n```", words(300, "x"), words(300, "y"));
        let t = format!("{}\n\n{}\n\n{}", words(400, "a"), code, words(400, "b"));
        let c = chunk(&t, &Words);
        // the block (602 tokens) is one unit: some chunk contains both of its halves
        assert!(c.iter().any(|ch| {
            let s = text_of(&t, ch);
            s.contains("x x") && s.contains("y y") && s.matches("```").count() == 2
        }));
        for ch in &c {
            assert!(ch.token_count <= MAX, "{ch:?}");
        }
    }

    #[test]
    fn hard_cut_keeps_placeholders_whole_and_respects_the_maximum() {
        // one endless "sentence" without punctuation, a placeholder near the cut
        let mut parts = vec![words(795, "w")];
        parts.push("\u{2039}secret:api key\u{203a}".to_string()); // two "words" by whitespace, one unit
        parts.push(words(900, "v"));
        let t = parts.join(" ");
        let c = chunk(&t, &Words);
        assert!(c.len() >= 2);
        for ch in &c {
            assert!(ch.token_count <= MAX, "{ch:?}");
            let s = text_of(&t, ch);
            assert_eq!(
                s.matches('\u{2039}').count(),
                s.matches('\u{203a}').count(),
                "placeholder cut: {s:.60}"
            );
        }
        assert_eq!(c[c.len() - 1].end_char, t.chars().count());
    }

    #[test]
    fn offsets_are_characters_not_bytes() {
        let t = format!("{}\n\n{}", words(500, "ä"), words(500, "ö"));
        let c = chunk(&t, &Words);
        assert_eq!(c[c.len() - 1].end_char, t.chars().count());
        assert!(t.len() > t.chars().count());
        assert!(text_of(&t, &c[1]).ends_with('ö'));
    }

    #[test]
    fn cl100k_counts_like_the_reference() {
        let tok = Cl100k::new().expect("encoder");
        assert_eq!(tok.count("hello world"), 2);
        assert_eq!(tok.count(""), 0);
    }
}

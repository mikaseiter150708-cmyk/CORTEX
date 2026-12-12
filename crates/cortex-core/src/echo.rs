//! The echo rule (spec 25 §6, 04 §7.2): a `<cortex_memory …>` block inside a message of the person is
//! machine output that came back — pasted from a carry over, injected by an extension, copied out
//! of an answer. It must never confirm itself: such a passage is a span `author = machine`, reason
//! `cortex_memory_echo` (with `meta.recall_id` when the block names one), and every derivation
//! (lessons, preferences, decisions, facts, directions, dead ends, classification and their counts)
//! reads the text with those passages blanked.
//!
//! The rule works for every importer and the extension alike, because it sits where all of them
//! meet: [`crate::record::write_record`] writes the spans, and the loaders of the derivation steps
//! call [`blank`]. Blanking keeps every character offset (each character of a passage becomes a
//! space, line breaks stay), so quote offsets of the steps still point into the stored text.
//!
//! Detection is plain text, no model: an opening tag `<cortex_memory` followed by a space or `>`,
//! up to and including the next `</cortex_memory>`; a block whose closing tag is missing (cut when
//! pasted) runs to the end of the message.

use crate::error::Result;
use rusqlite::{params, Connection};
use std::borrow::Cow;

/// `authorship_spans.reason` of an echoed block.
pub const REASON: &str = "cortex_memory_echo";
const OPEN: &str = "<cortex_memory";
const CLOSE: &str = "</cortex_memory>";

/// One echoed block: character offsets `[start, end)` of the stored text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Echo {
    /// First character of the opening tag.
    pub start: usize,
    /// One past the last character of the closing tag (or the text's length).
    pub end: usize,
    /// `recall_id="rcl_…"` of the opening tag, when it has one.
    pub recall_id: Option<String>,
}

/// Every echoed block of `text`, in order.
#[must_use]
pub fn find(text: &str) -> Vec<Echo> {
    if !text.contains(OPEN) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut from = 0usize; // byte offset
    while let Some(rel) = text[from..].find(OPEN) {
        let at = from + rel;
        let after = text[at + OPEN.len()..].chars().next();
        if !matches!(after, Some(' ' | '>' | '\n' | '\t' | '\r')) {
            from = at + OPEN.len();
            continue;
        }
        let tag_end = text[at..].find('>').map(|i| at + i);
        let recall_id = tag_end.and_then(|e| attr(&text[at..e], "recall_id"));
        let end = text[at..]
            .find(CLOSE)
            .map_or(text.len(), |i| at + i + CLOSE.len());
        out.push(Echo {
            start: text[..at].chars().count(),
            end: text[..end].chars().count(),
            recall_id,
        });
        from = end;
        if from >= text.len() {
            break;
        }
    }
    out
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let i = tag.find(&key)? + key.len();
    let j = tag[i..].find('"')?;
    let v = &tag[i..i + j];
    (!v.is_empty()).then(|| v.to_string())
}

/// The text a derivation may read: every echoed block blanked (spaces, line breaks kept), so
/// character offsets stay the same. Text without a block comes back as it is.
#[must_use]
pub fn blank(text: &str) -> Cow<'_, str> {
    let spans = find(text);
    if spans.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut k = 0;
    for (i, c) in text.chars().enumerate() {
        while k < spans.len() && i >= spans[k].end {
            k += 1;
        }
        let inside = spans.get(k).is_some_and(|s| i >= s.start && i < s.end);
        out.push(if inside && c != '\n' { ' ' } else { c });
    }
    Cow::Owned(out)
}

/// [`blank`] for an owned text (the row mappers of the derivation loaders).
#[must_use]
pub fn blanked(text: String) -> String {
    match blank(&text) {
        Cow::Borrowed(_) => text,
        Cow::Owned(s) => s,
    }
}

/// The person's own words of a text: the echoed blocks cut out and the rest trimmed (carry over's
/// LAST WORDS quote the person, never a block that came back).
#[must_use]
pub fn without(text: &str) -> String {
    let spans = find(text);
    if spans.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut k = 0;
    for (i, c) in text.chars().enumerate() {
        while k < spans.len() && i >= spans[k].end {
            k += 1;
        }
        if !spans.get(k).is_some_and(|s| i >= s.start && i < s.end) {
            out.push(c);
        }
    }
    out.trim().to_string()
}

/// Write the spans of a new record of the person (`speaker = user`). Called by
/// [`crate::record::write_record`] inside its transaction; a record without a block writes nothing.
pub fn store_spans(conn: &Connection, record_id: &str, text: &str) -> Result<usize> {
    let spans = find(text);
    for s in &spans {
        let meta = s.recall_id.as_ref().map_or_else(
            || "{}".to_string(),
            |r| serde_json::json!({ "recall_id": r }).to_string(),
        );
        conn.execute(
            "INSERT OR IGNORE INTO authorship_spans(record_id, start_char, end_char, author, reason, created_by, meta) \
             VALUES (?1, ?2, ?3, 'machine', ?4, 'rules', ?5)",
            params![
                record_id,
                i64::try_from(s.start).unwrap_or(i64::MAX),
                i64::try_from(s.end).unwrap_or(i64::MAX),
                REASON,
                meta
            ],
        )?;
    }
    Ok(spans.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = "<cortex_memory source=\"carry_over\" project=\"none\" recall_id=\"rcl_01ABC\">\nLESSONS (must follow):\n- [high] Always use pnpm. [L:ABC123]\n</cortex_memory>";

    #[test]
    fn finds_a_block_in_the_middle_with_its_recall_id() {
        let text = format!("Hi there.\n{BLOCK}\nPlease go on with the tide table.");
        let f = find(&text);
        assert_eq!(f.len(), 1);
        let s = &f[0];
        let chars: Vec<char> = text.chars().collect();
        let got: String = chars[s.start..s.end].iter().collect();
        assert_eq!(got, BLOCK);
        assert_eq!(s.recall_id.as_deref(), Some("rcl_01ABC"));
    }

    #[test]
    fn a_cut_block_runs_to_the_end_and_a_lookalike_tag_is_not_one() {
        let text = "ünïcode first <cortex_memory_x> no\n<cortex_memory project=\"a\">\n- cut here";
        let f = find(text);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].end, text.chars().count());
        assert_eq!(f[0].recall_id, None);
        assert_eq!(find("<cortex_memoryless>"), Vec::new());
    }

    #[test]
    fn blanking_keeps_offsets_and_line_breaks() {
        let text = format!("Ä {BLOCK} Z");
        let b = blank(&text);
        assert_eq!(b.chars().count(), text.chars().count());
        assert!(!b.contains("pnpm"));
        assert!(b.starts_with("Ä ") && b.ends_with(" Z"));
        assert_eq!(b.matches('\n').count(), text.matches('\n').count());
        assert!(matches!(blank("plain"), Cow::Borrowed(_)));
        assert_eq!(without(&text), "Ä  Z");
    }

    #[test]
    fn two_blocks() {
        let text = format!("{BLOCK} mid {BLOCK}");
        assert_eq!(find(&text).len(), 2);
        assert_eq!(without(&text), "mid");
    }
}

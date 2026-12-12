//! CSV/TSV import with field mapping (15 A7): separator found from the text (tab, semicolon,
//! comma, or Anki's `#separator:` header), quoted fields with `""`, Anki's file headers
//! (`#separator`, `#html`, `#columns`, `#notetype`, `#deck`, `#tags`), and a mapping of columns to
//! the note type's fields plus an optional tags column.

use super::store::{self, NewNote};
use super::{invalid, Env};
use crate::Result;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

/// How to read the file.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Options {
    /// Note type (id or name; default from `#notetype` or Basic).
    pub note_type: Option<String>,
    /// Deck name (default from `#deck` or "Imported").
    pub deck: Option<String>,
    /// Column of each field, in the note type's order (`None` = left empty). Default: in order.
    pub fields: Option<Vec<Option<usize>>>,
    /// Column with tags.
    pub tags_column: Option<usize>,
    /// Tags for every note.
    #[serde(default)]
    pub tags: String,
    /// The first row names the columns.
    #[serde(default)]
    pub header: bool,
    /// Field text is HTML (else it is escaped).
    pub html: Option<bool>,
}

/// What was read.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct Report {
    /// `lim_…`.
    pub import_id: String,
    /// Notes added.
    pub notes: usize,
    /// Cards made.
    pub cards: usize,
    /// Rows skipped (empty, or every mapped field empty).
    pub skipped: usize,
    /// The separator used.
    pub separator: String,
}

/// Split CSV text into rows (quotes, doubled quotes, line breaks inside quotes).
#[must_use]
pub fn rows(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut row = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    let mut cs = text.chars().peekable();
    while let Some(c) = cs.next() {
        if q {
            if c == '"' {
                if cs.peek() == Some(&'"') {
                    cur.push('"');
                    cs.next();
                } else {
                    q = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' && cur.is_empty() {
            q = true;
        } else if c == sep {
            row.push(std::mem::take(&mut cur));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && cs.peek() == Some(&'\n') {
                cs.next();
            }
            row.push(std::mem::take(&mut cur));
            if !(row.len() == 1 && row[0].is_empty()) {
                out.push(std::mem::take(&mut row));
            }
            row.clear();
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() || !row.is_empty() {
        row.push(cur);
        out.push(row);
    }
    out
}

/// The separator a text most likely uses.
#[must_use]
pub fn sniff(text: &str) -> char {
    let first: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .take(5)
        .collect();
    let mut best = ('\t', 0usize);
    for sep in ['\t', ';', ','] {
        let counts: Vec<usize> = first.iter().map(|l| l.matches(sep).count()).collect();
        let min = counts.iter().copied().min().unwrap_or(0);
        if min > best.1 {
            best = (sep, min);
        }
    }
    best.0
}

/// Import CSV/TSV text.
#[allow(
    clippy::too_many_lines,
    reason = "file headers, mapping and rows in one pass"
)]
pub fn import(
    conn: &Connection,
    env: &Env,
    text: &str,
    file_name: &str,
    o: &Options,
) -> Result<Report> {
    let mut sep = None;
    let mut html = o.html;
    let mut nt = o.note_type.clone();
    let mut deck = o.deck.clone();
    let mut file_tags = o.tags.clone();
    let mut body = String::new();
    for line in text.lines() {
        if let Some(h) = line.strip_prefix('#') {
            if let Some((k, v)) = h.split_once(':') {
                match k.trim() {
                    "separator" => {
                        sep = Some(match v.trim().to_lowercase().as_str() {
                            "tab" => '\t',
                            "semicolon" => ';',
                            "comma" => ',',
                            "pipe" => '|',
                            "space" => ' ',
                            other => other.chars().next().unwrap_or(','),
                        });
                    }
                    "html" => html = html.or(Some(v.trim() == "true")),
                    "notetype" => nt = nt.or(Some(v.trim().to_string())),
                    "deck" => deck = deck.or(Some(v.trim().to_string())),
                    "tags" => file_tags = format!("{file_tags} {}", v.trim()),
                    _ => {}
                }
                continue;
            }
        }
        body.push_str(line);
        body.push('\n');
    }
    let sep = sep.unwrap_or_else(|| sniff(&body));
    let nt_id = store::find_note_type(conn, nt.as_deref().unwrap_or("basic"))?
        .ok_or_else(|| invalid("unknown note type"))?;
    let t = store::note_type(conn, &nt_id)?;
    let deck_id = store::create_deck(conn, deck.as_deref().unwrap_or("Imported"), env.now)?;
    let import_id = crate::ids::new_id("lim");
    conn.execute(
        "INSERT INTO learn_imports(id, kind, file_name, created_at) VALUES (?1, 'csv', ?2, ?3)",
        params![import_id, file_name, env.now],
    )?;
    let map: Vec<Option<usize>> = o
        .fields
        .clone()
        .unwrap_or_else(|| (0..t.fields.len()).map(Some).collect());
    let mut rep = Report {
        import_id: import_id.clone(),
        separator: sep.to_string(),
        ..Report::default()
    };
    for (i, r) in rows(&body, sep).into_iter().enumerate() {
        if i == 0 && o.header {
            continue;
        }
        let fields: Vec<String> = map
            .iter()
            .map(|c| {
                let v = c.and_then(|c| r.get(c)).cloned().unwrap_or_default();
                if html.unwrap_or(false) {
                    v
                } else {
                    super::template::escape(&v).replace('\n', "<br>")
                }
            })
            .collect();
        if fields.iter().all(|f| f.trim().is_empty()) {
            rep.skipped += 1;
            continue;
        }
        let tags = format!(
            "{file_tags} {}",
            o.tags_column
                .and_then(|c| r.get(c))
                .cloned()
                .unwrap_or_default()
        );
        match store::add_note(
            conn,
            &NewNote {
                note_type: nt_id.clone(),
                deck_id: deck_id.clone(),
                fields,
                tags,
                source: None,
                quote: None,
                created_by: "import".into(),
            },
            env.now,
        ) {
            Ok((id, cards)) => {
                conn.execute(
                    "UPDATE card_notes SET import_id = ?2 WHERE id = ?1",
                    params![id, import_id],
                )?;
                rep.notes += 1;
                rep.cards += cards.len();
            }
            Err(_) => rep.skipped += 1,
        }
    }
    conn.execute(
        "UPDATE learn_imports SET counts_json = ?2 WHERE id = ?1",
        params![import_id, serde_json::to_string(&rep)?],
    )?;
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_rows_and_separators() {
        let r = rows("a,\"b, c\",\"d \"\"x\"\"\"\n1,2,3\n", ',');
        assert_eq!(r, vec![vec!["a", "b, c", "d \"x\""], vec!["1", "2", "3"]]);
        assert_eq!(sniff("a\tb\nc\td\n"), '\t');
        assert_eq!(sniff("a;b;c\nd;e;f\n"), ';');
        let r = rows("\"line\nbreak\"\tz\n", '\t');
        assert_eq!(r, vec![vec!["line\nbreak", "z"]]);
    }
}

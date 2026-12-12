//! Anki search syntax (15 A3): `deck:Bio tag:prüfung is:due prop:ivl>30 "Mitochondrium"`, with
//! `-` (not), `or`, parentheses, quotes, `*` and `_` wildcards. Compiled to one SQL query over
//! cards and their notes; values always travel as parameters.
//!
//! Supported: `deck:` (with subdecks), `tag:` (with `tag::child`), `is:due|new|learn|review|
//! suspended|buried|leech|flagged`, `flag:0..7`, `prop:ivl|due|reps|lapses|ease|s|d` with
//! `= != < <= > >=`, `note:` (note type), `card:` (template number or name), `rated:n[:r]`,
//! `added:n`, `cid:`/`nid:` lists, `source:` (CORTEX: note, lesson, highlight, entity …),
//! `created:user|ai|import`, `field:value` for a named field, and plain text in any field.

use super::Env;
use crate::{Error, Result};
use rusqlite::types::Value as Sql;
use rusqlite::Connection;

/// A parsed search.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// Both.
    And(Vec<Node>),
    /// Either.
    Or(Vec<Node>),
    /// Not.
    Not(Box<Node>),
    /// `key:value` (key empty for plain text).
    Term(String, String),
}

fn bad(m: impl Into<String>) -> Error {
    Error::Invalid(format!("search: {}", m.into()))
}

/// Split into tokens: `(`, `)`, `-`, words (quotes kept together, `key:"a b"` too).
fn tokens(q: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let cs: Vec<char> = q.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '(' || c == ')' {
            out.push(c.to_string());
            i += 1;
        } else if c == '-' && cs.get(i + 1).is_some_and(|n| !n.is_whitespace()) {
            out.push("-".into());
            i += 1;
        } else {
            let mut w = String::new();
            let mut quoted = false;
            while i < cs.len() {
                let c = cs[i];
                if c == '"' {
                    quoted = !quoted;
                    i += 1;
                    continue;
                }
                if !quoted && (c.is_whitespace() || c == '(' || c == ')') {
                    break;
                }
                if c == '\\' && i + 1 < cs.len() {
                    w.push(cs[i + 1]);
                    i += 2;
                    continue;
                }
                w.push(c);
                i += 1;
            }
            if quoted {
                return Err(bad("a quote is not closed"));
            }
            // a fully quoted phrase is text, even with a colon inside
            let whole_quoted = q[..].contains(&format!("\"{w}\""));
            out.push(if whole_quoted && w.contains(':') {
                format!("\u{0}{w}")
            } else {
                w
            });
        }
    }
    Ok(out)
}

/// Parse a search.
pub fn parse(q: &str) -> Result<Node> {
    let toks = tokens(q)?;
    let mut at = 0;
    let n = parse_or(&toks, &mut at)?;
    if at < toks.len() {
        return Err(bad("unbalanced parenthesis"));
    }
    Ok(n)
}

fn parse_or(t: &[String], at: &mut usize) -> Result<Node> {
    let mut parts = vec![parse_and(t, at)?];
    while t.get(*at).is_some_and(|s| s.eq_ignore_ascii_case("or")) {
        *at += 1;
        parts.push(parse_and(t, at)?);
    }
    Ok(if parts.len() == 1 {
        parts.remove(0)
    } else {
        Node::Or(parts)
    })
}

fn parse_and(t: &[String], at: &mut usize) -> Result<Node> {
    let mut parts = Vec::new();
    while let Some(tok) = t.get(*at) {
        if tok == ")" || tok.eq_ignore_ascii_case("or") {
            break;
        }
        if tok.eq_ignore_ascii_case("and") {
            *at += 1;
            continue;
        }
        parts.push(parse_unary(t, at)?);
    }
    Ok(if parts.len() == 1 {
        parts.remove(0)
    } else {
        Node::And(parts)
    })
}

fn parse_unary(t: &[String], at: &mut usize) -> Result<Node> {
    let tok = t.get(*at).ok_or_else(|| bad("the search ends early"))?;
    *at += 1;
    match tok.as_str() {
        "-" => Ok(Node::Not(Box::new(parse_unary(t, at)?))),
        "(" => {
            let n = parse_or(t, at)?;
            if t.get(*at).map(String::as_str) != Some(")") {
                return Err(bad("a parenthesis is not closed"));
            }
            *at += 1;
            Ok(n)
        }
        ")" => Err(bad("unbalanced parenthesis")),
        w => {
            if let Some(text) = w.strip_prefix('\u{0}') {
                return Ok(Node::Term(String::new(), text.to_string()));
            }
            Ok(match w.split_once(':') {
                Some((k, v)) if !k.is_empty() => Node::Term(k.to_lowercase(), v.to_string()),
                _ => Node::Term(String::new(), w.to_string()),
            })
        }
    }
}

/// Anki wildcards to SQL LIKE (`*` → `%`, `_` stays one character); `\` escapes.
fn like(v: &str) -> String {
    let mut s = String::new();
    for c in v.chars() {
        match c {
            '*' => s.push('%'),
            '%' => s.push_str("\\%"),
            '\\' => s.push_str("\\\\"),
            c => s.push(c),
        }
    }
    s
}

struct Q<'a> {
    env: &'a Env,
    params: Vec<Sql>,
}

impl Q<'_> {
    fn p(&mut self, v: impl Into<Sql>) -> &'static str {
        self.params.push(v.into());
        "?"
    }

    fn node(&mut self, n: &Node) -> Result<String> {
        Ok(match n {
            Node::And(v) => {
                let parts: Result<Vec<String>> = v.iter().map(|x| self.node(x)).collect();
                format!("({})", parts?.join(" AND "))
            }
            Node::Or(v) => {
                let parts: Result<Vec<String>> = v.iter().map(|x| self.node(x)).collect();
                format!("({})", parts?.join(" OR "))
            }
            Node::Not(x) => format!("(NOT {})", self.node(x)?),
            Node::Term(k, v) => self.term(k, v)?,
        })
    }

    #[allow(clippy::too_many_lines, reason = "one arm per search key")]
    fn term(&mut self, k: &str, v: &str) -> Result<String> {
        let env = self.env;
        Ok(match k {
            "" => {
                let p = self.p(format!("%{}%", like(v)));
                format!("EXISTS (SELECT 1 FROM json_each(n.fields_json) j WHERE j.value LIKE {p} ESCAPE '\\')")
            }
            "deck" => {
                if v == "*" {
                    "1".into()
                } else {
                    let a = self.p(like(v));
                    let b = self.p(format!("{}::%", like(v)));
                    format!("EXISTS (SELECT 1 FROM decks d WHERE d.id = n.deck_id AND (d.name LIKE {a} ESCAPE '\\' OR d.name LIKE {b} ESCAPE '\\'))")
                }
            }
            "tag" => {
                if v.is_empty() || v == "none" {
                    "n.tags = ''".into()
                } else {
                    let a = self.p(format!("% {} %", like(v)));
                    let b = self.p(format!("% {}::%", like(v)));
                    format!("((' ' || n.tags || ' ') LIKE {a} ESCAPE '\\' OR (' ' || n.tags || ' ') LIKE {b} ESCAPE '\\')")
                }
            }
            "is" => match v.to_lowercase().as_str() {
                "due" => {
                    let t = self.p(env.tomorrow_start());
                    let a = self.p(env.now + super::store::LEARN_AHEAD_MS);
                    format!("((c.state = 'review' AND c.due_at < {t}) OR (c.state IN ('learning','relearning') AND c.due_at <= {a}))")
                }
                "new" => "c.state = 'new'".into(),
                "learn" => "c.state IN ('learning','relearning')".into(),
                "review" => "c.state IN ('review','relearning')".into(),
                "suspended" => "c.suspended = 1".into(),
                "buried" => {
                    let p = self.p(env.now);
                    format!("(c.buried_until IS NOT NULL AND c.buried_until > {p})")
                }
                "leech" => "c.leech = 1".into(),
                "flagged" => "c.flagged > 0".into(),
                "proposal" | "suggested" => {
                    "(n.accepted_at IS NULL AND n.rejected_at IS NULL)".into()
                }
                other => return Err(bad(format!("unknown is:{other}"))),
            },
            "flag" => {
                let f: i64 = v.parse().map_err(|_| bad("flag takes 0 to 7"))?;
                let p = self.p(f);
                format!("c.flagged = {p}")
            }
            "prop" => {
                let ops = ["<=", ">=", "!=", "=", "<", ">"];
                let (name, op, val) = ops
                    .iter()
                    .find_map(|op| v.split_once(op).map(|(a, b)| (a, *op, b)))
                    .ok_or_else(|| bad("prop needs a comparison like prop:ivl>30"))?;
                let x: f64 = val
                    .parse()
                    .map_err(|_| bad("prop compares with a number"))?;
                let col = match name {
                    "ivl" => "c.interval_days".to_string(),
                    "reps" => "c.reps".into(),
                    "lapses" => "c.lapses".into(),
                    "ease" => "c.ease".into(),
                    "s" => "c.stability".into(),
                    "d" => "c.difficulty".into(),
                    "due" => {
                        // days from today to the due day (review cards)
                        #[allow(clippy::cast_possible_truncation, reason = "days")]
                        let day = env.today() + x.round() as i64;
                        let (lo, hi) = (env.days.start_of(day), env.days.start_of(day + 1));
                        let r = "c.state = 'review' AND c.due_at";
                        return Ok(match op {
                            "=" => {
                                let (a, b) = (self.p(lo), self.p(hi));
                                format!("({r} >= {a} AND c.due_at < {b})")
                            }
                            "<" => format!("({r} < {})", self.p(lo)),
                            "<=" => format!("({r} < {})", self.p(hi)),
                            ">" => format!("({r} >= {})", self.p(hi)),
                            ">=" => format!("({r} >= {})", self.p(lo)),
                            _ => {
                                let (a, b) = (self.p(lo), self.p(hi));
                                format!("(c.state = 'review' AND NOT (c.due_at >= {a} AND c.due_at < {b}))")
                            }
                        });
                    }
                    other => return Err(bad(format!("unknown prop:{other}"))),
                };
                let p = self.p(x);
                let op = if op == "=" { "=" } else { op };
                format!("({col} IS NOT NULL AND {col} {op} {p})")
            }
            "note" => {
                let (a, b) = (self.p(like(v)), self.p(like(v)));
                format!("EXISTS (SELECT 1 FROM note_types t WHERE t.id = n.note_type_id AND (t.name LIKE {a} ESCAPE '\\' OR t.id LIKE {b} ESCAPE '\\'))")
            }
            "card" => {
                if let Ok(i) = v.parse::<i64>() {
                    let p = self.p(i - 1);
                    format!("c.ord = {p}")
                } else {
                    let p = self.p(like(v));
                    format!("EXISTS (SELECT 1 FROM note_types t, json_each(t.templates_json) j WHERE t.id = n.note_type_id AND j.key = c.ord AND json_extract(j.value, '$.name') LIKE {p} ESCAPE '\\')")
                }
            }
            "rated" => {
                let mut it = v.split(':');
                let days: i64 = it
                    .next()
                    .and_then(|d| d.parse().ok())
                    .ok_or_else(|| bad("rated takes days, like rated:1"))?;
                let since = self.p(env.days.start_of(env.today() - days.max(1) + 1));
                match it.next().and_then(|r| r.parse::<i64>().ok()) {
                    Some(r) => {
                        let rp = self.p(r);
                        format!("EXISTS (SELECT 1 FROM reviews v WHERE v.card_id = c.id AND v.reviewed_at >= {since} AND v.rating = {rp})")
                    }
                    None => format!("EXISTS (SELECT 1 FROM reviews v WHERE v.card_id = c.id AND v.reviewed_at >= {since})"),
                }
            }
            "added" => {
                let days: i64 = v.parse().map_err(|_| bad("added takes days"))?;
                let since = self.p(env.days.start_of(env.today() - days.max(1) + 1));
                format!("n.created_at >= {since}")
            }
            "cid" | "nid" => {
                let col = if k == "cid" { "c.id" } else { "n.id" };
                let ids: Vec<&str> = v.split(',').filter(|s| !s.is_empty()).collect();
                if ids.is_empty() {
                    return Err(bad("cid and nid take ids"));
                }
                let ps: Vec<&str> = ids.into_iter().map(|i| self.p(i.to_string())).collect();
                format!("{col} IN ({})", ps.join(","))
            }
            "source" => {
                let p = self.p(v.to_lowercase());
                format!("n.source_type = {p}")
            }
            "created" => {
                let p = self.p(v.to_lowercase());
                format!("n.created_by = {p}")
            }
            field => {
                let f = self.p(field.to_string());
                let p = self.p(like(v));
                format!("EXISTS (SELECT 1 FROM note_types t, json_each(t.fields_json) f WHERE t.id = n.note_type_id AND lower(f.value) = lower({f}) AND json_extract(n.fields_json, '$[' || f.key || ']') LIKE {p} ESCAPE '\\')")
            }
        })
    }
}

/// The `WHERE` clause and its parameters for a search (empty search = everything).
pub fn compile(env: &Env, q: &str) -> Result<(String, Vec<Sql>)> {
    if q.trim().is_empty() {
        return Ok(("1".into(), Vec::new()));
    }
    let n = parse(q)?;
    let mut c = Q {
        env,
        params: Vec::new(),
    };
    let w = c.node(&n)?;
    Ok((w, c.params))
}

/// Ids of the matching cards (accepted notes only unless the search asks for proposals), in due
/// order.
pub fn find_cards(conn: &Connection, env: &Env, q: &str) -> Result<Vec<String>> {
    let (w, p) = compile(env, q)?;
    let sql = format!(
        "SELECT c.id FROM cards c JOIN card_notes n ON n.id = c.card_note_id
         WHERE n.accepted_at IS NOT NULL AND ({w})
         ORDER BY CASE c.state WHEN 'new' THEN 1 ELSE 0 END, c.due_at, n.created_at, c.id"
    );
    let mut st = conn.prepare(&sql)?;
    let ids = st
        .query_map(rusqlite::params_from_iter(p), |r| r.get(0))?
        .collect::<std::result::Result<Vec<String>, _>>()?;
    Ok(ids)
}

/// Ids of the matching notes.
pub fn find_notes(conn: &Connection, env: &Env, q: &str) -> Result<Vec<String>> {
    let (w, p) = compile(env, q)?;
    let proposals = q.contains("is:proposal") || q.contains("is:suggested");
    let sql = if proposals {
        format!(
            "SELECT n.id FROM card_notes n LEFT JOIN cards c ON c.card_note_id = n.id AND c.ord = 0
             WHERE ({w}) GROUP BY n.id ORDER BY n.created_at, n.id"
        )
    } else {
        format!(
            "SELECT DISTINCT n.id FROM cards c JOIN card_notes n ON n.id = c.card_note_id
             WHERE n.accepted_at IS NOT NULL AND ({w}) ORDER BY n.created_at, n.id"
        )
    };
    let mut st = conn.prepare(&sql)?;
    let ids = st
        .query_map(rusqlite::params_from_iter(p), |r| r.get(0))?
        .collect::<std::result::Result<Vec<String>, _>>()?;
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_example_of_the_spec() {
        let n = parse("deck:Bio tag:prüfung is:due prop:ivl>30 \"Mitochondrium\"").unwrap();
        let Node::And(v) = n else { panic!() };
        assert_eq!(v.len(), 5);
        assert_eq!(v[0], Node::Term("deck".into(), "Bio".into()));
        assert_eq!(v[4], Node::Term(String::new(), "Mitochondrium".into()));
        let n = parse("-tag:x (deck:A or deck:\"B C\")").unwrap();
        let Node::And(v) = n else { panic!() };
        assert!(matches!(v[0], Node::Not(_)));
        assert_eq!(
            v[1],
            Node::Or(vec![
                Node::Term("deck".into(), "A".into()),
                Node::Term("deck".into(), "B C".into())
            ])
        );
        assert!(parse("(deck:A").is_err());
        assert!(parse("\"open").is_err());
    }
}

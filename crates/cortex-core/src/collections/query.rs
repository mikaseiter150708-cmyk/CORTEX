//! Collection queries (02 §4.5): the filter syntax, rollups, sorting on several levels, grouping,
//! saved collections and the exports CSV, Markdown table and JSON (every view is exportable like a
//! saved table).
//!
//! Syntax (also in the search field and through MCP `collection_query`):
//! `type:Book status:reading rating>=4 author:"Ursula" -tag:essay since:2026-01-01`.
//!
//! * `key:value` — a select or text equals / contains (case-insensitive), a multi-select contains,
//!   an entity reference names an entity whose name contains the value, a number equals;
//! * `key>=n`, `key<=n`, `key>n`, `key<n`, `key!=v` — numbers, ratings, durations, dates, rollups;
//! * `type:` (key, name or plural; several are OR), `tag:`, `since:` / `until:` (first seen),
//!   `name:`, `is:suggested` (an open suggestion), `has:key`;
//! * a leading `-` negates a term; bare words must all appear in the name.

use super::types::{self, Field};
use super::values::{self, empty_cell, Cell};
use super::{display, ref_ids, LIST_ABOVE};
use crate::error::{Error, Result};
use crate::ids::new_id;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Comparison of a term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Op {
    /// `:`
    Is,
    /// `!=`
    Not,
    /// `>=`
    Ge,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `<`
    Lt,
}

/// One term of a filter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Term {
    /// Leading `-`.
    pub negated: bool,
    /// `None` for a bare word.
    pub key: Option<String>,
    /// Comparison.
    pub op: Op,
    /// Value (quotes removed).
    pub value: String,
}

/// Split a filter into terms.
///
/// ```
/// use cortex_core::collections::query::{parse, Op};
/// let t = parse(r#"type:Book rating>=4 author:"Ursula K" -tag:essay dune"#).unwrap();
/// assert_eq!(t.len(), 5);
/// assert_eq!(t[1].op, Op::Ge);
/// assert_eq!(t[2].value, "Ursula K");
/// assert!(t[3].negated);
/// assert_eq!(t[4].key, None);
/// ```
pub fn parse(q: &str) -> Result<Vec<Term>> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in q.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if quoted {
        return Err(Error::Invalid("a quote is not closed".into()));
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    if tokens.len() > 40 {
        return Err(Error::Invalid("at most 40 terms".into()));
    }
    let mut out = Vec::new();
    for tok in tokens {
        let (negated, body) = match tok.strip_prefix('-') {
            Some(b) if !b.is_empty() => (true, b.to_string()),
            _ => (false, tok.clone()),
        };
        let unq = |s: &str| s.trim_matches('"').to_string();
        let mut found = None;
        for (sym, op) in [
            (">=", Op::Ge),
            ("<=", Op::Le),
            ("!=", Op::Not),
            (":", Op::Is),
            (">", Op::Gt),
            ("<", Op::Lt),
        ] {
            if let Some(i) = body.find(sym) {
                let key = &body[..i];
                if !key.is_empty()
                    && !key.starts_with('"')
                    && key.chars().all(|c| c.is_alphanumeric() || c == '_')
                    && found
                        .as_ref()
                        .is_none_or(|(j, _, _): &(usize, usize, Op)| i < *j)
                {
                    found = Some((i, sym.len(), op));
                }
            }
        }
        match found {
            Some((i, n, op)) => out.push(Term {
                negated,
                key: Some(body[..i].to_lowercase()),
                op,
                value: unq(&body[i + n..]),
            }),
            None => out.push(Term {
                negated,
                key: None,
                op: Op::Is,
                value: unq(&body),
            }),
        }
    }
    Ok(out)
}

/// A query with its order and grouping.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Query {
    /// The filter.
    #[serde(default)]
    pub q: String,
    /// Sort levels: `rating:desc`, `name` (ascending), first one first.
    #[serde(default)]
    pub sort: Vec<String>,
    /// Group by this field (or `type`).
    #[serde(default)]
    pub group: Option<String>,
    /// Page size (default 500, at most 100,000).
    #[serde(default)]
    pub limit: Option<usize>,
    /// Rows to skip.
    #[serde(default)]
    pub offset: Option<usize>,
}

/// One entity as a row.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    /// `ent_…`
    pub id: String,
    /// Name.
    pub name: String,
    /// Type key.
    #[serde(rename = "type")]
    pub kind: String,
    /// Field key → cell (rollups included).
    pub cells: HashMap<String, Cell>,
    /// First seen (UTC ms).
    pub first_seen: Option<i64>,
    /// Last seen (UTC ms).
    pub last_seen: Option<i64>,
    /// Mentions in the record.
    pub mentions: i64,
    /// Tags.
    pub tags: Vec<String>,
    /// The Gallery picture (`file` field), relative to the vault.
    pub cover: Option<String>,
}

/// A group of rows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    /// The value (`""` = no value).
    pub key: String,
    /// How many rows.
    pub count: usize,
}

/// The answer of a query.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Answer {
    /// Types in the result.
    pub types: Vec<types::TypeInfo>,
    /// Columns (the fields of the type when there is one type).
    pub columns: Vec<Field>,
    /// The page of rows.
    pub rows: Vec<Row>,
    /// Rows in all.
    pub total: usize,
    /// Groups (when grouped), in order.
    pub groups: Vec<Group>,
    /// Rows with an open suggestion.
    pub suggestions: usize,
    /// `list` above 2,000 rows (02 §4.5), else `table`.
    pub view_hint: String,
    /// The parsed terms.
    pub terms: Vec<Term>,
}

fn day_of(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| t.strftime("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

fn group_counts(
    conn: &Connection,
    sql: &str,
    p: &[&dyn rusqlite::ToSql],
) -> Result<HashMap<String, i64>> {
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map(p, |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Rollup values of one field for every entity (02 §4.2): `entity → value`.
pub fn rollup(conn: &Connection, f: &Field) -> Result<HashMap<String, Value>> {
    let r = f.rollup().cloned().unwrap_or(Value::Null);
    let of = r.get("of").and_then(Value::as_str).unwrap_or("");
    let agg = r.get("agg").and_then(Value::as_str).unwrap_or("count");
    let to_values = |m: HashMap<String, i64>, as_day: bool| -> HashMap<String, Value> {
        m.into_iter()
            .map(|(k, v)| (k, if as_day { json!(day_of(v)) } else { json!(v) }))
            .collect()
    };
    Ok(match of {
        "mentions" if agg == "latest" || agg == "max" => to_values(
            group_counts(conn, "SELECT entity_id, max(created_at) FROM entity_mentions GROUP BY entity_id", &[])?,
            true,
        ),
        "mentions" if agg == "min" => to_values(
            group_counts(conn, "SELECT entity_id, min(created_at) FROM entity_mentions GROUP BY entity_id", &[])?,
            true,
        ),
        "mentions" => to_values(
            group_counts(conn, "SELECT entity_id, count(*) FROM entity_mentions GROUP BY entity_id", &[])?,
            false,
        ),
        "mention_days" => to_values(
            group_counts(
                conn,
                "SELECT m.entity_id, count(DISTINCT r.local_day) FROM entity_mentions m JOIN records r ON r.id = m.record_id GROUP BY m.entity_id",
                &[],
            )?,
            false,
        ),
        "notes" => to_values(
            group_counts(
                conn,
                "SELECT e, count(DISTINCT n) FROM (SELECT entity_id AS e, id AS n FROM notes WHERE entity_id IS NOT NULL \
                   UNION ALL SELECT to_id, from_id FROM links WHERE from_type = 'note' AND to_type = 'entity') GROUP BY e",
                &[],
            )?,
            false,
        ),
        "decisions" => to_values(
            group_counts(
                conn,
                "SELECT p.entity_id, count(*) FROM decisions d JOIN projects p ON d.scope = 'project' AND d.scope_id = p.id \
                  WHERE p.entity_id IS NOT NULL AND d.status <> 'archived' GROUP BY p.entity_id",
                &[],
            )?,
            false,
        ),
        "directions" => {
            let status = r.get("status").and_then(Value::as_str).unwrap_or("%");
            to_values(
                group_counts(
                    conn,
                    "SELECT p.entity_id, count(*) FROM directions d JOIN projects p ON p.id = d.project_id \
                      WHERE p.entity_id IS NOT NULL AND d.status LIKE ?1 GROUP BY p.entity_id",
                    &[&status],
                )?,
                false,
            )
        }
        "highlights" => to_values(
            group_counts(conn, "SELECT reader_item_id, count(*) FROM highlights GROUP BY reader_item_id", &[])?,
            false,
        ),
        "links" => {
            let from = r.get("from_type").and_then(Value::as_str).unwrap_or("%");
            let rel = r.get("rel").and_then(Value::as_str).unwrap_or("%");
            let sql = if agg == "latest" || agg == "max" {
                "SELECT to_id, max(created_at) FROM links WHERE to_type = 'entity' AND from_type LIKE ?1 AND rel LIKE ?2 GROUP BY to_id"
            } else {
                "SELECT to_id, count(*) FROM links WHERE to_type = 'entity' AND from_type LIKE ?1 AND rel LIKE ?2 GROUP BY to_id"
            };
            to_values(
                group_counts(conn, sql, &[&from, &rel])?,
                agg == "latest" || agg == "max",
            )
        }
        "refs" => {
            let t = r.get("type").and_then(Value::as_str).unwrap_or("");
            let fk = r.get("field").and_then(Value::as_str).unwrap_or("");
            let Some(tk) = types::type_key(conn, t)? else {
                return Ok(HashMap::new());
            };
            let Ok(src) = types::field(conn, &tk, fk) else {
                return Ok(HashMap::new());
            };
            let num_field = r
                .get("value")
                .and_then(Value::as_str)
                .and_then(|k| types::field(conn, &tk, k).ok());
            let current = |field_id: &str| -> Result<HashMap<String, Value>> {
                let mut st = conn.prepare_cached(
                    "SELECT entity_id, value_json FROM entity_field_values WHERE field_id = ?1 \
                      AND status = 'accepted' AND valid_to IS NULL AND closed_at IS NULL",
                )?;
                let rows = st.query_map([field_id], |x| {
                    Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?))
                })?;
                let mut m = HashMap::new();
                for row in rows {
                    let (e, v) = row?;
                    m.insert(e, serde_json::from_str(&v).unwrap_or(Value::Null));
                }
                Ok(m)
            };
            let refs = current(&src.id)?;
            let nums = match &num_field {
                Some(nf) => current(&nf.id)?,
                None => HashMap::new(),
            };
            let mut acc: HashMap<String, Vec<f64>> = HashMap::new();
            for (e, v) in &refs {
                for target in ref_ids(v) {
                    let n = nums.get(e).and_then(Value::as_f64);
                    let slot = acc.entry(target).or_default();
                    if num_field.is_none() {
                        slot.push(1.0);
                    } else if let Some(n) = n {
                        slot.push(n);
                    }
                }
            }
            acc.into_iter()
                .map(|(k, xs)| {
                    let v = match agg {
                        "sum" => xs.iter().sum::<f64>(),
                        "min" => xs.iter().copied().fold(f64::INFINITY, f64::min),
                        "max" | "latest" => xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                        _ => xs.len() as f64,
                    };
                    (k, json!(v))
                })
                .collect()
        }
        _ => HashMap::new(),
    })
}

struct Ent {
    id: String,
    name: String,
    kind: String,
    first_seen: Option<i64>,
    last_seen: Option<i64>,
    mentions: i64,
}

fn type_set(conn: &Connection, terms: &[Term]) -> Result<(Vec<String>, HashSet<String>)> {
    let mut want = Vec::new();
    let mut not = HashSet::new();
    for t in terms.iter().filter(|t| t.key.as_deref() == Some("type")) {
        let k = types::type_key(conn, &t.value)?
            .ok_or_else(|| Error::Invalid(format!("no type {}", t.value)))?;
        if t.negated {
            not.insert(k);
        } else if !want.contains(&k) {
            want.push(k);
        }
    }
    Ok((want, not))
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| {
        let s = v.as_str()?;
        s.parse().ok().or_else(|| {
            // dates compare as their day number
            s.get(..10)?.parse::<jiff::civil::Date>().ok().map(|d| {
                d.since(jiff::civil::Date::constant(1970, 1, 1))
                    .map(|s| f64::from(s.get_days()))
                    .unwrap_or(0.0)
            })
        })
    })
}

fn term_value(field: &Field, value: &str, today: jiff::civil::Date) -> Option<f64> {
    if matches!(field.field_type.as_str(), "date" | "datetime") {
        return num(&json!(super::parse_date(value, today)?.to_string()));
    }
    if field.field_type == "duration" {
        return super::parse_duration(value).map(|n| n as f64);
    }
    value.parse().ok()
}

fn matches(
    field: &Field,
    cell: Option<&Cell>,
    t: &Term,
    names: &HashMap<String, String>,
    today: jiff::civil::Date,
) -> bool {
    let empty = cell.is_none_or(|c| c.value.is_null());
    let v = cell.map(|c| &c.value).unwrap_or(&Value::Null);
    let lower = t.value.to_lowercase();
    match t.op {
        Op::Is | Op::Not => {
            let hit = if empty {
                lower.is_empty() || lower == "none"
            } else {
                match field.field_type.as_str() {
                    "select" | "url" | "date" | "datetime" => v.as_str().is_some_and(|s| {
                        s.to_lowercase() == lower
                            || (field.field_type != "select"
                                && s.to_lowercase().starts_with(&lower))
                    }),
                    "multi_select" => v.as_array().is_some_and(|a| {
                        a.iter()
                            .any(|x| x.as_str().is_some_and(|s| s.eq_ignore_ascii_case(&lower)))
                    }),
                    "entity_ref" => ref_ids(v).iter().any(|id| {
                        id.eq_ignore_ascii_case(&t.value)
                            || names
                                .get(id)
                                .is_some_and(|n| n.to_lowercase().contains(&lower))
                    }),
                    "checkbox" => {
                        v.as_bool() == Some(matches!(lower.as_str(), "true" | "yes" | "1"))
                    }
                    "number" | "rating" | "duration" | "rollup" => {
                        match (num(v), term_value(field, &t.value, today)) {
                            (Some(a), Some(b)) => (a - b).abs() < 1e-9,
                            _ => display(field, v, names).to_lowercase() == lower,
                        }
                    }
                    _ => display(field, v, names).to_lowercase().contains(&lower),
                }
            };
            if t.op == Op::Not {
                !hit
            } else {
                hit
            }
        }
        op => {
            let (Some(a), Some(b)) = (num(v), term_value(field, &t.value, today)) else {
                return false;
            };
            match op {
                Op::Ge => a >= b,
                Op::Le => a <= b,
                Op::Gt => a > b,
                _ => a < b,
            }
        }
    }
}

fn sort_value(row: &Row, key: &str) -> Value {
    match key {
        "name" => json!(row.name.to_lowercase()),
        "type" => json!(row.kind),
        "first_seen" => row.first_seen.map_or(Value::Null, |v| json!(v)),
        "last_seen" => row.last_seen.map_or(Value::Null, |v| json!(v)),
        "mentions" => json!(row.mentions),
        k => row.cells.get(k).map_or(Value::Null, |c| {
            if c.value.is_string() {
                num(&c.value).map_or_else(|| json!(c.display.to_lowercase()), |n| json!(n))
            } else if c.value.is_number() {
                c.value.clone()
            } else {
                json!(c.display.to_lowercase())
            }
        }),
    }
}

fn cmp_values(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Greater, // empty last
        (_, Value::Null) => Ordering::Less,
        (Value::Number(x), Value::Number(y)) => x
            .as_f64()
            .partial_cmp(&y.as_f64())
            .unwrap_or(Ordering::Equal),
        (x, y) => x.to_string().cmp(&y.to_string()),
    }
}

/// Run a query (02 §4.5). `today` reads relative dates in the filter.
pub fn run(conn: &Connection, query: &Query, today: jiff::civil::Date) -> Result<Answer> {
    let terms = parse(&query.q)?;
    let (want, not) = type_set(conn, &terms)?;
    let all_types = types::list(conn)?;
    let chosen: Vec<types::TypeInfo> = if want.is_empty() {
        all_types
            .into_iter()
            .filter(|t| t.count > 0 && !not.contains(&t.key))
            .collect()
    } else {
        all_types
            .into_iter()
            .filter(|t| want.contains(&t.key) && !not.contains(&t.key))
            .collect()
    };
    let mut ents: Vec<Ent> = Vec::new();
    {
        let mut st = conn.prepare_cached(
            "SELECT id, name, type, first_seen, last_seen, mention_count, created_at FROM entities \
              WHERE type = ?1 AND status = 'active' ORDER BY name_norm LIMIT 200000",
        )?;
        for t in &chosen {
            let rows = st.query_map([&t.key], |r| {
                Ok(Ent {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    kind: r.get(2)?,
                    first_seen: r.get::<_, Option<i64>>(3)?.or(Some(r.get(6)?)),
                    last_seen: r.get(4)?,
                    mentions: r.get(5)?,
                })
            })?;
            for e in rows {
                ents.push(e?);
            }
        }
    }
    let mut cells: HashMap<String, HashMap<String, Cell>> = HashMap::new();
    let mut ref_targets: Vec<String> = Vec::new();
    for t in &chosen {
        let tids: Vec<String> = ents
            .iter()
            .filter(|e| e.kind == t.key)
            .map(|e| e.id.clone())
            .collect();
        for (e, m) in values::cells(conn, &tids, &t.fields)? {
            for c in m.values() {
                ref_targets.extend(ref_ids(&c.value));
            }
            cells.entry(e).or_default().extend(m);
        }
        for f in t.fields.iter().filter(|f| f.field_type == "rollup") {
            let r = rollup(conn, f)?;
            for id in &tids {
                let v = r.get(id).cloned().unwrap_or_else(|| {
                    if f.rollup()
                        .and_then(|x| x.get("agg"))
                        .and_then(Value::as_str)
                        == Some("latest")
                    {
                        Value::Null
                    } else {
                        json!(0)
                    }
                });
                let mut c = empty_cell(&f.key);
                c.display = display(f, &v, &HashMap::new());
                c.value = v;
                c.source = "rollup".into();
                cells
                    .entry(id.clone())
                    .or_default()
                    .insert(f.key.clone(), c);
            }
        }
    }
    let names = values::names(conn, &ref_targets)?;
    let mut tags: HashMap<String, Vec<String>> = HashMap::new();
    {
        let mut st = conn.prepare(
            "SELECT t.object_id, g.name FROM taggings t JOIN tags g ON g.id = t.tag_id WHERE t.object_type = 'entity'",
        )?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (e, n) = row?;
            tags.entry(e).or_default().push(n);
        }
    }
    let fields_of: HashMap<String, Vec<Field>> = chosen
        .iter()
        .map(|t| (t.key.clone(), t.fields.clone()))
        .collect();
    let mut rows: Vec<Row> = Vec::with_capacity(ents.len());
    'next: for e in ents {
        let c = cells.remove(&e.id).unwrap_or_default();
        let fs = fields_of.get(&e.kind).cloned().unwrap_or_default();
        let etags = tags.remove(&e.id).unwrap_or_default();
        for t in &terms {
            let hit = match t.key.as_deref() {
                Some("type") => continue,
                None | Some("name") => e.name.to_lowercase().contains(&t.value.to_lowercase()),
                Some("tag") => etags.iter().any(|g| g.eq_ignore_ascii_case(&t.value)),
                Some("since" | "until") => {
                    let d = super::parse_date(&t.value, today)
                        .ok_or_else(|| Error::Invalid(format!("not a date: {}", t.value)))?;
                    let day = e.first_seen.map(day_of).unwrap_or_default();
                    if t.key.as_deref() == Some("since") {
                        day >= d.to_string()
                    } else {
                        day < d.to_string()
                    }
                }
                Some("is") if t.value == "suggested" => c.values().any(|x| x.ghost.is_some()),
                Some("has") => c.get(&t.value).is_some_and(|x| !x.value.is_null()),
                Some(k) => match fs
                    .iter()
                    .find(|f| f.key == k || f.label.eq_ignore_ascii_case(k))
                {
                    Some(f) => matches(f, c.get(&f.key), t, &names, today),
                    None => return Err(Error::Invalid(format!("no field {k}"))),
                },
            };
            if hit == t.negated {
                continue 'next;
            }
        }
        let cover = fs
            .iter()
            .find(|f| f.field_type == "file")
            .and_then(|f| c.get(&f.key))
            .and_then(|x| {
                x.value
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        rows.push(Row {
            id: e.id,
            name: e.name,
            kind: e.kind,
            cells: c,
            first_seen: e.first_seen,
            last_seen: e.last_seen,
            mentions: e.mentions,
            tags: etags,
            cover,
        });
    }
    let mut levels: Vec<(String, bool)> = query
        .sort
        .iter()
        .map(|s| match s.split_once(':') {
            Some((k, d)) => (k.to_string(), d.eq_ignore_ascii_case("desc")),
            None => (s.clone(), false),
        })
        .collect();
    if let Some(g) = &query.group {
        levels.insert(0, (g.clone(), false));
    }
    levels.push(("name".into(), false));
    rows.sort_by(|a, b| {
        for (k, desc) in &levels {
            let o = cmp_values(&sort_value(a, k), &sort_value(b, k));
            let o = if *desc { o.reverse() } else { o };
            if o != Ordering::Equal {
                return o;
            }
        }
        Ordering::Equal
    });
    let mut groups: Vec<Group> = Vec::new();
    if let Some(g) = &query.group {
        for r in &rows {
            let key = if g == "type" {
                r.kind.clone()
            } else {
                r.cells
                    .get(g)
                    .map(|c| c.display.clone())
                    .unwrap_or_default()
            };
            match groups.last_mut() {
                Some(last) if last.key == key => last.count += 1,
                _ => groups.push(Group { key, count: 1 }),
            }
        }
    }
    let total = rows.len();
    let suggestions = rows
        .iter()
        .filter(|r| r.cells.values().any(|c| c.ghost.is_some()))
        .count();
    let limit = query.limit.unwrap_or(500).clamp(1, 100_000);
    let offset = query.offset.unwrap_or(0);
    let rows: Vec<Row> = rows.into_iter().skip(offset).take(limit).collect();
    let columns = if chosen.len() == 1 {
        chosen[0].fields.clone()
    } else {
        Vec::new()
    };
    Ok(Answer {
        types: chosen,
        columns,
        rows,
        total,
        groups,
        suggestions,
        view_hint: if total > LIST_ABOVE { "list" } else { "table" }.into(),
        terms,
    })
}

/// Export a query's rows (02 §4.5: CSV, Markdown table, JSON).
pub fn export(a: &Answer, format: &str) -> Result<String> {
    let cols: Vec<&Field> = a.columns.iter().collect();
    let head: Vec<String> = std::iter::once("Name".to_string())
        .chain(if cols.is_empty() {
            vec!["Type".to_string()]
        } else {
            Vec::new()
        })
        .chain(cols.iter().map(|f| f.label.clone()))
        .collect();
    let line = |r: &Row| -> Vec<String> {
        std::iter::once(r.name.clone())
            .chain(if cols.is_empty() {
                vec![r.kind.clone()]
            } else {
                Vec::new()
            })
            .chain(cols.iter().map(|f| {
                r.cells
                    .get(&f.key)
                    .map(|c| c.display.clone())
                    .unwrap_or_default()
            }))
            .collect()
    };
    Ok(match format {
        "csv" => {
            let q = |s: &str| {
                // a leading = + - @ would be read as a formula by a spreadsheet
                let s = if s.starts_with(['=', '+', '-', '@']) {
                    format!("'{s}")
                } else {
                    s.to_string()
                };
                if s.contains([',', '"', '\n']) {
                    format!("\"{}\"", s.replace('"', "\"\""))
                } else {
                    s
                }
            };
            let mut out = head.iter().map(|h| q(h)).collect::<Vec<_>>().join(",");
            out.push('\n');
            for r in &a.rows {
                out.push_str(&line(r).iter().map(|c| q(c)).collect::<Vec<_>>().join(","));
                out.push('\n');
            }
            out
        }
        "md" | "markdown" => {
            let esc = |s: &str| s.replace('|', "\\|").replace('\n', " ");
            let mut out = format!(
                "| {} |\n",
                head.iter().map(|h| esc(h)).collect::<Vec<_>>().join(" | ")
            );
            out.push_str(&format!("|{}\n", " --- |".repeat(head.len())));
            for r in &a.rows {
                out.push_str(&format!(
                    "| {} |\n",
                    line(r)
                        .iter()
                        .map(|c| esc(c))
                        .collect::<Vec<_>>()
                        .join(" | ")
                ));
            }
            out
        }
        "json" => serde_json::to_string_pretty(&json!({
            "columns": head,
            "rows": a.rows.iter().map(|r| {
                let mut m = serde_json::Map::new();
                m.insert("id".into(), json!(r.id));
                m.insert("name".into(), json!(r.name));
                m.insert("type".into(), json!(r.kind));
                for f in &cols {
                    m.insert(f.key.clone(), r.cells.get(&f.key).map_or(Value::Null, |c| c.value.clone()));
                }
                Value::Object(m)
            }).collect::<Vec<_>>(),
        }))?,
        other => {
            return Err(Error::Invalid(format!(
                "export as csv, md or json, not {other}"
            )))
        }
    })
}

/// A saved collection: a query with views (02 §4.1).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Saved {
    /// `col_…`
    pub id: String,
    /// Name.
    pub name: String,
    /// The query.
    pub query: Value,
    /// The view on open.
    pub view: String,
    /// View options (`board_field`, `calendar_field`, column widths, …).
    pub view_config: Value,
    /// UTC ms.
    pub updated_at: i64,
}

fn saved_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Saved> {
    Ok(Saved {
        id: r.get(0)?,
        name: r.get(1)?,
        query: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or(Value::Null),
        view: r.get(3)?,
        view_config: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or(Value::Null),
        updated_at: r.get(5)?,
    })
}

/// The saved collections, newest first.
pub fn list_saved(conn: &Connection) -> Result<Vec<Saved>> {
    let mut st = conn.prepare(
        "SELECT id, name, filter_json, view, view_config, updated_at FROM collections ORDER BY updated_at DESC",
    )?;
    let rows = st.query_map([], saved_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// One saved collection.
pub fn get_saved(conn: &Connection, id: &str) -> Result<Saved> {
    conn.query_row(
        "SELECT id, name, filter_json, view, view_config, updated_at FROM collections WHERE id = ?1",
        [id],
        saved_row,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.to_string()))
}

fn check_view(view: &str) -> Result<()> {
    if super::VIEWS.contains(&view) {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "a view is one of {}",
            super::VIEWS.join(", ")
        )))
    }
}

/// Save a query as a collection.
pub fn save(
    conn: &Connection,
    name: &str,
    query: &Query,
    view: &str,
    view_config: &Value,
    now: i64,
) -> Result<Saved> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(Error::Invalid(
            "a collection name is 1 to 120 characters".into(),
        ));
    }
    check_view(view)?;
    let terms = parse(&query.q)?;
    let (want, _) = type_set(conn, &terms)?;
    let id = new_id("col");
    conn.execute(
        "INSERT INTO collections(id, name, type_key, filter_json, view, view_config, created_by, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'user', ?7, ?7)",
        params![
            id,
            name,
            (want.len() == 1).then(|| want[0].clone()),
            serde_json::to_string(query)?,
            view,
            view_config.to_string(),
            now
        ],
    )?;
    get_saved(conn, &id)
}

/// Change a saved collection (name, query, view, view options).
pub fn update_saved(
    conn: &Connection,
    id: &str,
    name: Option<&str>,
    query: Option<&Query>,
    view: Option<&str>,
    view_config: Option<&Value>,
    now: i64,
) -> Result<Saved> {
    get_saved(conn, id)?;
    if let Some(n) = name {
        let n = n.trim();
        if n.is_empty() || n.chars().count() > 120 {
            return Err(Error::Invalid(
                "a collection name is 1 to 120 characters".into(),
            ));
        }
        conn.execute(
            "UPDATE collections SET name = ?2 WHERE id = ?1",
            params![id, n],
        )?;
    }
    if let Some(q) = query {
        parse(&q.q)?;
        conn.execute(
            "UPDATE collections SET filter_json = ?2 WHERE id = ?1",
            params![id, serde_json::to_string(q)?],
        )?;
    }
    if let Some(v) = view {
        check_view(v)?;
        conn.execute(
            "UPDATE collections SET view = ?2 WHERE id = ?1",
            params![id, v],
        )?;
    }
    if let Some(c) = view_config {
        conn.execute(
            "UPDATE collections SET view_config = ?2 WHERE id = ?1",
            params![id, c.to_string()],
        )?;
    }
    conn.execute(
        "UPDATE collections SET updated_at = ?2 WHERE id = ?1",
        params![id, now],
    )?;
    get_saved(conn, id)
}

/// Delete a saved collection (its entities stay).
pub fn delete_saved(conn: &Connection, id: &str) -> Result<()> {
    if conn.execute("DELETE FROM collections WHERE id = ?1", [id])? == 0 {
        return Err(Error::NotFound(id.to_string()));
    }
    Ok(())
}

/// The entity ids of a saved collection (a selection, 02 §2.1), at most `max`.
pub fn run_saved(conn: &Connection, id: &str, max: usize) -> Result<Vec<String>> {
    let s = get_saved(conn, id)?;
    let mut q: Query = serde_json::from_value(s.query).unwrap_or_default();
    q.limit = Some(max.min(100_000));
    q.offset = None;
    let tz = jiff::tz::TimeZone::system();
    let today = tz.to_datetime(jiff::Timestamp::now()).date();
    Ok(run(conn, &q, today)?
        .rows
        .into_iter()
        .map(|r| r.id)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_read_operators_quotes_and_negation() {
        let t = parse("rating>=4 year<2000 status!=read -tag:essay \"two words\"").unwrap();
        assert_eq!(t[0].key.as_deref(), Some("rating"));
        assert_eq!(t[0].op, Op::Ge);
        assert_eq!(t[1].op, Op::Lt);
        assert_eq!(t[2].op, Op::Not);
        assert!(t[3].negated && t[3].key.as_deref() == Some("tag"));
        assert_eq!(t[4].value, "two words");
        assert!(parse("author:\"open").is_err());
        assert_eq!(parse("-").unwrap()[0].value, "-");
    }

    #[test]
    fn values_compare_with_empty_last() {
        assert_eq!(cmp_values(&json!(1), &json!(2)), Ordering::Less);
        assert_eq!(cmp_values(&Value::Null, &json!(2)), Ordering::Greater);
        assert_eq!(
            num(&json!("2026-01-02")).unwrap() - num(&json!("2026-01-01")).unwrap(),
            1.0
        );
    }
}

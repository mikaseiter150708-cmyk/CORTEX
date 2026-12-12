//! Validation of an answer (05 §3.3):
//!
//! 1. [`extract_json`] — parse; a free-text answer is cut from the first `{` to the last `}` first.
//! 2. [`check_schema`] — against the JSON schema of the step.
//! 3. Semantic checks that hold for every step: [`check_handles`] (every handle exists in the input),
//!    [`verify_evidence`] (every quote stands in the record it names: exact, then normalised, then
//!    fuzzy at 0.90) and [`check_confidences`].
//!
//! The schema check is a small validator written here, not a full Draft 2020-12 implementation. It
//! covers what the schemas of 05 use: `type` (also as a list), `enum`, `const`, `properties`,
//! `required`, `additionalProperties` (boolean or schema), `items`, `minItems`, `maxItems`, `minimum`,
//! `maximum`, `exclusiveMinimum`, `exclusiveMaximum`, `minLength`, `maxLength`, `pattern`, `format`
//! (`date`, `date-time`), `anyOf`, `oneOf`, `allOf` and local `$ref` (`#/$defs/…`, `#/definitions/…`).
//! Annotations (`$id`, `$schema`, `title`, `description`, `default`, `examples`) are ignored. A schema
//! that uses any other keyword is refused by [`unsupported_keywords`] before a call is made, so nothing
//! is ever "validated" by a rule this code does not know.

use regex::Regex;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use unicode_normalization::UnicodeNormalization as _;

/// Longest list of messages handed to the repair turn (§3.4).
pub const MAX_REPAIR_ERRORS: usize = 5;
/// Lowest similarity for a fuzzy quote match.
pub const FUZZY_MIN: f64 = 0.90;

/// Parse an answer. A free-text answer is cut from the first `{` to the last `}`.
pub fn extract_json(text: &str) -> Result<Value, String> {
    let t = text.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        return Ok(v);
    }
    match (t.find('{'), t.rfind('}')) {
        (Some(a), Some(b)) if a < b => {
            serde_json::from_str::<Value>(&t[a..=b]).map_err(|e| format!("not valid JSON: {e}"))
        }
        _ => Err("no JSON object in the answer".into()),
    }
}

const KNOWN: [&str; 21] = [
    "type",
    "enum",
    "const",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "minItems",
    "maxItems",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "minLength",
    "maxLength",
    "pattern",
    "format",
    "anyOf",
    "oneOf",
    "allOf",
    "$ref",
];
const ANNOTATIONS: [&str; 8] = [
    "$id",
    "$schema",
    "$defs",
    "definitions",
    "title",
    "description",
    "default",
    "examples",
];

/// Keywords of a schema this validator does not cover (sorted, each once). Not empty: do not use the
/// schema.
#[must_use]
pub fn unsupported_keywords(schema: &Value) -> Vec<String> {
    fn walk(s: &Value, out: &mut Vec<String>) {
        let Value::Object(m) = s else { return };
        for (k, v) in m {
            match k.as_str() {
                "properties" | "$defs" | "definitions" => {
                    if let Value::Object(p) = v {
                        for s in p.values() {
                            walk(s, out);
                        }
                    }
                }
                "items" | "additionalProperties" => walk(v, out),
                "anyOf" | "oneOf" | "allOf" => {
                    if let Value::Array(a) = v {
                        for s in a {
                            walk(s, out);
                        }
                    }
                }
                "format" => {
                    if !matches!(v.as_str(), Some("date" | "date-time")) {
                        out.push(format!("format: {}", v.as_str().unwrap_or("?")));
                    }
                }
                "$ref" => {
                    let ok = v.as_str().is_some_and(|r| {
                        r.starts_with("#/$defs/") || r.starts_with("#/definitions/")
                    });
                    if !ok {
                        out.push(format!("$ref: {}", v.as_str().unwrap_or("?")));
                    }
                }
                k if KNOWN.contains(&k) || ANNOTATIONS.contains(&k) => {}
                other => out.push(other.to_string()),
            }
        }
    }
    let mut out = Vec::new();
    walk(schema, &mut out);
    out.sort();
    out.dedup();
    out
}

fn type_matches(t: &str, v: &Value) -> bool {
    match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0),
        _ => false,
    }
}

fn is_date(s: &str) -> bool {
    s.parse::<jiff::civil::Date>().is_ok() && s.len() == 10
}

fn is_date_time(s: &str) -> bool {
    s.parse::<jiff::Timestamp>().is_ok()
        || s.parse::<jiff::civil::DateTime>()
            .is_ok_and(|_| s.contains('T'))
}

fn resolve<'a>(root: &'a Value, r: &str) -> Option<&'a Value> {
    root.pointer(r.strip_prefix('#')?)
}

/// One place in the walk: the whole schema (for `$ref`), the path of the value and the depth.
#[derive(Clone, Copy)]
struct At<'a> {
    root: &'a Value,
    path: &'a str,
    depth: u32,
}

type Schema = Map<String, Value>;

fn check_number(s: &Schema, n: f64, at: At<'_>, errs: &mut Vec<String>) {
    let bound = |k: &str| s.get(k).and_then(Value::as_f64);
    if bound("minimum").is_some_and(|m| n < m) || bound("exclusiveMinimum").is_some_and(|m| n <= m)
    {
        errs.push(format!("{}: below the minimum", at.path));
    }
    if bound("maximum").is_some_and(|m| n > m) || bound("exclusiveMaximum").is_some_and(|m| n >= m)
    {
        errs.push(format!("{}: above the maximum", at.path));
    }
}

fn check_string(s: &Schema, text: &str, at: At<'_>, errs: &mut Vec<String>) {
    let path = at.path;
    let len = text.chars().count() as u64;
    let limit = |k: &str| s.get(k).and_then(Value::as_u64);
    if limit("minLength").is_some_and(|m| len < m) {
        errs.push(format!("{path}: shorter than minLength"));
    }
    if limit("maxLength").is_some_and(|m| len > m) {
        errs.push(format!("{path}: longer than maxLength"));
    }
    if let Some(p) = s.get("pattern").and_then(Value::as_str) {
        match Regex::new(p) {
            Ok(re) if re.is_match(text) => {}
            Ok(_) => errs.push(format!("{path}: does not match the pattern {p}")),
            Err(_) => errs.push(format!("{path}: schema pattern is not a valid expression")),
        }
    }
    match s.get("format").and_then(Value::as_str) {
        Some("date") if !is_date(text) => errs.push(format!("{path}: not an ISO 8601 date")),
        Some("date-time") if !is_date_time(text) => {
            errs.push(format!("{path}: not an ISO 8601 date-time"));
        }
        _ => {}
    }
}

fn check_array(s: &Schema, items: &[Value], at: At<'_>, errs: &mut Vec<String>) {
    let path = at.path;
    let len = items.len() as u64;
    let limit = |k: &str| s.get(k).and_then(Value::as_u64);
    if limit("minItems").is_some_and(|m| len < m) {
        errs.push(format!("{path}: fewer items than minItems"));
    }
    if limit("maxItems").is_some_and(|m| len > m) {
        errs.push(format!("{path}: more items than maxItems"));
    }
    if let Some(item_schema) = s.get("items") {
        for (i, item) in items.iter().enumerate() {
            let sub = format!("{path}[{i}]");
            check(item_schema, item, at.at(&sub), errs);
        }
    }
}

fn check_object(s: &Schema, obj: &Map<String, Value>, at: At<'_>, errs: &mut Vec<String>) {
    let path = at.path;
    if let Some(Value::Array(req)) = s.get("required") {
        for name in req.iter().filter_map(Value::as_str) {
            if !obj.contains_key(name) {
                errs.push(format!("{path}: missing \"{name}\""));
            }
        }
    }
    let props = s.get("properties").and_then(Value::as_object);
    for (name, value) in obj {
        let sub = format!("{path}.{name}");
        if let Some(ps) = props.and_then(|p| p.get(name)) {
            check(ps, value, at.at(&sub), errs);
        } else {
            match s.get("additionalProperties") {
                Some(Value::Bool(false)) => errs.push(format!("{sub}: unknown field")),
                Some(extra @ Value::Object(_)) => check(extra, value, at.at(&sub), errs),
                _ => {}
            }
        }
    }
}

fn check_combined(s: &Schema, v: &Value, at: At<'_>, errs: &mut Vec<String>) {
    let path = at.path;
    let deeper = At {
        depth: at.depth + 1,
        ..at
    };
    let passes = |sub: &Value| {
        let mut e = Vec::new();
        check(sub, v, deeper, &mut e);
        e.is_empty()
    };
    if let Some(Value::Array(all)) = s.get("allOf") {
        for sub in all {
            check(sub, v, deeper, errs);
        }
    }
    if let Some(Value::Array(any)) = s.get("anyOf") {
        if !any.iter().any(passes) {
            errs.push(format!("{path}: matches none of the allowed shapes"));
        }
    }
    if let Some(Value::Array(one)) = s.get("oneOf") {
        let n = one.iter().filter(|sub| passes(sub)).count();
        if n != 1 {
            errs.push(format!(
                "{path}: must match exactly one of the allowed shapes, matches {n}"
            ));
        }
    }
}

impl<'a> At<'a> {
    /// One level down, at another path.
    fn at(self, path: &'a str) -> Self {
        Self {
            root: self.root,
            path,
            depth: self.depth + 1,
        }
    }
}

fn check(schema: &Value, v: &Value, at: At<'_>, errs: &mut Vec<String>) {
    let path = at.path;
    let Value::Object(s) = schema else {
        if schema == &Value::Bool(false) {
            errs.push(format!("{path}: not allowed"));
        }
        return;
    };
    if at.depth > 64 {
        errs.push(format!("{path}: schema nested too deeply"));
        return;
    }
    if let Some(r) = s.get("$ref").and_then(Value::as_str) {
        match resolve(at.root, r) {
            Some(target) => check(
                target,
                v,
                At {
                    depth: at.depth + 1,
                    ..at
                },
                errs,
            ),
            None => errs.push(format!("{path}: unknown $ref {r}")),
        }
    }
    match s.get("type") {
        Some(Value::String(t)) if !type_matches(t, v) => {
            errs.push(format!("{path}: expected {t}"));
            return;
        }
        Some(Value::Array(ts))
            if !ts
                .iter()
                .filter_map(Value::as_str)
                .any(|t| type_matches(t, v)) =>
        {
            let names: Vec<&str> = ts.iter().filter_map(Value::as_str).collect();
            errs.push(format!("{path}: expected one of {}", names.join(", ")));
            return;
        }
        _ => {}
    }
    if let Some(Value::Array(allowed)) = s.get("enum") {
        if !allowed.contains(v) {
            errs.push(format!("{path}: not one of the allowed values"));
        }
    }
    if let Some(c) = s.get("const") {
        if c != v {
            errs.push(format!("{path}: must be {c}"));
        }
    }
    match v {
        Value::Number(n) => {
            if let Some(n) = n.as_f64() {
                check_number(s, n, at, errs);
            }
        }
        Value::String(text) => check_string(s, text, at, errs),
        Value::Array(items) => check_array(s, items, at, errs),
        Value::Object(obj) => check_object(s, obj, at, errs),
        Value::Null | Value::Bool(_) => {}
    }
    check_combined(s, v, at, errs);
}

/// Check a value against a schema. Empty: valid. Paths start at `$`.
#[must_use]
pub fn check_schema(schema: &Value, value: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    let at = At {
        root: schema,
        path: "$",
        depth: 0,
    };
    check(schema, value, at, &mut errs);
    errs
}

/// Every string under a key named `key` (default `r`), directly or in a list, must be a handle of the
/// input. Returns one message per unknown handle.
#[must_use]
pub fn check_handles<S: std::hash::BuildHasher>(
    value: &Value,
    key: &str,
    known: &std::collections::HashSet<String, S>,
) -> Vec<String> {
    fn walk<S: std::hash::BuildHasher>(
        v: &Value,
        key: &str,
        known: &std::collections::HashSet<String, S>,
        out: &mut Vec<String>,
    ) {
        match v {
            Value::Object(m) => {
                for (k, child) in m {
                    if k == key {
                        let handles: Vec<&str> = match child {
                            Value::String(s) => vec![s.as_str()],
                            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
                            _ => Vec::new(),
                        };
                        for h in handles {
                            if !known.contains(h) {
                                out.push(format!("unknown record handle \"{h}\""));
                            }
                        }
                    }
                    walk(child, key, known, out);
                }
            }
            Value::Array(a) => a.iter().for_each(|c| walk(c, key, known, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(value, key, known, &mut out);
    out.sort();
    out.dedup();
    out
}

/// Every number under a key named `confidence` or ending in `_conf` must lie in `[0, 1]`.
#[must_use]
pub fn check_confidences(value: &Value) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                for (k, child) in m {
                    if k == "confidence" || k.ends_with("_conf") {
                        if let Some(n) = child.as_f64() {
                            if !(0.0..=1.0).contains(&n) {
                                out.push(format!("\"{k}\" must be between 0 and 1"));
                            }
                        }
                    }
                    walk(child, out);
                }
            }
            Value::Array(a) => a.iter().for_each(|c| walk(c, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(value, &mut out);
    out
}

/// Normalised text for the quote check with, for each character, the index of the original character it
/// came from: NFKC, typographic quotes straightened, lower case, runs of white space as one blank.
fn normalise(text: &str) -> (Vec<char>, Vec<usize>) {
    let mut chars = Vec::new();
    let mut origin = Vec::new();
    let mut last_space = true;
    for (i, c) in text.chars().enumerate() {
        for n in std::iter::once(c).nfkc() {
            let n = match n {
                '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{201f}' | '\u{ab}' | '\u{bb}' => '"',
                '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}' | '\u{2039}' | '\u{203a}' => '\'',
                other => other,
            };
            if n.is_whitespace() {
                if !last_space {
                    chars.push(' ');
                    origin.push(i);
                }
                last_space = true;
                continue;
            }
            last_space = false;
            for l in n.to_lowercase() {
                chars.push(l);
                origin.push(i);
            }
        }
    }
    while chars.last() == Some(&' ') {
        chars.pop();
        origin.pop();
    }
    (chars, origin)
}

fn find_sub(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + usize::from(ca != cb))
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Sellers' approximate search: for every end position `j + 1` in `hay`, the least number of edits
/// that turn `needle` into some stretch of `hay` ending there.
fn sellers(hay: &[char], needle: &[char]) -> Vec<usize> {
    let m = needle.len();
    let mut col: Vec<usize> = (0..=m).collect();
    let mut out = Vec::with_capacity(hay.len());
    for hc in hay {
        let mut diag = col[0];
        col[0] = 0;
        for i in 1..=m {
            let up = col[i];
            col[i] = (diag + usize::from(needle[i - 1] != *hc))
                .min(up + 1)
                .min(col[i - 1] + 1);
            diag = up;
        }
        out.push(col[m]);
    }
    out
}

/// Fuzzy position of a quote: accepted when a window of the quote's length reaches a normalised
/// Levenshtein similarity of [`FUZZY_MIN`]; the returned range is the stretch the quote really aligns
/// with (it can be a few characters longer or shorter than the quote). The candidates come from an
/// approximate search, so long texts stay cheap.
fn find_fuzzy(hay: &[char], needle: &[char]) -> Option<(usize, usize)> {
    let m = needle.len();
    if m < 8 || hay.len() < m {
        return None;
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "quote lengths are small"
    )]
    let allowed = ((m as f64) * (1.0 - FUZZY_MIN)).floor() as usize;
    let by_end = sellers(hay, needle);
    // the acceptance test of the spec: a window of the same length
    let mut window: Option<(usize, usize)> = None;
    for (j, d) in by_end.iter().enumerate() {
        if *d > allowed {
            continue;
        }
        for shift in 0..=(2 * allowed) {
            let Some(e) = (j + 1 + allowed).checked_sub(shift) else {
                continue;
            };
            if e < m || e > hay.len() {
                continue;
            }
            let d = levenshtein(needle, &hay[e - m..e]);
            if d <= allowed && window.is_none_or(|(bd, _)| d < bd) {
                window = Some((d, e));
            }
        }
    }
    let (_, window_end) = window?;
    // the exact stretch: best end near the window, then the best start by the same search backwards
    let lo = window_end.saturating_sub(allowed).max(1);
    let hi = (window_end + allowed).min(hay.len());
    let end = (lo..=hi).min_by_key(|e| (by_end[e - 1], e.abs_diff(window_end)))?;
    let from = end.saturating_sub(m + allowed);
    let rev_hay: Vec<char> = hay[from..end].iter().rev().copied().collect();
    let rev_needle: Vec<char> = needle.iter().rev().copied().collect();
    let by_len = sellers(&rev_hay, &rev_needle);
    let len = (1..=rev_hay.len()).min_by_key(|l| (by_len[l - 1], l.abs_diff(m)))?;
    Some((end - len, end))
}

/// Where a quote stands in a record text, as character offsets `[start, end)` into the text: exact
/// first; then normalised; then fuzzy. `None`: the quote is not in the record.
#[must_use]
pub fn find_quote(quote: &str, text: &str) -> Option<(usize, usize)> {
    if quote.trim().is_empty() {
        return None;
    }
    if let Some(b) = text.find(quote) {
        let start = text[..b].chars().count();
        return Some((start, start + quote.chars().count()));
    }
    let (hay, origin) = normalise(text);
    let (needle, _) = normalise(quote);
    let (at, end) = find_sub(&hay, &needle)
        .map(|at| (at, at + needle.len()))
        .or_else(|| find_fuzzy(&hay, &needle))?;
    Some((origin[at], origin[end - 1] + 1))
}

/// What the quote check did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EvidenceReport {
    /// Quotes found; they now carry `quote_start`, `quote_end` and `record_id`.
    pub verified: usize,
    /// Quotes not found in their record; the items were removed.
    pub dropped: usize,
}

/// Check every evidence item — an object with a handle under `r` and a `quote` — against the text of
/// its record. A found quote gets `quote_start` / `quote_end` (character offsets in `records.text`) and
/// `record_id`; an item whose quote is not in the record is removed from its list (a step then drops
/// objects left without evidence). `texts` maps a handle to `(record id, full record text)`.
pub fn verify_evidence(
    value: &mut Value,
    texts: &BTreeMap<String, (String, String)>,
) -> EvidenceReport {
    fn item(
        m: &mut Map<String, Value>,
        texts: &BTreeMap<String, (String, String)>,
    ) -> Option<bool> {
        let handle = m.get("r")?.as_str()?;
        let quote = m.get("quote")?.as_str()?;
        let Some((id, text)) = texts.get(handle) else {
            return Some(false);
        };
        let Some((start, end)) = find_quote(quote, text) else {
            return Some(false);
        };
        m.insert("quote_start".into(), start.into());
        m.insert("quote_end".into(), end.into());
        m.insert("record_id".into(), id.clone().into());
        Some(true)
    }
    fn walk(v: &mut Value, texts: &BTreeMap<String, (String, String)>, rep: &mut EvidenceReport) {
        match v {
            Value::Array(a) => {
                a.retain_mut(|child| {
                    let verdict = match child {
                        Value::Object(m) => item(m, texts),
                        _ => None,
                    };
                    match verdict {
                        Some(true) => rep.verified += 1,
                        Some(false) => {
                            rep.dropped += 1;
                            return false;
                        }
                        None => walk(child, texts, rep),
                    }
                    true
                });
            }
            Value::Object(m) => m.values_mut().for_each(|c| walk(c, texts, rep)),
            _ => {}
        }
    }
    let mut rep = EvidenceReport::default();
    walk(value, texts, &mut rep);
    rep
}

/// Put the record id next to every handle: each object with a string field `r` naming a known
/// handle gets `record_id`. Handles repeat from call to call (`r1`, `r2`, …), so a step must store
/// `record_id` and never `r`. Returns how many `r` fields named no record of this call; those
/// objects get no `record_id`.
pub fn attach_record_ids(value: &mut Value, texts: &BTreeMap<String, (String, String)>) -> u32 {
    let mut unknown = 0;
    match value {
        Value::Array(a) => {
            for child in a {
                unknown += attach_record_ids(child, texts);
            }
        }
        Value::Object(m) => {
            let handle = m.get("r").and_then(Value::as_str);
            let id = handle.and_then(|h| texts.get(h)).map(|(id, _)| id.clone());
            if handle.is_some() && id.is_none() {
                unknown += 1;
            }
            if let Some(id) = id {
                m.insert("record_id".into(), id.into());
            }
            for child in m.values_mut() {
                unknown += attach_record_ids(child, texts);
            }
        }
        _ => {}
    }
    unknown
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;

    #[test]
    fn every_handle_gets_its_record_id_and_a_foreign_one_is_counted() {
        let mut texts = BTreeMap::new();
        texts.insert("r3".to_string(), ("rec_C".to_string(), "c".to_string()));
        texts.insert("r4".to_string(), ("rec_D".to_string(), "d".to_string()));
        // the second half of a split call: numbering starts at r3
        let mut v = json!({"items": [
            {"r": "r3", "kind": "decision"},
            {"r": "r4", "kind": "question", "evidence": [{"r": "r3", "note": "x"}]},
            {"r": "r1", "kind": "fact"},
            {"other": 1}
        ]});
        assert_eq!(attach_record_ids(&mut v, &texts), 1);
        assert_eq!(v["items"][0]["record_id"], "rec_C");
        assert_eq!(v["items"][1]["record_id"], "rec_D");
        assert_eq!(v["items"][1]["evidence"][0]["record_id"], "rec_C");
        assert!(v["items"][2].get("record_id").is_none());
        assert!(v["items"][3].get("record_id").is_none());
    }

    #[test]
    fn json_is_cut_out_of_free_text() {
        assert_eq!(extract_json("{\"a\": 1}").unwrap(), json!({"a": 1}));
        assert_eq!(
            extract_json("Here you go:\n```json\n{\"a\": {\"b\": [1, 2]}}\n```\nDone.").unwrap(),
            json!({"a": {"b": [1, 2]}})
        );
        assert!(extract_json("no braces at all").is_err());
        assert!(extract_json("{\"a\": ").is_err());
        assert!(extract_json("} backwards {").is_err());
    }

    /// The classification schema of 05 §4.5, word for word.
    fn classify_schema() -> Value {
        json!({
          "$id": "cortex/classify.v2",
          "type": "object",
          "required": ["items"],
          "properties": {
            "items": {
              "type": "array",
              "items": {
                "type": "object",
                "required": ["r", "kind", "kind_conf", "space", "space_conf", "project", "project_conf", "lang", "importance"],
                "additionalProperties": false,
                "properties": {
                  "r": { "type": "string", "pattern": "^r[0-9]+$" },
                  "kind": { "enum": ["question","answer","code","error","decision","idea","fact","plan","correction","praise","file","log"] },
                  "kind_conf": { "type": "number", "minimum": 0, "maximum": 1 },
                  "space": { "type": ["string","null"] },
                  "space_conf": { "type": "number", "minimum": 0, "maximum": 1 },
                  "project": { "type": ["string","null"] },
                  "project_conf": { "type": "number", "minimum": 0, "maximum": 1 },
                  "lang": { "type": "string", "pattern": "^[a-z]{2}(-[A-Z]{2})?$" },
                  "importance": { "type": "number", "minimum": 0, "maximum": 1 }
                }
              }
            }
          }
        })
    }

    fn item() -> Value {
        json!({"r": "r1", "kind": "correction", "kind_conf": 0.9, "space": "business", "space_conf": 0.8,
               "project": null, "project_conf": 0, "lang": "de", "importance": 0.7})
    }

    #[test]
    fn the_classification_schema_of_the_spec() {
        type Edit<'a> = &'a dyn Fn(&mut Value);
        let s = classify_schema();
        assert!(
            unsupported_keywords(&s).is_empty(),
            "{:?}",
            unsupported_keywords(&s)
        );
        assert!(
            check_schema(&s, &json!({"items": [item()]})).is_empty(),
            "{:?}",
            check_schema(&s, &json!({"items": [item()]}))
        );
        assert!(
            check_schema(&s, &json!({"items": []})).is_empty(),
            "{:?}",
            check_schema(&s, &json!({"items": []}))
        );
        let broken = |f: &dyn Fn(&mut Value)| {
            let mut i = item();
            f(&mut i);
            check_schema(&s, &json!({"items": [i]}))
        };
        let table: [(Edit<'_>, &str); 8] = [
            (
                &|i| i["kind"] = json!("joke"),
                "$.items[0].kind: not one of the allowed values",
            ),
            (
                &|i| i["kind_conf"] = json!(1.2),
                "$.items[0].kind_conf: above the maximum",
            ),
            (
                &|i| i["importance"] = json!(-0.1),
                "$.items[0].importance: below the minimum",
            ),
            (
                &|i| i["r"] = json!("rec_01"),
                "$.items[0].r: does not match the pattern ^r[0-9]+$",
            ),
            (
                &|i| i["lang"] = json!("German"),
                "$.items[0].lang: does not match the pattern ^[a-z]{2}(-[A-Z]{2})?$",
            ),
            (
                &|i| i["space"] = json!(3),
                "$.items[0].space: expected one of string, null",
            ),
            (
                &|i| i["extra"] = json!(true),
                "$.items[0].extra: unknown field",
            ),
            (
                &|i| {
                    i.as_object_mut().unwrap().remove("lang");
                },
                "$.items[0]: missing \"lang\"",
            ),
        ];
        for (f, want) in table {
            assert_eq!(broken(f), [want]);
        }
        assert_eq!(check_schema(&s, &json!({})), ["$: missing \"items\""]);
        assert_eq!(check_schema(&s, &json!([])), ["$: expected object"]);
        assert_eq!(
            check_schema(&s, &json!({"items": {}})),
            ["$.items: expected array"]
        );
    }

    #[test]
    fn the_other_keywords() {
        let s = json!({
            "type": "object",
            "$defs": {"ev": {"type": "object", "required": ["r", "quote"],
                             "properties": {"r": {"type": "string"},
                                            "quote": {"type": "string", "minLength": 8, "maxLength": 20}}}},
            "properties": {
                "evidence": {"type": "array", "minItems": 1, "maxItems": 2, "items": {
                    "oneOf": [{"required": ["r", "quote"]}, {"required": ["object_ref"]}]}},
                "first": {"$ref": "#/$defs/ev"},
                "day": {"type": ["string", "null"], "format": "date"},
                "at": {"type": "string", "format": "date-time"},
                "n": {"type": "integer", "exclusiveMinimum": 0},
                "mode": {"const": "x"},
                "either": {"anyOf": [{"type": "string"}, {"type": "integer", "maximum": 3}]},
                "both": {"allOf": [{"type": "string"}, {"minLength": 2}]}
            },
            "additionalProperties": {"type": "boolean"}
        });
        assert!(
            unsupported_keywords(&s).is_empty(),
            "{:?}",
            unsupported_keywords(&s)
        );
        let ok = json!({
            "evidence": [{"r": "r1", "quote": "abc"}, {"object_ref": "F1"}],
            "first": {"r": "r1", "quote": "long enough"},
            "day": "2026-11-30", "at": "2026-11-28T21:14:03Z", "n": 2, "mode": "x",
            "either": 3, "both": "ab", "flag": true
        });
        assert_eq!(check_schema(&s, &ok), Vec::<String>::new());
        let table = [
            (
                json!({"evidence": []}),
                "$.evidence: fewer items than minItems",
            ),
            (
                json!({"evidence": [{"r": "r1"}]}),
                "$.evidence[0]: must match exactly one of the allowed shapes, matches 0",
            ),
            (
                json!({"evidence": [{"r": "r1", "quote": "q", "object_ref": "F1"}]}),
                "$.evidence[0]: must match exactly one of the allowed shapes, matches 2",
            ),
            (
                json!({"first": {"r": "r1", "quote": "short"}}),
                "$.first.quote: shorter than minLength",
            ),
            (
                json!({"first": {"r": "r1", "quote": "much too long for this field"}}),
                "$.first.quote: longer than maxLength",
            ),
            (json!({"day": "30.11.2026"}), "$.day: not an ISO 8601 date"),
            (json!({"day": "2026-13-01"}), "$.day: not an ISO 8601 date"),
            (
                json!({"at": "yesterday"}),
                "$.at: not an ISO 8601 date-time",
            ),
            (json!({"n": 0}), "$.n: below the minimum"),
            (json!({"n": 1.5}), "$.n: expected integer"),
            (json!({"mode": "y"}), "$.mode: must be \"x\""),
            (
                json!({"either": 4}),
                "$.either: matches none of the allowed shapes",
            ),
            (json!({"both": "a"}), "$.both: shorter than minLength"),
            (json!({"flag": "yes"}), "$.flag: expected boolean"),
        ];
        for (value, want) in table {
            assert_eq!(check_schema(&s, &value), [want], "{value}");
        }
        assert!(
            check_schema(&s, &json!({"day": null})).is_empty(),
            "{:?}",
            check_schema(&s, &json!({"day": null}))
        );
        assert!(
            check_schema(&s, &json!({"at": "2026-11-28T21:14:03+01:00"})).is_empty(),
            "{:?}",
            check_schema(&s, &json!({"at": "2026-11-28T21:14:03+01:00"}))
        );
    }

    #[test]
    fn schemas_with_unknown_keywords_are_named() {
        let s = json!({
            "type": "object", "title": "x", "description": "y",
            "properties": {
                "if": {"type": "string"},
                "a": {"type": "array", "uniqueItems": true, "contains": {"type": "string"}},
                "b": {"not": {"type": "null"}},
                "c": {"type": "string", "format": "email"},
                "d": {"$ref": "https://example.test/schema.json"}
            },
            "patternProperties": {"^x": {}}
        });
        assert_eq!(
            unsupported_keywords(&s),
            [
                "$ref: https://example.test/schema.json",
                "contains",
                "format: email",
                "not",
                "patternProperties",
                "uniqueItems"
            ]
        );
    }

    #[test]
    fn handles_and_confidences() {
        let known: HashSet<String> = ["r1", "r2"].iter().map(ToString::to_string).collect();
        let v = json!({
            "items": [{"r": "r1", "evidence": [{"r": "r2", "quote": "x"}, {"r": "r9", "quote": "y"}]}],
            "sources": {"r": ["r1", "rec_01JF", "r9"]},
            "confidence": 1.5, "kind_conf": 0.5, "nested": [{"space_conf": -1}]
        });
        assert_eq!(
            check_handles(&v, "r", &known),
            [
                "unknown record handle \"r9\"",
                "unknown record handle \"rec_01JF\""
            ]
        );
        assert!(
            check_handles(&json!({"r": "r2", "x": [{"r": "r1"}]}), "r", &known).is_empty(),
            "{:?}",
            check_handles(&json!({"r": "r2", "x": [{"r": "r1"}]}), "r", &known)
        );
        assert_eq!(
            check_confidences(&v),
            [
                "\"confidence\" must be between 0 and 1",
                "\"space_conf\" must be between 0 and 1"
            ]
        );
    }

    const TEXT: &str = "Nein, frag bitte IMMER  bevor du einen langen Render startest. \u{201e}Das kostet\u{201c} sonst Stunden \u{2013} und Strom.";

    fn slice(text: &str, (a, b): (usize, usize)) -> String {
        text.chars().skip(a).take(b - a).collect()
    }

    #[test]
    fn quotes_exact_normalised_fuzzy() {
        // exact
        let q = "bevor du einen langen Render startest";
        let at = find_quote(q, TEXT).unwrap();
        assert_eq!(slice(TEXT, at), q);
        // normalised: case, collapsed blanks, straight quotes
        let at = find_quote(
            "frag bitte immer bevor du einen langen render startest. \"das kostet\" sonst",
            TEXT,
        )
        .unwrap();
        assert_eq!(slice(TEXT, at), "frag bitte IMMER  bevor du einen langen Render startest. \u{201e}Das kostet\u{201c} sonst");
        // fuzzy: two typos in 45 characters (similarity 0.96)
        let at = find_quote("frag bitte immer bevor du einen langn Rendr startest", TEXT).unwrap();
        assert_eq!(
            slice(TEXT, at),
            "frag bitte IMMER  bevor du einen langen Render startest"
        );
        // fuzzy with a typo at each end
        let at = find_quote(
            "frrag bitte immer bevor du einen langen render startes",
            TEXT,
        )
        .unwrap();
        assert_eq!(
            slice(TEXT, at),
            "frag bitte IMMER  bevor du einen langen Render startes"
        );
        // not there: other words, too far off, or empty
        assert_eq!(
            find_quote("frag bitte nie bevor du einen kurzen Export machst", TEXT),
            None
        );
        assert_eq!(find_quote("starte den Render sofort", TEXT), None);
        assert_eq!(find_quote("  ", TEXT), None);
        // offsets are characters, not bytes
        let at = find_quote("und Strom", TEXT).unwrap();
        assert_eq!(slice(TEXT, at), "und Strom");
        assert_eq!(at.1, TEXT.chars().count() - 1);
    }

    #[test]
    fn evidence_gets_offsets_or_is_dropped() {
        let mut texts = BTreeMap::new();
        texts.insert("r1".to_string(), ("rec_A".to_string(), TEXT.to_string()));
        texts.insert(
            "r2".to_string(),
            (
                "rec_B".to_string(),
                "Ich starte jetzt den Render.".to_string(),
            ),
        );
        let mut v = json!({"lessons": [{
        "rule": "Ask before long renders.",
        "evidence": [
            {"r": "r1", "role": "correction", "quote": "frag bitte IMMER  bevor du"},
            {"r": "r2", "role": "mistake", "quote": "Ich lösche jetzt alles"},
            {"r": "r7", "quote": "Ich starte jetzt"},
            {"object_ref": "F12"}
        ]}]});
        let rep = verify_evidence(&mut v, &texts);
        assert_eq!(
            rep,
            EvidenceReport {
                verified: 1,
                dropped: 2
            }
        );
        assert_eq!(
            v["lessons"][0]["evidence"],
            json!([
                {"r": "r1", "role": "correction", "quote": "frag bitte IMMER  bevor du",
                 "quote_start": 6, "quote_end": 32, "record_id": "rec_A"},
                {"object_ref": "F12"}
            ])
        );
    }
}

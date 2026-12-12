//! Collections & types (spec 02 §4): typed entities with fields, saved queries over them with the
//! views Table, Board, Calendar, Gallery and List, values that fill themselves from the record with
//! evidence, and the vault frontmatter that Obsidian can edit.
//!
//! * [`types`]: the types (twelve standard ones from the phase-8 migration, own ones) and their
//!   fields (§4.1–§4.3), with templates;
//! * [`values`]: one value per field and moment, bi-temporal (§4.4 rule 4): set by the person (sealed
//!   as an entry), suggested by the AI path (`source = ai`, ≥ 0.8 set, 0.6–0.8 in the Inbox, below
//!   dropped), accepted or rejected (a rejection is remembered); a person's value is never replaced
//!   by a suggestion (§4.4 rule 5);
//! * [`query`]: the filter syntax of §4.5 (`type:Book status:reading rating>=4 author:"Ursula"
//!   -tag:essay since:2026-01-01`), sorting on several levels, grouping, rollups (§4.2: count, sum,
//!   min, max, latest) and the exports CSV, Markdown table and JSON;
//! * [`fill`]: the job `fill_fields(type, scope)` without a model: rules read the evidence of each
//!   entity and propose values with their quote;
//! * [`vault`]: typed entities as notes with frontmatter (§4.6) and the way back from Obsidian.
//!
//! Nothing here touches the network; what a model could be given is decided by
//! [`crate::superset::for_model`] (02 §0.3: never sensitive fields such as e-mail addresses).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    reason = "ratings, counts, seconds and day numbers are small"
)]
#![allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::struct_excessive_bools,
    clippy::single_match_else,
    clippy::map_unwrap_or,
    clippy::redundant_closure_for_method_calls,
    clippy::implicit_hasher,
    reason = "SQL rows read into tuples, geometry in x/y/w/h, text built from parts, one operation per function as in notebooks"
)]

pub mod fill;
pub mod query;
pub mod types;
pub mod values;
pub mod vault;

pub use types::{Field, TypeInfo};
pub use values::{Cell, Suggested};

use crate::error::{Error, Result};
use serde_json::{json, Value};

/// Field types of 02 §4.2.
pub const FIELD_TYPES: [&str; 13] = [
    "text",
    "number",
    "date",
    "datetime",
    "select",
    "multi_select",
    "entity_ref",
    "url",
    "checkbox",
    "rating",
    "duration",
    "file",
    "rollup",
];

/// Views of a collection (02 §4.5).
pub const VIEWS: [&str; 5] = ["table", "board", "calendar", "gallery", "list"];

/// Collections with more entries than this open in the List view (02 §4.5).
pub const LIST_ABOVE: usize = 2_000;

/// `1h 20m` → 4,800 seconds; a plain number is seconds.
///
/// ```
/// use cortex_core::collections::parse_duration;
/// assert_eq!(parse_duration("1h 20m"), Some(4_800));
/// assert_eq!(parse_duration("95"), Some(95));
/// assert_eq!(parse_duration("2 hours"), None);
/// ```
#[must_use]
pub fn parse_duration(text: &str) -> Option<i64> {
    let t = text.trim();
    if let Ok(n) = t.parse::<i64>() {
        return (n >= 0).then_some(n);
    }
    let mut total = 0i64;
    let mut any = false;
    for part in t.split_whitespace() {
        let (num, unit) = part.split_at(part.find(|c: char| !c.is_ascii_digit())?);
        let n: i64 = num.parse().ok()?;
        total += n * match unit {
            "h" => 3_600,
            "m" | "min" => 60,
            "s" => 1,
            _ => return None,
        };
        any = true;
    }
    any.then_some(total)
}

/// 4,800 seconds → `1h 20m`.
#[must_use]
pub fn show_duration(secs: i64) -> String {
    let (h, m, s) = (secs / 3_600, (secs % 3_600) / 60, secs % 60);
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(format!("{h}h"));
    }
    if m > 0 {
        parts.push(format!("{m}m"));
    }
    if s > 0 || parts.is_empty() {
        parts.push(format!("{s}s"));
    }
    parts.join(" ")
}

/// A date as typed (02 §4.2: "natürliche Sprache"): `2026-03-14`, `today`, `yesterday`, `tomorrow`,
/// `next friday`, `friday`, `in 3 days`. `today` is the person's day.
///
/// ```
/// use cortex_core::collections::parse_date;
/// let today: jiff::civil::Date = "2026-12-06".parse().unwrap(); // a Sunday
/// assert_eq!(parse_date("next friday", today).unwrap().to_string(), "2026-12-11");
/// assert_eq!(parse_date("in 3 days", today).unwrap().to_string(), "2026-12-09");
/// assert_eq!(parse_date("2026-03-14", today).unwrap().to_string(), "2026-03-14");
/// assert!(parse_date("someday", today).is_none());
/// ```
#[must_use]
pub fn parse_date(text: &str, today: jiff::civil::Date) -> Option<jiff::civil::Date> {
    let t = text.trim().to_lowercase();
    if let Ok(d) = t.parse::<jiff::civil::Date>() {
        return Some(d);
    }
    let days = |n: i64| today.checked_add(jiff::Span::new().days(n)).ok();
    match t.as_str() {
        "today" => return Some(today),
        "yesterday" => return days(-1),
        "tomorrow" => return days(1),
        _ => {}
    }
    if let Some(n) = t
        .strip_prefix("in ")
        .and_then(|r| r.strip_suffix(" days").or_else(|| r.strip_suffix(" day")))
    {
        return days(n.trim().parse().ok()?);
    }
    let wd = t.strip_prefix("next ").unwrap_or(&t);
    let names = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    let want = names.iter().position(|n| *n == wd || n[..3] == *wd)? as i64 + 1;
    let now = i64::from(today.weekday().to_monday_one_offset());
    let mut ahead = (want - now).rem_euclid(7);
    if ahead == 0 {
        ahead = 7;
    }
    days(ahead)
}

/// Check and normalise a value for a field type (02 §4.2). `today` reads natural dates; entity
/// references come as `{"entity_id"}` (or a list of them for `multiple`).
pub fn normalise(field: &Field, value: &Value, today: jiff::civil::Date) -> Result<Value> {
    let bad = |what: &str| Error::Invalid(format!("{}: {what}", field.label));
    let s = || value.as_str().map(str::trim);
    Ok(match field.field_type.as_str() {
        "text" => {
            let t = s().ok_or_else(|| bad("text expected"))?;
            if t.chars().count() > 4_000 {
                return Err(bad("at most 4,000 characters"));
            }
            json!(t)
        }
        "number" => {
            let n = value
                .as_f64()
                .or_else(|| s().and_then(|t| t.replace(',', "").parse().ok()))
                .filter(|n: &f64| n.is_finite())
                .ok_or_else(|| bad("a number expected"))?;
            json!(n)
        }
        "date" => {
            let d = s()
                .and_then(|t| parse_date(t, today))
                .ok_or_else(|| bad("a date expected, e.g. 2026-03-14 or next friday"))?;
            json!(d.to_string())
        }
        "datetime" => {
            let t = s().ok_or_else(|| bad("a date and time expected"))?;
            let ts: jiff::Timestamp = t
                .parse()
                .or_else(|_| {
                    parse_date(t, today)
                        .ok_or(())
                        .and_then(|d| d.to_zoned_datetime(jiff::tz::TimeZone::UTC).map_err(|_| ()))
                        .map(|z| z.timestamp())
                })
                .map_err(|()| bad("a date and time expected, e.g. 2026-03-14T09:30:00Z"))?;
            json!(ts.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
        }
        "select" => {
            let t = s().ok_or_else(|| bad("one of the options expected"))?;
            let choice = field
                .choices
                .iter()
                .find(|c| c.eq_ignore_ascii_case(t))
                .ok_or_else(|| bad(&format!("{t} is not one of {}", field.choices.join(", "))))?;
            json!(choice)
        }
        "multi_select" => {
            let items: Vec<String> = match value {
                Value::Array(a) => a
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect(),
                Value::String(t) => t.split(',').map(|x| x.trim().to_string()).collect(),
                _ => return Err(bad("a list of options expected")),
            };
            let mut out = Vec::new();
            for t in items.iter().filter(|t| !t.is_empty()) {
                let c = field
                    .choices
                    .iter()
                    .find(|c| c.eq_ignore_ascii_case(t))
                    .ok_or_else(|| bad(&format!("{t} is not an option")))?;
                if !out.contains(c) {
                    out.push(c.clone());
                }
            }
            json!(out)
        }
        "entity_ref" => {
            let one = |v: &Value| -> Option<String> {
                v.get("entity_id")
                    .and_then(Value::as_str)
                    .or_else(|| v.as_str())
                    .filter(|id| id.starts_with("ent_"))
                    .map(str::to_string)
            };
            if field.multiple {
                let list: Vec<Value> = match value {
                    Value::Array(a) => a
                        .iter()
                        .map(|v| one(v).map(|id| json!({ "entity_id": id })))
                        .collect::<Option<_>>()
                        .ok_or_else(|| bad("entity ids expected"))?,
                    v => vec![
                        json!({ "entity_id": one(v).ok_or_else(|| bad("an entity id expected"))? }),
                    ],
                };
                json!(list)
            } else {
                json!({ "entity_id": one(value).ok_or_else(|| bad("an entity id expected"))? })
            }
        }
        "url" => {
            let t = s().ok_or_else(|| bad("a link expected"))?;
            if !(t.starts_with("https://") || t.starts_with("http://"))
                || t.len() > 2_048
                || t.contains(char::is_whitespace)
            {
                return Err(bad("a link starting with https:// expected"));
            }
            json!(t)
        }
        "checkbox" => json!(value
            .as_bool()
            .or_else(|| s().map(|t| matches!(t, "true" | "yes" | "1" | "x")))
            .ok_or_else(|| bad("yes or no expected"))?),
        "rating" => {
            let n = value
                .as_i64()
                .or_else(|| s().and_then(|t| t.parse().ok()))
                .ok_or_else(|| bad("0 to 5 expected"))?;
            if !(0..=field.max).contains(&n) {
                return Err(bad(&format!("0 to {} expected", field.max)));
            }
            json!(n)
        }
        "duration" => {
            let n = value
                .as_i64()
                .or_else(|| s().and_then(parse_duration))
                .filter(|n| *n >= 0)
                .ok_or_else(|| bad("a duration expected, e.g. 1h 20m"))?;
            json!(n)
        }
        "file" => {
            let p = value
                .get("path")
                .and_then(Value::as_str)
                .or_else(|| value.as_str())
                .map(str::trim)
                .ok_or_else(|| bad("a file in the vault expected"))?;
            if p.is_empty()
                || p.starts_with('/')
                || std::path::Path::new(p)
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(_)))
            {
                return Err(bad(
                    "a path inside the vault expected, e.g. Attachments/cover.jpg",
                ));
            }
            json!({ "path": p })
        }
        "rollup" => return Err(bad("a rollup is counted, it cannot be set")),
        other => return Err(bad(&format!("unknown field type {other}"))),
    })
}

/// The words a value shows as (entity names are looked up by the caller and passed in `names`).
#[must_use]
pub fn display(
    field: &Field,
    value: &Value,
    names: &std::collections::HashMap<String, String>,
) -> String {
    let name = |v: &Value| {
        v.get("entity_id")
            .and_then(Value::as_str)
            .map(|id| names.get(id).cloned().unwrap_or_else(|| "(gone)".into()))
    };
    match field.field_type.as_str() {
        "number" => value.as_f64().map_or_else(String::new, |n| {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", n as i64)
            } else {
                format!("{n}")
            }
        }),
        "multi_select" => value
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default(),
        "entity_ref" => match value {
            Value::Array(a) => a.iter().filter_map(name).collect::<Vec<_>>().join(", "),
            v => name(v).unwrap_or_default(),
        },
        "checkbox" => match value.as_bool() {
            Some(true) => "yes".into(),
            Some(false) => "no".into(),
            None => String::new(),
        },
        "rating" => value
            .as_i64()
            .map(|n| format!("{n}/{}", field.max))
            .unwrap_or_default(),
        "duration" => value.as_i64().map(show_duration).unwrap_or_default(),
        "file" => value
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        "rollup" => match value {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            v => v.to_string(),
        },
        _ => value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_string),
    }
}

/// The ids of the entities a value refers to.
#[must_use]
pub fn ref_ids(value: &Value) -> Vec<String> {
    match value {
        Value::Array(a) => a.iter().flat_map(ref_ids).collect(),
        v => v
            .get("entity_id")
            .and_then(Value::as_str)
            .map(|s| vec![s.to_string()])
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(t: &str, options: &Value) -> Field {
        Field::from_row(
            "fdef_x".into(),
            "book".into(),
            "k".into(),
            "K".into(),
            t.into(),
            options,
            "eav".into(),
            0,
            false,
            false,
            true,
            &[],
        )
    }

    #[test]
    fn values_are_checked_per_type() {
        let today: jiff::civil::Date = "2026-12-06".parse().unwrap();
        let sel = field("select", &json!({"choices": ["want", "reading", "read"]}));
        assert_eq!(
            normalise(&sel, &json!("Reading"), today).unwrap(),
            json!("reading")
        );
        assert!(normalise(&sel, &json!("lost"), today).is_err());
        let r = field("rating", &json!({"max": 5}));
        assert!(normalise(&r, &json!(6), today).is_err());
        assert_eq!(normalise(&r, &json!("4"), today).unwrap(), json!(4));
        let d = field("duration", &json!({}));
        assert_eq!(
            normalise(&d, &json!("1h 20m"), today).unwrap(),
            json!(4_800)
        );
        let u = field("url", &json!({}));
        assert!(normalise(&u, &json!("javascript:alert(1)"), today).is_err());
        let f = field("file", &json!({}));
        assert!(normalise(&f, &json!("../secret"), today).is_err());
        let e = field(
            "entity_ref",
            &json!({"ref_type": "person", "multiple": true}),
        );
        assert_eq!(
            normalise(&e, &json!(["ent_A", {"entity_id": "ent_B"}]), today).unwrap(),
            json!([{"entity_id": "ent_A"}, {"entity_id": "ent_B"}])
        );
        let dt = field("datetime", &json!({}));
        assert_eq!(
            normalise(&dt, &json!("2026-03-14T09:30:00Z"), today).unwrap(),
            json!("2026-03-14T09:30:00Z")
        );
        assert!(normalise(&field("rollup", &json!({})), &json!(1), today).is_err());
    }

    #[test]
    fn durations_and_dates_read_and_show() {
        assert_eq!(show_duration(4_800), "1h 20m");
        assert_eq!(show_duration(0), "0s");
        let today: jiff::civil::Date = "2026-12-06".parse().unwrap();
        assert_eq!(
            parse_date("friday", today).unwrap().to_string(),
            "2026-12-11"
        );
        assert_eq!(
            parse_date("sunday", today).unwrap().to_string(),
            "2026-12-13"
        );
        assert_eq!(
            parse_date("yesterday", today).unwrap().to_string(),
            "2026-12-05"
        );
    }
}

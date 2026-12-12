//! JSON Schema pieces (07 §2.7) and a validator for the subset the tool schemas use.
//!
//! Every input schema is JSON Schema 2020-12, type `object`, `additionalProperties: false`, with the
//! shared definitions written inline (no `$ref`, 07 §2.1). The validator checks exactly the keywords
//! those schemas use; an input that breaks one answers `INVALID_ARGUMENT` with `details.path`, a
//! JSON pointer to the offending value.

use crate::error::ToolError;
use serde_json::{json, Map, Value};

/// `Period` (07 §2.7.1).
#[must_use]
pub fn period() -> Value {
    json!({ "type": "object", "additionalProperties": false,
      "properties": {
        "from": { "type": "string", "description": "RFC 3339, date, month or natural phrase ('last spring')" },
        "to":   { "type": "string" },
        "basis": { "type": "string", "enum": ["claimed", "sealed"], "default": "claimed",
                   "description": "Filter by the date the source claims or the date CORTEX sealed it" } } })
}

/// Source kinds a filter may name (07 §2.7.2).
pub const SOURCES: &[&str] = &[
    "claude_code",
    "claude_ai",
    "chatgpt",
    "gemini",
    "codex",
    "cursor",
    "windsurf",
    "antigravity",
    "markdown",
    "obsidian",
    "notes_app",
    "messenger",
    "voice",
    "file",
    "web",
    "extension",
    "proxy",
    "mcp",
    "quick_capture",
];

/// `Filters` (07 §2.7.2), with `Period` inline.
#[must_use]
pub fn filters() -> Value {
    json!({ "type": "object", "additionalProperties": false,
      "properties": {
        "space":   { "type": "array", "items": { "type": "string" }, "description": "space names or spc_ ids" },
        "project": { "type": "array", "items": { "type": "string" } },
        "folder":  { "type": "array", "items": { "type": "string" } },
        "source":  { "type": "array", "items": { "type": "string", "enum": SOURCES } },
        "speaker": { "type": "array", "items": { "type": "string", "enum": ["user","assistant","machine","other"] } },
        "author":  { "type": "array", "items": { "type": "string", "enum": ["human","machine","quoted","system"] } },
        "kind":    { "type": "array", "items": { "type": "string", "enum": ["question","answer","code","error","decision","idea","fact","plan","correction","praise","file","log"] } },
        "layer":   { "type": "array", "items": { "type": "string", "enum": ["record","fact","note","lesson","preference","decision","direction","dead_end"] } },
        "tags":    { "type": "array", "items": { "type": "string" } },
        "period":  period(),
        "seal":    { "type": "string", "enum": ["any","verified","stamped"], "default": "any" },
        "include_unsorted": { "type": "boolean", "default": true } } })
}

/// `Citation` (07 §2.7.3), output only.
#[must_use]
pub fn citation() -> Value {
    json!({ "type": "object",
      "properties": {
        "ref": { "type": "string" }, "conversation": { "type": ["string","null"] },
        "author": { "type": "string" }, "reaction": { "type": ["string","null"] },
        "excerpt": { "type": "string" }, "created_at": { "type": "string" },
        "seal": { "type": "string" }, "space": { "type": ["string","null"] }, "score": { "type": "number" } },
      "required": ["ref","author","excerpt","created_at","seal"] })
}

/// An object schema: `additionalProperties: false`, the given properties and required keys.
#[must_use]
pub fn object(props: Value, required: &[&str]) -> Value {
    let mut o = json!({ "type": "object", "additionalProperties": false, "properties": props });
    if !required.is_empty() {
        o["required"] = json!(required);
    }
    o
}

/// An output schema: an object with these top-level keys (always present in a success).
#[must_use]
pub fn output(keys: &[&str], required: &[&str]) -> Value {
    let props: Map<String, Value> = keys.iter().map(|k| ((*k).to_string(), json!({}))).collect();
    json!({ "type": "object", "properties": props, "required": required })
}

fn type_ok(t: &str, v: &Value) -> bool {
    match t {
        "string" => v.is_string(),
        "integer" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        "boolean" => v.is_boolean(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        "null" => v.is_null(),
        _ => true,
    }
}

fn esc(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// Check `v` against `schema` (the subset used by the tool schemas). `path` is the JSON pointer of
/// `v` in the whole input (`""` for the root).
pub fn validate(schema: &Value, v: &Value, path: &str) -> Result<(), ToolError> {
    let at = if path.is_empty() { "/" } else { path };
    if let Some(t) = schema.get("type") {
        let ok = match t {
            Value::String(s) => type_ok(s, v),
            Value::Array(ts) => ts.iter().filter_map(Value::as_str).any(|s| type_ok(s, v)),
            _ => true,
        };
        if !ok {
            return Err(ToolError::invalid(at, format!("{at} must be of type {t}")));
        }
    }
    if let Some(Value::Array(opts)) = schema.get("enum") {
        if !opts.contains(v) {
            return Err(ToolError::invalid(
                at,
                format!("{at} is not one of the allowed values"),
            ));
        }
    }
    match v {
        Value::String(s) => {
            let n = s.chars().count();
            if let Some(min) = schema.get("minLength").and_then(Value::as_u64) {
                if (n as u64) < min {
                    return Err(ToolError::invalid(at, format!("{at} is too short")));
                }
            }
            if let Some(max) = schema.get("maxLength").and_then(Value::as_u64) {
                if (n as u64) > max {
                    return Err(ToolError::invalid(at, format!("{at} is too long")));
                }
            }
            if let Some(p) = schema.get("pattern").and_then(Value::as_str) {
                let ok = regex::Regex::new(p).is_ok_and(|r| r.is_match(s));
                if !ok {
                    return Err(ToolError::invalid(at, format!("{at} has the wrong form")));
                }
            }
        }
        Value::Number(n) => {
            let x = n.as_f64().unwrap_or(0.0);
            if let Some(min) = schema.get("minimum").and_then(Value::as_f64) {
                if x < min {
                    return Err(ToolError::invalid(
                        at,
                        format!("{at} must be at least {min}"),
                    ));
                }
            }
            if let Some(max) = schema.get("maximum").and_then(Value::as_f64) {
                if x > max {
                    return Err(ToolError::invalid(
                        at,
                        format!("{at} must be at most {max}"),
                    ));
                }
            }
        }
        Value::Array(items) => {
            if let Some(min) = schema.get("minItems").and_then(Value::as_u64) {
                if (items.len() as u64) < min {
                    return Err(ToolError::invalid(
                        at,
                        format!("{at} needs at least {min} items"),
                    ));
                }
            }
            if let Some(max) = schema.get("maxItems").and_then(Value::as_u64) {
                if (items.len() as u64) > max {
                    return Err(ToolError::invalid(
                        at,
                        format!("{at} takes at most {max} items"),
                    ));
                }
            }
            if let Some(is) = schema.get("items") {
                for (i, it) in items.iter().enumerate() {
                    validate(is, it, &format!("{path}/{i}"))?;
                }
            }
        }
        Value::Object(map) => {
            let props = schema.get("properties").and_then(Value::as_object);
            if let Some(Value::Array(req)) = schema.get("required") {
                for r in req.iter().filter_map(Value::as_str) {
                    if !map.contains_key(r) {
                        return Err(ToolError::invalid(
                            &format!("{path}/{}", esc(r)),
                            format!("{r} is required"),
                        ));
                    }
                }
            }
            for (k, val) in map {
                let sub = format!("{path}/{}", esc(k));
                match props.and_then(|p| p.get(k)) {
                    Some(s) => validate(s, val, &sub)?,
                    None => {
                        if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
                            return Err(ToolError::invalid(&sub, format!("unknown field {k}")));
                        }
                    }
                }
            }
        }
        _ => {}
    }
    for (kw, need_one) in [("oneOf", true), ("anyOf", false)] {
        if let Some(Value::Array(alts)) = schema.get(kw) {
            let n = alts.iter().filter(|a| validate(a, v, path).is_ok()).count();
            let ok = if need_one { n == 1 } else { n >= 1 };
            if !ok {
                let names: Vec<String> = alts
                    .iter()
                    .filter_map(|a| a.get("required"))
                    .map(Value::to_string)
                    .collect();
                return Err(ToolError::invalid(
                    at,
                    format!(
                        "give {} of these field sets: {}",
                        if need_one {
                            "exactly one"
                        } else {
                            "at least one"
                        },
                        names.join(", ")
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// True if a schema (recursively) uses `$ref`.
#[must_use]
pub fn has_ref(v: &Value) -> bool {
    match v {
        Value::Object(m) => m.contains_key("$ref") || m.values().any(has_ref),
        Value::Array(a) => a.iter().any(has_ref),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validator_reports_json_pointers() {
        let s = object(
            json!({"q": {"type": "string", "minLength": 1}, "f": filters()}),
            &["q"],
        );
        assert!(validate(&s, &json!({"q": "x"}), "").is_ok());
        let e = validate(&s, &json!({}), "").unwrap_err();
        assert_eq!(e.details["path"], "/q");
        let e = validate(&s, &json!({"q": "x", "f": {"source": ["nope"]}}), "").unwrap_err();
        assert_eq!(e.details["path"], "/f/source/0");
        let e = validate(&s, &json!({"q": "x", "zz": 1}), "").unwrap_err();
        assert_eq!(e.details["path"], "/zz");
        let e = validate(&s, &json!({"q": ""}), "").unwrap_err();
        assert_eq!(e.code, "INVALID_ARGUMENT");
    }
}

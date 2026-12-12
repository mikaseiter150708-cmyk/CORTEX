//! JSON schema → GBNF grammar for llama.cpp's grammar sampler (spec 22 §4: "JSON-Ausgabe über eine
//! Grammatik, die aus dem JSON-Schema erzeugt wird. So kann das Modell kein ungültiges JSON
//! schreiben.").
//!
//! It covers the keywords the call wrapper's validator covers (`cortex_core::llm::validate`): `type`
//! (one or several), `enum`, `const`, `properties`, `required`, `additionalProperties`, `items`,
//! `minItems`, `maxItems`, `minLength`, `maxLength`, `anyOf`, `oneOf`, `$ref` into `$defs` /
//! `definitions`, anchored `pattern`s made of literals, classes, groups and quantifiers, the formats
//! `date` and `date-time`, and numbers from 0 to 1 (confidences) or without a sign (minimum ≥ 0).
//! Anything else (`allOf`, other bounds, other patterns) is left to the validator: the grammar then
//! allows any number or string, and the answer is checked after it is written.
//! Properties come in the schema's order; optional ones may be left out. Whitespace between tokens
//! is bounded, so a small model cannot loop on blanks.

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The rules shared by every grammar.
const PRIMITIVES: &str = r#"ws ::= [ \t\n]{0,6}
char ::= [^"\\\x7F\x00-\x1F] | "\\" (["\\/bfnrt] | "u" [0-9a-fA-F]{4})
string ::= "\"" char* "\""
integer ::= "-"? ([0-9] | [1-9] [0-9]{1,15})
number ::= "-"? ([0-9] | [1-9] [0-9]{1,15}) ("." [0-9]{1,16})? ([eE] [-+]? [0-9]{1,3})?
boolean ::= "true" | "false"
null ::= "null"
value ::= object | array | string | number | boolean | null
object ::= "{" ws ( string ws ":" ws value ( ws "," ws string ws ":" ws value )* )? ws "}"
array ::= "[" ws ( value ( ws "," ws value )* )? ws "]"
"#;

/// Upper bound for repetitions the grammar spells out (`{m,n}`); larger limits are left open.
const MAX_SPELLED: u64 = 400;

struct Gen<'a> {
    root: &'a Value,
    rules: BTreeMap<String, String>,
    n: usize,
}

/// A GBNF grammar with the start rule `root` that admits only JSON documents of this schema's
/// shape. `Err` names a keyword the generator cannot express (the caller then sends no grammar).
pub fn from_schema(schema: &Value) -> Result<String, String> {
    let mut g = Gen {
        root: schema,
        rules: BTreeMap::new(),
        n: 0,
    };
    let body = g.rule_for(schema, 0)?;
    let mut out = String::new();
    let _ = writeln!(out, "root ::= ws {body} ws");
    for (name, def) in &g.rules {
        let _ = writeln!(out, "{name} ::= {def}");
    }
    out.push_str(PRIMITIVES);
    Ok(out)
}

/// A GBNF string literal for `s`, as JSON writes it (`"\"r1\""`).
fn lit(s: &str) -> String {
    let json = Value::String(s.to_string()).to_string();
    gbnf_quote(&json)
}

fn gbnf_quote(raw: &str) -> String {
    let mut o = String::from("\"");
    for ch in raw.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

const DATE: &str = "[0-9]{4} \"-\" [0-9]{2} \"-\" [0-9]{2}";

/// An anchored regular expression (`^…$`) as a GBNF body, for the subset JSON schemas of the steps
/// use: literals, escapes, classes, groups with alternatives, `? * +` and `{m}` / `{m,n}`. `None`
/// for anything else (then any string is allowed and the validator checks the pattern).
fn regex_to_gbnf(re: &str) -> Option<String> {
    let inner = re.strip_prefix('^')?.strip_suffix('$')?;
    let chars: Vec<char> = inner.chars().collect();
    let mut at = 0;
    let out = alt(&chars, &mut at)?;
    (at == chars.len()).then_some(out)
}

fn alt(c: &[char], at: &mut usize) -> Option<String> {
    let mut branches = vec![seq(c, at)?];
    while *at < c.len() && c[*at] == '|' {
        *at += 1;
        branches.push(seq(c, at)?);
    }
    Some(if branches.len() == 1 {
        branches.pop()?
    } else {
        format!("( {} )", branches.join(" | "))
    })
}

fn seq(c: &[char], at: &mut usize) -> Option<String> {
    let mut items = Vec::new();
    while *at < c.len() && c[*at] != '|' && c[*at] != ')' {
        let atom = match c[*at] {
            '(' => {
                *at += 1;
                if c.get(*at) == Some(&'?') {
                    // (?:…)
                    if c.get(*at + 1) != Some(&':') {
                        return None;
                    }
                    *at += 2;
                }
                let a = alt(c, at)?;
                if c.get(*at) != Some(&')') {
                    return None;
                }
                *at += 1;
                format!("( {a} )")
            }
            '[' => {
                let start = *at;
                *at += 1;
                if c.get(*at) == Some(&'^') {
                    return None;
                }
                while *at < c.len() && c[*at] != ']' {
                    if c[*at] == '\\' {
                        *at += 1;
                    }
                    *at += 1;
                }
                if *at >= c.len() {
                    return None;
                }
                *at += 1;
                let class: String = c[start..*at].iter().collect();
                // characters a JSON string would have to escape are not allowed in a class here
                if class.contains('"') || class.contains("\\\\") {
                    return None;
                }
                class
            }
            '\\' => {
                let e = *c.get(*at + 1)?;
                *at += 2;
                match e {
                    'd' => "[0-9]".into(),
                    'w' => "[a-zA-Z0-9_]".into(),
                    '.' | '-' | '_' | '/' | ':' | '+' | '(' | ')' | '[' | ']' | '{' | '}' | '?'
                    | '*' | '|' | '^' | '$' => gbnf_quote(&e.to_string()),
                    _ => return None,
                }
            }
            '.' | '^' | '$' | '"' => return None,
            ch => {
                *at += 1;
                gbnf_quote(&ch.to_string())
            }
        };
        // a quantifier after the atom
        let q = match c.get(*at) {
            Some('?') => {
                *at += 1;
                "?".to_string()
            }
            Some('*') => {
                *at += 1;
                "*".to_string()
            }
            Some('+') => {
                *at += 1;
                "+".to_string()
            }
            Some('{') => {
                let end = c[*at..].iter().position(|&x| x == '}')? + *at;
                let body: String = c[*at + 1..end].iter().collect();
                if !body.chars().all(|x| x.is_ascii_digit() || x == ',') {
                    return None;
                }
                *at = end + 1;
                format!("{{{body}}}")
            }
            _ => String::new(),
        };
        items.push(format!("{atom}{q}"));
    }
    Some(if items.is_empty() {
        "\"\"".into()
    } else {
        items.join(" ")
    })
}

fn value_lit(v: &Value) -> String {
    gbnf_quote(&v.to_string())
}

fn bound(v: Option<&Value>) -> Option<u64> {
    v.and_then(Value::as_u64)
}

impl Gen<'_> {
    fn fresh(&mut self, def: String) -> String {
        self.n += 1;
        let name = format!("r{}", self.n);
        self.rules.insert(name.clone(), def);
        name
    }

    fn resolve(&self, r: &str) -> Option<&Value> {
        let path = r.strip_prefix("#/")?;
        let mut v = self.root;
        for part in path.split('/') {
            v = v.get(part)?;
        }
        Some(v)
    }

    fn rule_for(&mut self, s: &Value, depth: usize) -> Result<String, String> {
        if depth > 32 {
            return Err("schema nests deeper than 32 levels".into());
        }
        let Value::Object(m) = s else {
            // `true` or an empty schema: any value
            return Ok("value".into());
        };
        if let Some(r) = m.get("$ref").and_then(Value::as_str) {
            let target = self
                .resolve(r)
                .cloned()
                .ok_or_else(|| format!("$ref {r} does not resolve"))?;
            return self.rule_for(&target, depth + 1);
        }
        if let Some(c) = m.get("const") {
            return Ok(value_lit(c));
        }
        if let Some(Value::Array(e)) = m.get("enum") {
            if e.is_empty() {
                return Err("empty enum".into());
            }
            let alts: Vec<String> = e.iter().map(value_lit).collect();
            return Ok(format!("( {} )", alts.join(" | ")));
        }
        for key in ["anyOf", "oneOf"] {
            if let Some(Value::Array(a)) = m.get(key) {
                let mut alts = Vec::new();
                for sub in a {
                    // a branch inherits the parent's other keywords (`type` next to `anyOf`)
                    let mut merged = m.clone();
                    merged.remove("anyOf");
                    merged.remove("oneOf");
                    if let Value::Object(sm) = sub {
                        for (k, v) in sm {
                            merged.insert(k.clone(), v.clone());
                        }
                    }
                    alts.push(self.rule_for(&Value::Object(merged), depth + 1)?);
                }
                return Ok(format!("( {} )", alts.join(" | ")));
            }
        }
        match m.get("type") {
            Some(Value::String(t)) => self.typed(t, m, depth),
            Some(Value::Array(ts)) => {
                let mut alts = Vec::new();
                for t in ts {
                    let t = t.as_str().ok_or("type list holds a non-string")?;
                    alts.push(self.typed(t, m, depth)?);
                }
                Ok(format!("( {} )", alts.join(" | ")))
            }
            _ if m.contains_key("properties") => self.typed("object", m, depth),
            _ if m.contains_key("items") => self.typed("array", m, depth),
            _ => Ok("value".into()),
        }
    }

    fn typed(&mut self, t: &str, m: &Map<String, Value>, depth: usize) -> Result<String, String> {
        match t {
            "string" => Ok(Self::string_rule(m)),
            "integer" => Ok(Self::integer(m)),
            "number" => Ok(Self::number(m)),
            "boolean" => Ok("boolean".into()),
            "null" => Ok("null".into()),
            "array" => self.array(m, depth),
            "object" => self.object(m, depth),
            other => Err(format!("type {other}")),
        }
    }

    fn string_rule(m: &Map<String, Value>) -> String {
        if let Some(p) = m.get("pattern").and_then(Value::as_str) {
            if let Some(body) = regex_to_gbnf(p) {
                return format!("\"\\\"\" {body} \"\\\"\"");
            }
        }
        match m.get("format").and_then(Value::as_str) {
            Some("date") => return format!("\"\\\"\" {DATE} \"\\\"\""),
            Some("date-time") => {
                return format!(
                    "\"\\\"\" {DATE} \"T\" [0-9]{{2}} \":\" [0-9]{{2}} \":\" [0-9]{{2}} (\".\" [0-9]{{1,6}})? (\"Z\" | [+-] [0-9]{{2}} \":\" [0-9]{{2}}) \"\\\"\""
                )
            }
            _ => {}
        }
        Self::string(m)
    }

    fn number(m: &Map<String, Value>) -> String {
        let min = m.get("minimum").and_then(Value::as_f64);
        let max = m.get("maximum").and_then(Value::as_f64);
        match (min, max) {
            (Some(a), Some(b)) if a == 0.0 && (b - 1.0).abs() < f64::EPSILON => {
                "( \"0\" ( \".\" [0-9]{1,6} )? | \"1\" ( \".\" \"0\"{1,6} )? )".into()
            }
            (Some(a), _) if a >= 0.0 => {
                "( [0-9] | [1-9] [0-9]{1,15} ) ( \".\" [0-9]{1,16} )?".into()
            }
            _ => "number".into(),
        }
    }

    fn integer(m: &Map<String, Value>) -> String {
        let min = m.get("minimum").and_then(Value::as_i64);
        let max = m.get("maximum").and_then(Value::as_i64);
        match (min, max) {
            (Some(a), Some(b)) if b >= a && b - a <= 30 => {
                let alts: Vec<String> = (a..=b).map(|n| format!("\"{n}\"")).collect();
                format!("( {} )", alts.join(" | "))
            }
            (Some(a), _) if a >= 0 => "( [0-9] | [1-9] [0-9]{1,15} )".into(),
            _ => "integer".into(),
        }
    }

    fn string(m: &Map<String, Value>) -> String {
        let min = bound(m.get("minLength")).unwrap_or(0);
        let max = bound(m.get("maxLength"));
        match max {
            Some(max) if max <= MAX_SPELLED => format!("\"\\\"\" char{{{min},{max}}} \"\\\"\""),
            _ if min > 0 && min <= MAX_SPELLED => format!("\"\\\"\" char{{{min},}} \"\\\"\""),
            _ => "string".into(),
        }
    }

    fn array(&mut self, m: &Map<String, Value>, depth: usize) -> Result<String, String> {
        let item = match m.get("items") {
            Some(i) => self.rule_for(i, depth + 1)?,
            None => "value".into(),
        };
        let item = if item.contains(' ') {
            self.fresh(item)
        } else {
            item
        };
        let min = bound(m.get("minItems")).unwrap_or(0);
        let max = bound(m.get("maxItems")).filter(|&x| x <= MAX_SPELLED);
        let more = format!("( ws \",\" ws {item} )");
        let body = match (min, max) {
            (_, Some(0)) => String::new(),
            (0, None) => format!("( {item} {more}* )?"),
            (0, Some(max)) => format!("( {item} {more}{{0,{}}} )?", max - 1),
            (min, None) => format!("{item} {more}{{{},}}", min - 1),
            (min, Some(max)) => format!("{item} {more}{{{},{}}}", min - 1, max.saturating_sub(1)),
        };
        Ok(format!("\"[\" ws {body} ws \"]\""))
    }

    fn object(&mut self, m: &Map<String, Value>, depth: usize) -> Result<String, String> {
        let props = m.get("properties").and_then(Value::as_object);
        let required: Vec<&str> = m
            .get("required")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let Some(props) = props.filter(|p| !p.is_empty()) else {
            // a map: any keys, values of `additionalProperties`
            return match m.get("additionalProperties") {
                Some(Value::Bool(false)) => Ok("\"{\" ws \"}\"".into()),
                Some(s @ Value::Object(_)) => {
                    let v = self.rule_for(s, depth + 1)?;
                    let kv = self.fresh(format!("string ws \":\" ws {v}"));
                    Ok(format!(
                        "\"{{\" ws ( {kv} ( ws \",\" ws {kv} )* )? ws \"}}\""
                    ))
                }
                _ => Ok("object".into()),
            };
        };
        let mut req = Vec::new();
        let mut opt = Vec::new();
        for (k, s) in props {
            let v = self.rule_for(s, depth + 1)?;
            let kv = format!("{} ws \":\" ws {v}", lit(k));
            if required.contains(&k.as_str()) {
                req.push(kv);
            } else {
                opt.push(kv);
            }
        }
        let mut body = req.join(" ws \",\" ws ");
        if !opt.is_empty() {
            if req.is_empty() {
                // optional ones only: at least none, commas only between those present
                let mut next: Option<String> = None;
                for kv in opt.iter().rev() {
                    let def = match &next {
                        None => kv.clone(),
                        Some(n) => format!("{kv} ( ws \",\" ws {n} )? | {n}"),
                    };
                    next = Some(self.fresh(def));
                }
                if let Some(first) = next {
                    body = format!("{first}?");
                }
            } else {
                for kv in &opt {
                    let _ = write!(body, " ( ws \",\" ws {kv} )?");
                }
            }
        }
        Ok(format!("\"{{\" ws {body} ws \"}}\""))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;
    use serde_json::json;

    #[test]
    fn a_step_schema_becomes_rules() {
        let s = json!({
            "type": "object",
            "required": ["items"],
            "additionalProperties": false,
            "properties": {
                "items": {"type": "array", "maxItems": 40, "items": {
                    "type": "object", "required": ["r", "kind"],
                    "properties": {
                        "r": {"type": "string", "pattern": "^r[0-9]+$"},
                        "kind": {"enum": ["question", "decision"]},
                        "conf": {"type": "number", "minimum": 0, "maximum": 1},
                        "quote": {"type": ["string", "null"], "maxLength": 200}
                    }
                }}
            }
        });
        let g = from_schema(&s).unwrap();
        assert!(g.starts_with("root ::= ws "));
        assert!(g.contains("\"\\\"items\\\"\" ws \":\" ws"));
        assert!(g.contains("( \"\\\"question\\\"\" | \"\\\"decision\\\"\" )"));
        assert!(g.contains("char{0,200}"));
        assert!(g.contains("{0,39}"));
        assert!(g.contains("ws ::= [ \\t\\n]{0,6}"));
    }

    #[test]
    fn patterns_dates_and_confidences() {
        assert_eq!(regex_to_gbnf("^r[0-9]+$").as_deref(), Some("\"r\" [0-9]+"));
        assert_eq!(
            regex_to_gbnf("^([a-z_]+|x_[a-z0-9_]+)$").as_deref(),
            Some("( ( [a-z_]+ | \"x\" \"_\" [a-z0-9_]+ ) )")
        );
        assert_eq!(
            regex_to_gbnf("^[a-z]{2}(-[A-Z]{2})?$").as_deref(),
            Some("[a-z]{2} ( \"-\" [A-Z]{2} )?")
        );
        assert!(regex_to_gbnf("r[0-9]+").is_none(), "unanchored");
        assert!(regex_to_gbnf("^.*$").is_none());
        let g = from_schema(
            &json!({"type": "object", "required": ["c", "d"], "properties": {
            "c": {"type": "number", "minimum": 0, "maximum": 1},
            "d": {"type": "string", "format": "date"}}}),
        )
        .unwrap();
        assert!(g.contains("\"0\" ( \".\" [0-9]{1,6} )? | \"1\""));
        assert!(g.contains("[0-9]{4} \"-\" [0-9]{2}"));
    }

    #[test]
    fn optional_only_objects_need_no_trailing_comma() {
        let s = json!({"type": "object", "properties": {"a": {"type": "integer"}, "b": {"type": "boolean"}}});
        let g = from_schema(&s).unwrap();
        // b alone, a alone, a then b — never ", b" without a
        assert!(g.contains("r2 ::= \"\\\"a\\\"\" ws \":\" ws integer ( ws \",\" ws r1 )? | r1"));
        assert!(g.contains("r1 ::= \"\\\"b\\\"\" ws \":\" ws boolean"));
    }

    #[test]
    fn refs_maps_and_unions() {
        let s = json!({
            "$defs": {"ev": {"type": "object", "required": ["q"], "properties": {"q": {"type": "string"}}}},
            "type": "object",
            "properties": {
                "e": {"$ref": "#/$defs/ev"},
                "m": {"type": "object", "additionalProperties": {"type": "integer"}},
                "u": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                "c": {"const": "x"}
            },
            "required": ["e", "m", "u", "c"]
        });
        let g = from_schema(&s).unwrap();
        assert!(g.contains("\"\\\"q\\\"\" ws \":\" ws string"));
        assert!(g.contains("string ws \":\" ws integer"));
        assert!(g.contains("( string | null )"));
        assert!(g.contains("\"\\\"x\\\"\""));
        assert!(from_schema(&json!({"$ref": "#/$defs/missing"})).is_err());
        assert!(from_schema(&json!({"type": "tuple"})).is_err());
    }
}

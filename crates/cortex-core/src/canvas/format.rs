//! The open JSON Canvas format (version 1.0, the `.canvas` files Obsidian reads and writes), with
//! CORTEX's own data only in the sub-object `cortex` of a node or edge (02 §3.1 rule 1). Fields this
//! program does not know are kept as they are, so a file written by another program comes back
//! unchanged apart from what the person changed on the board.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// Node types of JSON Canvas 1.0.
pub const NODE_TYPES: [&str; 4] = ["text", "file", "link", "group"];
/// Sides an edge can leave or enter.
pub const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// A node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// Unique id.
    pub id: String,
    /// `text`, `file`, `link`, `group`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Left (px).
    pub x: f64,
    /// Top (px).
    pub y: f64,
    /// Width (px).
    pub width: f64,
    /// Height (px).
    pub height: f64,
    /// Every other field (`text`, `file`, `url`, `label`, `color`, `cortex`, unknown ones).
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// An edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    /// Unique id.
    pub id: String,
    /// Start node.
    #[serde(rename = "fromNode")]
    pub from_node: String,
    /// End node.
    #[serde(rename = "toNode")]
    pub to_node: String,
    /// Every other field (`fromSide`, `toSide`, `label`, `color`, `cortex`, unknown ones).
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// A board file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Doc {
    /// Nodes in z-order (first is bottom).
    #[serde(default)]
    pub nodes: Vec<Node>,
    /// Edges.
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// Top-level fields other programs wrote.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// A file that does not parse: where (02 §3.4 "Zeile/Spalte des JSON-Fehlers").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParseError {
    /// 1-based line.
    pub line: usize,
    /// 1-based column.
    pub column: usize,
    /// What is wrong.
    pub message: String,
}

impl Node {
    /// A string field (`text`, `file`, `url`, `label`, `color`).
    #[must_use]
    pub fn s(&self, k: &str) -> Option<&str> {
        self.rest.get(k).and_then(Value::as_str)
    }

    /// The `cortex` sub-object.
    #[must_use]
    pub fn cortex(&self) -> Option<&Map<String, Value>> {
        self.rest.get("cortex").and_then(Value::as_object)
    }

    /// Set a field of the `cortex` sub-object.
    pub fn set_cortex(&mut self, k: &str, v: Value) {
        let c = self
            .rest
            .entry("cortex")
            .or_insert_with(|| Value::Object(Map::new()));
        if !c.is_object() {
            *c = Value::Object(Map::new());
        }
        if let Some(m) = c.as_object_mut() {
            m.insert(k.to_string(), v);
        }
    }
}

impl Edge {
    /// The `cortex` sub-object.
    #[must_use]
    pub fn cortex(&self) -> Option<&Map<String, Value>> {
        self.rest.get("cortex").and_then(Value::as_object)
    }

    /// The link this arrow stands for.
    #[must_use]
    pub fn link_id(&self) -> Option<&str> {
        self.cortex()?.get("link_id")?.as_str()
    }
}

/// Read a board file. A syntax error comes back with its line and column.
///
/// ```
/// use cortex_core::canvas::format::parse;
/// let d = parse(r#"{"nodes":[{"id":"a","type":"text","text":"hi","x":0,"y":0,"width":240,"height":120,"future":1}],"edges":[]}"#).unwrap();
/// assert_eq!(d.nodes[0].rest["future"], 1);
/// let e = parse("{\n  \"nodes\": [,]\n}").unwrap_err();
/// assert_eq!((e.line, e.column), (2, 13));
/// ```
pub fn parse(text: &str) -> Result<Doc, ParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: Value = serde_json::from_str(text).map_err(|e| ParseError {
        line: e.line(),
        column: e.column(),
        message: e.to_string(),
    })?;
    if !value.is_object() {
        return Err(ParseError {
            line: 1,
            column: 1,
            message: "a board file is a JSON object with nodes and edges".into(),
        });
    }
    serde_json::from_value(value).map_err(|e| ParseError {
        line: 1,
        column: 1,
        message: format!("not a JSON Canvas file: {e}"),
    })
}

/// Check a document against JSON Canvas 1.0 (what another program needs to open it): unique ids,
/// known node types with their required field, edges between existing nodes, known sides.
/// Unknown fields are allowed (the format says readers ignore them). Returns the problems.
#[must_use]
pub fn validate(d: &Doc) -> Vec<String> {
    let mut out = Vec::new();
    let mut ids = HashSet::new();
    for n in &d.nodes {
        if n.id.is_empty() || !ids.insert(n.id.as_str()) {
            out.push(format!("node id {:?} is empty or used twice", n.id));
        }
        if !NODE_TYPES.contains(&n.kind.as_str()) {
            out.push(format!("node {} has the unknown type {}", n.id, n.kind));
        }
        let need = match n.kind.as_str() {
            "text" => Some("text"),
            "file" => Some("file"),
            "link" => Some("url"),
            _ => None,
        };
        if let Some(k) = need {
            if n.s(k).is_none() {
                out.push(format!("{} node {} has no {k}", n.kind, n.id));
            }
        }
        for (k, v) in [
            ("x", n.x),
            ("y", n.y),
            ("width", n.width),
            ("height", n.height),
        ] {
            if !v.is_finite() {
                out.push(format!("node {} has no number for {k}", n.id));
            }
        }
        if n.width <= 0.0 || n.height <= 0.0 {
            out.push(format!("node {} has no size", n.id));
        }
        if let Some(c) = n.rest.get("color") {
            if !c.is_string() {
                out.push(format!("node {} has a colour that is not text", n.id));
            }
        }
    }
    let mut eids = HashSet::new();
    for e in &d.edges {
        if e.id.is_empty() || !eids.insert(e.id.as_str()) || ids.contains(e.id.as_str()) {
            out.push(format!("edge id {:?} is empty or used twice", e.id));
        }
        for end in [&e.from_node, &e.to_node] {
            if !ids.contains(end.as_str()) {
                out.push(format!("edge {} points to the missing node {end}", e.id));
            }
        }
        for k in ["fromSide", "toSide"] {
            if let Some(s) = e.rest.get(k) {
                if !s.as_str().is_some_and(|s| SIDES.contains(&s)) {
                    out.push(format!("edge {} has an unknown {k}", e.id));
                }
            }
        }
    }
    out
}

/// Write a document as other programs do (tab-indented JSON), positions as whole pixels.
#[must_use]
pub fn write(d: &Doc) -> String {
    let mut d = d.clone();
    for n in &mut d.nodes {
        n.x = n.x.round();
        n.y = n.y.round();
        n.width = n.width.round().max(1.0);
        n.height = n.height.round().max(1.0);
    }
    let v = serde_json::to_value(&d).unwrap_or(Value::Null);
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"\t");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    if v.serialize(&mut ser).is_err() {
        return "{\"nodes\":[],\"edges\":[]}".into();
    }
    let mut s = String::from_utf8(buf).unwrap_or_default();
    // whole numbers without ".0", as JSON Canvas writers do
    if let Ok(re) = regex::Regex::new(r#"("(?:x|y|width|height)": -?\d+)\.0\b"#) {
        s = re.replace_all(&s, "$1").into_owned();
    }
    s
}

/// A new node or edge id (16 hex characters, as Obsidian makes them).
#[must_use]
pub fn new_key() -> String {
    let u = ulid::Ulid::generate();
    format!(
        "{:016x}",
        (u.0 as u64) ^ ((u.0 >> 64) as u64).rotate_left(17)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unknown_fields_survive_a_round_trip() {
        let src = json!({
            "nodes": [
                {"id": "c1", "type": "file", "file": "Notes/pricing.md", "x": 0, "y": 0, "width": 360, "height": 240, "subpath": "#Plans"},
                {"id": "c2", "type": "text", "text": "Open question", "x": 420, "y": 0, "width": 240, "height": 120,
                 "cortex": {"record_id": "rec_X"}, "color": "4"}
            ],
            "edges": [{"id": "e1", "fromNode": "c2", "toNode": "c1", "fromSide": "left", "toSide": "right", "label": "relates_to", "cortex": {"link_id": "link_X"}}],
            "metadata": {"by": "someone"}
        });
        let d = parse(&src.to_string()).unwrap();
        assert_eq!(validate(&d), Vec::<String>::new());
        let back: Value = serde_json::from_str(&write(&d)).unwrap();
        assert_eq!(back, src);
        assert_eq!(d.edges[0].link_id(), Some("link_X"));
        assert!(write(&d).contains("\n\t\"nodes\""));
    }

    #[test]
    fn validation_names_what_another_program_would_trip_on() {
        let d = parse(r#"{"nodes":[{"id":"a","type":"text","x":0,"y":0,"width":1,"height":1},{"id":"a","type":"blob","x":0,"y":0,"width":1,"height":1}],"edges":[{"id":"e","fromNode":"a","toNode":"z","toSide":"middle"}]}"#).unwrap();
        let p = validate(&d);
        assert!(p.iter().any(|x| x.contains("has no text")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("used twice")));
        assert!(p.iter().any(|x| x.contains("unknown type blob")));
        assert!(p.iter().any(|x| x.contains("missing node z")));
        assert!(p.iter().any(|x| x.contains("unknown toSide")));
        assert_eq!(new_key().len(), 16);
    }
}

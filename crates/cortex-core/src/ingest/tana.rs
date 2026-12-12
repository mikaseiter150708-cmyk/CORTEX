//! Tana JSON export (02 §1.1): `{"formatVersion":1,"docs":[…]}`, every node a doc with `id`,
//! `props` (`name`, `created` in ms, `_docType`, `_metaNodeId`) and `children` ids. A supertag is a
//! `tagDef` doc; a node carries it through its metanode, whose tuple children are
//! `["SYS_A13", <tagDef id>]`.
//!
//! Every top-level node of the person (a child of the workspace's home or library, or a node no
//! other node holds) is one document: its subtree as an indented outline, `claimed_at` = its
//! `created`. Supertags go to `meta.supertags` and the first one to `meta.type` (Supertags →
//! types, 02 §4); node ids to `meta.block_ids`.

use super::text::FileOptions;
use super::tools_common::{self as tc, Doc};
use super::{Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "tana";
/// Dedupe family of the kind.
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Doc types that are structure, not the person's nodes.
const SYSTEM: &[&str] = &[
    "metanode",
    "tuple",
    "tagDef",
    "attrDef",
    "workspace",
    "home",
    "library",
    "journal",
    "associatedData",
    "viewDef",
    "search",
    "command",
    "trash",
];
const CONTAINERS: &[&str] = &["workspace", "home", "library", "journal"];

/// Recognise an export by content: a JSON object with `formatVersion` and `docs`.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let t = tc::head_text(&s.head)?;
    let t = t.trim_start();
    (t.starts_with('{') && t.contains("\"formatVersion\"") && t.contains("\"docs\""))
        .then_some(0.95)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

struct Node<'a> {
    name: &'a str,
    doc_type: Option<&'a str>,
    created: Option<i64>,
    children: Vec<&'a str>,
    metanode: Option<&'a str>,
}

fn node(d: &Value) -> Option<(&str, Node<'_>)> {
    let id = d.get("id")?.as_str()?;
    let p = d.get("props");
    let s = |k: &str| p.and_then(|p| p.get(k)).and_then(Value::as_str);
    Some((
        id,
        Node {
            name: s("name").unwrap_or(""),
            doc_type: s("_docType"),
            created: p.and_then(|p| p.get("created")).and_then(Value::as_i64),
            children: d
                .get("children")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default(),
            metanode: s("_metaNodeId"),
        },
    ))
}

/// Tana writes references and formatting as inline HTML-ish spans; keep the words.
fn clean(name: &str) -> String {
    static TAG: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"</?(?:span|b|i|code|strike|mark)[^>]*>").ok()
    });
    TAG.as_ref().map_or_else(
        || name.to_string(),
        |re| re.replace_all(name, "").into_owned(),
    )
}

/// Parse with the hub's choices.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let v = tc::read_json(path, |n| tc::has_ext(n, &["json"]))?;
    let docs = v
        .get("docs")
        .and_then(Value::as_array)
        .ok_or_else(|| super::text::not_a("a Tana export"))?;
    let nodes: HashMap<&str, Node<'_>> = docs.iter().filter_map(node).collect();
    let is_system = |id: &str| {
        id.starts_with("SYS")
            || nodes
                .get(id)
                .and_then(|n| n.doc_type)
                .is_some_and(|t| SYSTEM.contains(&t))
    };
    // who holds whom: a node held by a person's node is not top level
    let mut held_by_node: HashSet<&str> = HashSet::new();
    let mut tops: Vec<&str> = Vec::new();
    for (id, n) in &nodes {
        let container = n.doc_type.is_some_and(|t| CONTAINERS.contains(&t));
        for c in &n.children {
            if container {
                tops.push(c);
            } else if !is_system(id) {
                held_by_node.insert(c);
            }
        }
    }
    for (id, n) in &nodes {
        if !is_system(id) && !held_by_node.contains(id) && !n.name.is_empty() && !tops.contains(id)
        {
            tops.push(id);
        }
    }
    tops.retain(|id| !is_system(id) && nodes.get(id).is_some_and(|n| !n.name.is_empty()));
    tops.sort_by_key(|id| (nodes.get(id).and_then(|n| n.created), *id));
    tops.dedup();
    let supertags = |id: &str| -> Vec<String> {
        let Some(meta) = nodes
            .get(id)
            .and_then(|n| n.metanode)
            .and_then(|m| nodes.get(m))
        else {
            return Vec::new();
        };
        meta.children
            .iter()
            .filter_map(|t| nodes.get(t))
            .filter(|t| t.children.first() == Some(&"SYS_A13"))
            .filter_map(|t| t.children.get(1).and_then(|d| nodes.get(d)))
            .map(|d| d.name.to_string())
            .collect()
    };
    let mut out = Vec::new();
    for top in tops {
        let Some(n) = nodes.get(top) else { continue };
        let mut lines = Vec::new();
        let mut ids = vec![top.to_string()];
        let mut stack: Vec<(&str, usize)> = n.children.iter().rev().map(|c| (*c, 0)).collect();
        let mut seen = HashSet::new();
        while let Some((id, depth)) = stack.pop() {
            if is_system(id) || !seen.insert(id) {
                continue;
            }
            let Some(c) = nodes.get(id) else { continue };
            if !c.name.is_empty() {
                lines.push(format!("{}- {}", "  ".repeat(depth), clean(c.name)));
                ids.push(id.to_string());
            }
            stack.extend(c.children.iter().rev().map(|x| (*x, depth + 1)));
        }
        let title = clean(n.name);
        let body = if lines.is_empty() {
            title.clone()
        } else {
            format!("{title}\n\n{}", lines.join("\n"))
        };
        let tags = supertags(top);
        let mut meta = json!({"node_id": top, "block_ids": ids});
        if let Some(t) = tags.first() {
            meta["type"] = json!(t);
            meta["supertags"] = json!(tags);
        }
        out.push(tc::doc(
            Doc {
                external_id: format!("node:{top}"),
                title: Some(title),
                body,
                claimed: n.created.map(|ms| tc::at_ms(ms, "created")),
                meta,
            },
            opts,
        ));
    }
    Ok(tc::versioned(out, PARSER_VERSION))
}

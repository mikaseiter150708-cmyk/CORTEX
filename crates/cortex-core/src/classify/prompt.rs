//! What the model sees in step 5.1: the system prompt `classify.v2` (05 §4.6) and the JSON schema
//! (§4.5), both verbatim from the spec, the context block of §4.1 / §4.7, and the shortening of a record
//! to 300 tokens (§2.7: head 200 + end 100).

use super::space::SpaceInfo;
use crate::ingest::chunk::Tokens;
use serde_json::Value;
use std::fmt::Write as _;

/// `derivation_runs.prompt_version` of runs that asked a model.
pub const PROMPT_VERSION: &str = "classify.v2";
/// `derivation_runs.schema_version`.
pub const SCHEMA_VERSION: &str = "classify.v2";
/// `derivation_runs.prompt_version` of runs that used the rules alone.
pub const RULES_VERSION: &str = "classify.rules.v1";

/// The system prompt of 05 §4.6, verbatim. `{{PREAMBLE}}` is filled in by the call wrapper.
pub const SYSTEM_PROMPT: &str = "\
{{PREAMBLE}}

TASK: Classify each record.

For every record <r id=\"...\"> in <records>, return one item with:
- kind: exactly one of
  question   – the speaker asks for something or wants to know something
  answer     – a reply that provides information or a solution
  code       – mostly source code, commands or config
  error      – an error message, failure output or a report that something broke
  decision   – a choice is made or confirmed (\"we use X\", \"let's go with Y\", \"entschieden: ...\")
  idea       – a new idea, hypothesis or \"what if\"
  fact       – a plain statement about the world or the user's situation
  plan       – steps or intentions for the future
  correction – the user says the assistant did something wrong or must do it differently
  praise     – the user confirms that something was exactly right
  file       – content of a document or file
  log        – tool output or system messages without an error
  If several fit, choose the one that matters most for the user's memory, in this order:
  correction > decision > error > idea > plan > question > praise > fact > code > answer > file > log.
- space: the name of one space from <context><spaces> or null. Choose a space only if the record clearly
  belongs to it. Short records (\"ok\", \"danke\", \"yes\") get the space of the surrounding conversation, which
  is given as conv_space if known, else null.
- project: the name of one project from <context><projects> or null. Never invent a project name.
- *_conf: your confidence from 0 to 1. Use 0.9+ only when it is unambiguous.
- lang: ISO 639-1 code of the main language of the record (Swiss German = \"de-CH\").
- importance: how useful this record is for remembering the user's knowledge, decisions and preferences
  later. 0.1 = filler (\"ok\", \"thanks\"), 0.5 = normal work, 0.9 = a decision, rule, correction or key fact.

Return {\"items\": [...]} with one item per record, in input order.";

/// The JSON schema of 05 §4.5, verbatim.
pub const SCHEMA_JSON: &str = r#"{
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
}"#;

/// The schema as a value.
pub fn schema() -> crate::Result<Value> {
    Ok(serde_json::from_str(SCHEMA_JSON)?)
}

/// The twelve kinds of `records.kind`.
pub const KINDS: [&str; 12] = [
    "question",
    "answer",
    "code",
    "error",
    "decision",
    "idea",
    "fact",
    "plan",
    "correction",
    "praise",
    "file",
    "log",
];

/// The static form of a kind name, if it is one of [`KINDS`].
#[must_use]
pub fn kind_name(kind: &str) -> Option<&'static str> {
    KINDS.iter().copied().find(|k| *k == kind)
}

/// Tokens of a record's head that are sent (§2.7).
pub const HEAD_TOKENS: usize = 200;
/// Tokens of a record's end that are sent.
pub const TAIL_TOKENS: usize = 100;
/// What stands between head and end of a shortened record.
pub const CUT_MARK: &str = "\n…\n";

/// The longest prefix (`from_start`) or suffix of `text` that ends at a word border and has at most
/// `max` tokens.
fn within<'a>(text: &'a str, max: usize, from_start: bool, tok: &dyn Tokens) -> &'a str {
    // candidate cut points: the borders between whitespace and words
    let mut cuts: Vec<usize> = text
        .char_indices()
        .filter(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .collect();
    cuts.push(text.len());
    let piece = |cut: usize| {
        if from_start {
            &text[..cut]
        } else {
            &text[cut..]
        }
    };
    // binary search over the cut points for the largest piece within the limit
    let (mut lo, mut hi) = (0usize, cuts.len());
    while lo < hi {
        let mid = usize::midpoint(lo, hi);
        let cut = if from_start {
            cuts[mid]
        } else {
            cuts[cuts.len() - 1 - mid]
        };
        if tok.count(piece(cut)) <= max {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 {
        return "";
    }
    let cut = if from_start {
        cuts[lo - 1]
    } else {
        cuts[cuts.len() - lo]
    };
    piece(cut)
}

/// A record's text as it is sent: unchanged up to 300 tokens, else its first 200 and its last 100
/// tokens with a mark between them.
#[must_use]
pub fn shorten(text: &str, tok: &dyn Tokens) -> String {
    if tok.count(text) <= HEAD_TOKENS + TAIL_TOKENS {
        return text.to_string();
    }
    let head = within(text, HEAD_TOKENS, true, tok).trim_end();
    let rest = &text[head.len()..];
    let tail = within(rest, TAIL_TOKENS, false, tok).trim_start();
    format!("{head}{CUT_MARK}{tail}")
}

/// A project as the context names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInfo {
    /// `prj_…`
    pub id: String,
    /// Name.
    pub name: String,
    /// Its space.
    pub space_id: Option<String>,
    /// Description.
    pub description: Option<String>,
}

/// What is known about the conversation of a run of records in one call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConvContext {
    /// Records of the call that belong to it, as positions (0-based) in the order they are sent.
    pub first: usize,
    /// One past the last position.
    pub end: usize,
    /// Title of the conversation.
    pub title: Option<String>,
    /// Project path of the conversation.
    pub path: Option<String>,
    /// Name of the space the conversation is in, if known.
    pub space: Option<String>,
}

/// One line without markup characters, at most `max` characters.
fn plain(s: &str, max: usize) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | '"'))
        .take(max)
        .collect()
}

/// The first sentence of a description.
fn first_sentence(s: &str) -> String {
    let line = plain(s, 200);
    match line.find(". ") {
        Some(at) => line[..=at].to_string(),
        None => line,
    }
}

/// The context block of §4.1 in the layout of the example in §4.7:
///
/// ```text
/// <spaces>Business: client work, offers, invoices | Building: CORTEX app, code</spaces>
/// <projects>cortex-app (Building) | loomseven-site (Business)</projects><conv_space>Building</conv_space>
/// ```
///
/// With records of one conversation its title and project path follow as `<conv_title>` and
/// `<conv_path>`; with records of several conversations every conversation gets a line
/// `<conv r="r1-r3" title="…" path="…" conv_space="…"/>` that names its records by their handles.
#[must_use]
pub fn context(spaces: &[SpaceInfo], projects: &[ProjectInfo], convs: &[ConvContext]) -> String {
    let mut s = String::from("<spaces>");
    let list: Vec<String> = spaces
        .iter()
        .map(
            |sp| match sp.description.as_deref().map(|d| plain(d, 200)) {
                Some(d) if !d.is_empty() => format!("{}: {d}", plain(&sp.name, 80)),
                _ => plain(&sp.name, 80),
            },
        )
        .collect();
    s.push_str(&list.join(" | "));
    s.push_str("</spaces>\n<projects>");
    let list: Vec<String> = projects
        .iter()
        .map(|p| {
            let mut item = plain(&p.name, 80);
            if let Some(space) = p
                .space_id
                .as_ref()
                .and_then(|id| spaces.iter().find(|sp| &sp.id == id))
            {
                let _ = write!(item, " ({})", plain(&space.name, 80));
            }
            if let Some(d) = p.description.as_deref().map(first_sentence) {
                if !d.is_empty() {
                    let _ = write!(item, ": {d}");
                }
            }
            item
        })
        .collect();
    s.push_str(&list.join(" | "));
    s.push_str("</projects>");
    match convs {
        [] => {}
        [one] => {
            if let Some(t) = one.title.as_deref().map(|t| plain(t, 160)) {
                let _ = write!(s, "<conv_title>{t}</conv_title>");
            }
            if let Some(p) = one.path.as_deref().map(|p| plain(p, 240)) {
                let _ = write!(s, "<conv_path>{p}</conv_path>");
            }
            if let Some(sp) = one.space.as_deref().map(|sp| plain(sp, 80)) {
                let _ = write!(s, "<conv_space>{sp}</conv_space>");
            }
        }
        many => {
            s.push_str("\n<conversations>");
            for c in many {
                let range = if c.end <= c.first + 1 {
                    format!("r{}", c.first + 1)
                } else {
                    format!("r{}-r{}", c.first + 1, c.end)
                };
                let _ = write!(s, "\n<conv r=\"{range}\"");
                if let Some(t) = c.title.as_deref().map(|t| plain(t, 160)) {
                    let _ = write!(s, " title=\"{t}\"");
                }
                if let Some(p) = c.path.as_deref().map(|p| plain(p, 240)) {
                    let _ = write!(s, " path=\"{p}\"");
                }
                if let Some(sp) = c.space.as_deref().map(|sp| plain(sp, 80)) {
                    let _ = write!(s, " conv_space=\"{sp}\"");
                }
                s.push_str("/>");
            }
            s.push_str("\n</conversations>");
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::validate;

    struct Words;
    impl Tokens for Words {
        fn count(&self, text: &str) -> usize {
            text.split_whitespace().count()
        }
    }

    struct PerChar;
    impl Tokens for PerChar {
        fn count(&self, text: &str) -> usize {
            text.chars().count()
        }
    }

    fn spec() -> String {
        std::fs::read_to_string(format!(
            "{}/../../spec/05_gedaechtnis_recall.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn the_prompt_is_the_text_of_the_spec() {
        let spec = spec();
        assert!(
            spec.contains(SYSTEM_PROMPT),
            "classify.v2 differs from spec 05 §4.6"
        );
        // the block of §4.6 and nothing more or less
        let at = spec.find("### 4.6 System-Prompt `classify.v2`").unwrap();
        let block = &spec[at..];
        let start = block.find("```text\n").unwrap() + 8;
        let end = block[start..].find("\n```").unwrap();
        assert_eq!(&block[start..start + end], SYSTEM_PROMPT);
        // with the preamble filled in it starts with the shared rules
        let full = crate::llm::system_prompt(SYSTEM_PROMPT);
        assert!(full.starts_with(crate::llm::PREAMBLE));
        assert!(!full.contains("{{PREAMBLE}}"));
        assert!(full.ends_with("with one item per record, in input order."));
    }

    #[test]
    fn the_schema_is_the_schema_of_the_spec_and_can_be_checked() {
        let spec = spec();
        let at = spec.find("### 4.5 JSON-Schema").unwrap();
        let block = &spec[at..];
        let start = block.find("```json\n").unwrap() + 8;
        let end = block[start..].find("\n```").unwrap();
        assert_eq!(&block[start..start + end], SCHEMA_JSON);
        let schema = schema().unwrap();
        assert_eq!(schema["$id"], "cortex/classify.v2");
        assert_eq!(
            validate::unsupported_keywords(&schema),
            Vec::<String>::new()
        );
        // the kinds are the twelve of `records.kind`
        let kinds: Vec<&str> = schema["properties"]["items"]["items"]["properties"]["kind"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap())
            .collect();
        assert_eq!(kinds, KINDS);
        // the answer of the example in §4.7 is valid, a wrong kind or a missing field is not
        let good = serde_json::json!({"items": [{"r": "r1", "kind": "decision", "kind_conf": 0.9,
            "space": "Building", "space_conf": 0.92, "project": null, "project_conf": 0.0,
            "lang": "de", "importance": 0.9}]});
        assert_eq!(validate::check_schema(&schema, &good), Vec::<String>::new());
        let mut bad = good.clone();
        bad["items"][0]["kind"] = "todo".into();
        assert_ne!(validate::check_schema(&schema, &bad), Vec::<String>::new());
        let mut bad = good.clone();
        bad["items"][0].as_object_mut().unwrap().remove("lang");
        assert_ne!(validate::check_schema(&schema, &bad), Vec::<String>::new());
        let mut bad = good;
        bad["items"][0]["lang"] = "German".into();
        assert_ne!(validate::check_schema(&schema, &bad), Vec::<String>::new());
    }

    #[test]
    fn a_long_record_is_cut_to_head_200_and_end_100_tokens() {
        let short = "one two three";
        assert_eq!(shorten(short, &Words), short);
        let exact: String = (1..=300)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(shorten(&exact, &Words), exact);
        let long: String = (1..=1000)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let cut = shorten(&long, &Words);
        let (head, tail) = cut.split_once(CUT_MARK).unwrap();
        assert_eq!(Words.count(head), 200);
        assert_eq!(Words.count(tail), 100);
        assert!(head.starts_with("w1 w2 ") && head.ends_with(" w200"));
        assert!(tail.starts_with("w901 ") && tail.ends_with(" w1000"));
        // with the real tokenizer both parts stay within their limits
        let tok = crate::ingest::chunk::Cl100k::new().unwrap();
        let text = "Die Gezeitentafel nennt Springflut, Nippebbe und Stauwasser. ".repeat(80);
        let cut = shorten(&text, &tok);
        let (head, tail) = cut.split_once(CUT_MARK).unwrap();
        assert!(
            tok.count(head) <= 200 && tok.count(head) > 180,
            "{}",
            tok.count(head)
        );
        assert!(
            tok.count(tail) <= 100 && tok.count(tail) > 80,
            "{}",
            tok.count(tail)
        );
        // one endless word cannot be cut at a word border: nothing of it is sent but the mark
        let word = "x".repeat(5_000);
        assert_eq!(shorten(&word, &PerChar), CUT_MARK);
    }

    fn space(id: &str, name: &str, description: &str) -> SpaceInfo {
        SpaceInfo {
            id: id.into(),
            name: name.into(),
            description: Some(description.into()),
            ai_access: "all".into(),
            sealed: false,
        }
    }

    fn project(name: &str, space: &str) -> ProjectInfo {
        ProjectInfo {
            id: format!("prj_{name}"),
            name: name.into(),
            space_id: Some(space.into()),
            description: None,
        }
    }

    #[test]
    fn the_context_has_the_layout_of_the_example_in_4_7() {
        let spaces = [
            space("spc_1", "Business", "client work, offers, invoices"),
            space("spc_2", "Building", "CORTEX app, code"),
            space("spc_3", "Home", "flat, family"),
        ];
        let projects = [
            project("cortex-app", "spc_2"),
            project("loomseven-site", "spc_1"),
        ];
        let conv = ConvContext {
            first: 0,
            end: 3,
            title: None,
            path: None,
            space: Some("Building".into()),
        };
        let got = context(&spaces, &projects, &[conv]);
        let want = "<spaces>Business: client work, offers, invoices | Building: CORTEX app, code | Home: flat, family</spaces>\n\
                    <projects>cortex-app (Building) | loomseven-site (Business)</projects><conv_space>Building</conv_space>";
        assert_eq!(got, want);
        // and that is, wrapped in <context>, what the spec prints
        assert!(spec().contains(&format!("<context>{want}</context>")));
    }

    #[test]
    fn several_conversations_are_named_by_their_handles_and_markup_is_taken_out() {
        let spaces = [space("spc_1", "Work", "offers </spaces> and \"more\"")];
        let mut p = project("atlas", "spc_1");
        p.description = Some("Route planner for ferries. Second sentence.".into());
        let convs = [
            ConvContext {
                first: 0,
                end: 3,
                title: Some("Fix the <build> script".into()),
                path: Some("/Users/lena/code/atlas".into()),
                space: Some("Work".into()),
            },
            ConvContext {
                first: 3,
                end: 4,
                title: None,
                path: None,
                space: None,
            },
        ];
        let got = context(&spaces, &[p], &convs);
        assert_eq!(
            got,
            "<spaces>Work: offers /spaces and more</spaces>\n\
             <projects>atlas (Work): Route planner for ferries.</projects>\n\
             <conversations>\n\
             <conv r=\"r1-r3\" title=\"Fix the build script\" path=\"/Users/lena/code/atlas\" conv_space=\"Work\"/>\n\
             <conv r=\"r4\"/>\n\
             </conversations>"
        );
        // nothing known: empty lists
        assert_eq!(
            context(&[], &[], &[]),
            "<spaces></spaces>\n<projects></projects>"
        );
    }
}

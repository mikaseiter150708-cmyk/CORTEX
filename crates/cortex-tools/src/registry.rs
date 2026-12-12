//! The tool registry (07 §0 rule 1, §2.8): every capability exists once, with its class (§2.4),
//! annotations, input schema (shared types inline, §2.7), output keys and an example input. MCP,
//! `POST /api/tools/{name}` and the CLI all read this list.

use crate::schema::{citation, filters, object, output, period};
use serde_json::{json, Value};

/// Permission class (07 §2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// No record content.
    Meta,
    /// Returns record content.
    Read,
    /// Creates derived objects or new entries.
    Write,
    /// Changes sources, exclusions, backups.
    Admin,
    /// Sends something off the Mac.
    Outbound,
}

impl Class {
    /// Lower-case name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Meta => "meta",
            Self::Read => "read",
            Self::Write => "write",
            Self::Admin => "admin",
            Self::Outbound => "outbound",
        }
    }
    /// Does a call of this class need the agent's approval (§2.3)?
    #[must_use]
    pub fn needs_approval(self) -> bool {
        self != Self::Meta
    }
}

/// One tool.
#[derive(Debug, Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the annotations of 07 §2.1 are four booleans"
)]
pub struct ToolSpec {
    /// Name.
    pub name: &'static str,
    /// Title for clients.
    pub title: &'static str,
    /// Purpose, "Use when …", "Do not use for …".
    pub description: &'static str,
    /// Class.
    pub class: Class,
    /// `readOnlyHint`.
    pub ro: bool,
    /// `destructiveHint`.
    pub destructive: bool,
    /// `idempotentHint`.
    pub idem: bool,
    /// `openWorldHint`.
    pub open: bool,
    /// Input schema.
    pub input: Value,
    /// Output schema (`structuredContent`).
    pub output: Value,
    /// A window tool: listed only with `ui_control` (§2.8.6).
    pub ui: bool,
    /// Listed only when this feature is switched on (`timestamp`, `backup`).
    pub feature: Option<&'static str>,
    /// Runs two-stage with a `confirm_token` (§2.5).
    pub confirm: bool,
    /// Answer may take longer than 250 ms (HTTP answers with an event stream).
    pub streaming: bool,
    /// Example input (07 §2.8 "Beispiel"; the parity and contract tests use it).
    pub example: Value,
}

impl ToolSpec {
    /// The `tools/list` entry (07 §2.1 "Schema-Form").
    #[must_use]
    pub fn listing(&self) -> Value {
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": self.input,
            "outputSchema": self.output,
            "annotations": {
                "title": self.title,
                "readOnlyHint": self.ro,
                "destructiveHint": self.destructive,
                "idempotentHint": self.idem,
                "openWorldHint": self.open,
            }
        })
    }
}

struct B(ToolSpec);

impl B {
    fn new(
        name: &'static str,
        title: &'static str,
        class: Class,
        description: &'static str,
    ) -> Self {
        Self(ToolSpec {
            name,
            title,
            description,
            class,
            ro: matches!(class, Class::Read | Class::Meta),
            destructive: false,
            idem: false,
            open: false,
            input: object(json!({}), &[]),
            output: output(&[], &[]),
            ui: false,
            feature: None,
            confirm: false,
            streaming: false,
            example: json!({}),
        })
    }
    fn idem(mut self) -> Self {
        self.0.idem = true;
        self
    }
    fn not_ro(mut self) -> Self {
        self.0.ro = false;
        self
    }
    fn open(mut self) -> Self {
        self.0.open = true;
        self
    }
    fn input(mut self, v: Value) -> Self {
        self.0.input = v;
        self
    }
    fn out(mut self, keys: &[&str], required: &[&str]) -> Self {
        self.0.output = output(keys, required);
        self
    }
    fn ui(mut self) -> Self {
        self.0.ui = true;
        self
    }
    fn feature(mut self, f: &'static str) -> Self {
        self.0.feature = Some(f);
        self
    }
    fn confirm(mut self) -> Self {
        self.0.confirm = true;
        self.0.streaming = true;
        self
    }
    fn streaming(mut self) -> Self {
        self.0.streaming = true;
        self
    }
    fn ex(mut self, v: Value) -> ToolSpec {
        self.0.example = v;
        self.0
    }
}

fn s() -> Value {
    json!({"type": "string"})
}
fn sd(d: &str) -> Value {
    json!({"type": "string", "description": d})
}
fn b(default: bool) -> Value {
    json!({"type": "boolean", "default": default})
}
fn int(min: i64, max: i64, default: i64) -> Value {
    json!({"type": "integer", "minimum": min, "maximum": max, "default": default})
}
fn strs() -> Value {
    json!({"type": "array", "items": {"type": "string"}})
}
fn en(vals: &[&str]) -> Value {
    json!({"type": "string", "enum": vals})
}
fn en_d(vals: &[&str], d: &str) -> Value {
    json!({"type": "string", "enum": vals, "default": d})
}
fn ens(vals: &[&str]) -> Value {
    json!({"type": "array", "items": {"type": "string", "enum": vals}})
}
fn confirm_props(p: &mut Value) {
    p["confirm_token"] =
        json!({"type": "string", "description": "Token of an approved estimate (cfm_…)"});
    p["wait_for_confirmation"] = json!({"type": "boolean", "default": false});
}

const SEVERITIES: &[&str] = &["low", "med", "high", "critical"];
const RELS: &[&str] = &[
    "mentions",
    "derived_from",
    "contradicts",
    "supersedes",
    "relates_to",
    "part_of",
    "caused",
    "fixed_by",
];
/// Valid `view` names of the window tools (07 §2.8.6).
pub const VIEWS: &[&str] = &[
    "anatomy",
    "grid",
    "ribbon",
    "wheel",
    "spheres",
    "shells",
    "clusters",
    "folders",
    "stream",
    "flow",
    "chord",
    "clock",
    "calendar",
    "returns",
    "lifelines",
    "balance",
    "waves",
    "columns",
    "bars",
    "ranks",
    "quiet",
    "strata",
    "seals",
    "origins",
    "directions",
    "today",
    "notes",
    "write",
    "lessons",
    "inbox",
    "ledger",
    "timeline",
    "recall_log",
    "memory_inspector",
    "directions_page",
    "collections",
    "canvas",
    "studio",
    "research",
    "reader",
    "tasks",
    "journal",
    "settings",
];
const IMPORT_SOURCES: &[&str] = &[
    "auto",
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
    "apple_notes",
    "notion",
    "evernote",
    "day_one",
    "kindle",
    "readwise",
    "whatsapp",
    "telegram",
    "slack",
    "discord",
    "voice_memos",
    "file",
    "url",
];
const AXES: &str = "time:month|time:week|time:day|folder|project|space|hub|source|speaker|kind|author|tag:<schema>";

#[allow(clippy::too_many_lines, reason = "the tool table of 07 §2.8.1")]
fn memory() -> Vec<ToolSpec> {
    vec![
        B::new("recall", "Recall memory", Class::Read,
            "Packed context from the user's memory for a task: lessons, preferences, decisions, dead ends and evidence. Use when starting a task or when the user asks what you know; with mode carry_over and source_conversation, to continue one conversation from another AI. Do not use for exact lookups of one entry (use open_entry).")
            .streaming()
            .input(object(json!({
                "query": {"type": "string", "maxLength": 8000, "description": "The task or question, in the user's words (required unless mode is carry_over)"},
                "mode": en_d(&["full","carry_over"], "full"),
                "source_conversation": {"type": "string", "pattern": "^conv_[0-9A-Za-z]+$", "maxLength": 64,
                                        "description": "carry_over: the conversation to continue (a conv_ id); always named, never guessed"},
                "target": {"type": "string", "enum": ["auto","copy"], "default": "auto",
                           "description": "copy: the block is for pasting into another app, so it is built for a cloud model (pseudonyms, no local-only spaces, no sealed categories)"},
                "project": sd("Project name, prj_ id or a repo path; auto-detected from cwd/files if omitted"),
                "files": {"type": "array", "items": {"type": "string"}, "maxItems": 50},
                "budget_tokens": int(200, 16000, 2000),
                "include": {"type": "array", "items": {"type": "string", "enum": ["lessons","preferences","decisions","dead_ends","notes","evidence","directions"]},
                            "default": ["lessons","preferences","decisions","dead_ends","notes","evidence"]},
                "filters": filters(),
                "format": en_d(&["cortex_memory","markdown","json"], "cortex_memory"),
            }), &[]))
            .out(&["recall","project","tokens","latency_ms","packed","lessons","preferences","decisions","dead_ends","context","hidden","withheld_count","warnings","partial","carry"],
                 &["recall","tokens","packed","lessons","preferences","decisions","dead_ends","context","withheld_count"])
            .ex(json!({"query": "render the turntable at 4K", "budget_tokens": 1500})),
        B::new("lessons_for", "Lessons for a task", Class::Read,
            "The rules that apply to a task: lessons and strong preferences, without notes. Use when you are about to act on files or run a command. Do not use for general background (use recall).")
            .idem()
            .input(object(json!({
                "task": {"type": "string", "minLength": 1, "maxLength": 4000},
                "files": {"type": "array", "items": {"type": "string"}, "maxItems": 50},
                "tool": sd("Tool or command about to run, e.g. 'Bash: rm -rf build'"),
                "project": s(),
                "min_severity": en_d(SEVERITIES, "low"),
                "limit": int(1, 50, 12),
            }), &["task"]))
            .out(&["lessons","preferences"], &["lessons","preferences"])
            .ex(json!({"task": "delete old build folders", "tool": "Bash: rm -rf dist"})),
        B::new("search", "Search the record", Class::Read,
            "Search records and notes, with sources. Use when you need passages that mention something. Do not use for a packed task context (use recall).")
            .idem()
            .input(object(json!({
                "query": {"type": "string", "minLength": 1, "maxLength": 2000},
                "filters": filters(),
                "mode": en_d(&["hybrid","fulltext","semantic"], "hybrid"),
                "targets": {"type": "array", "items": {"type": "string", "enum": ["records","notes","lessons","decisions","directions","dead_ends","entities"]}, "default": ["records","notes"]},
                "sort": en_d(&["relevance","newest","oldest"], "relevance"),
                "limit": int(1, 200, 20),
                "cursor": s(),
                "highlight_in_window": b(false),
            }), &["query"]))
            .out(&["total","hits","next_cursor","hidden","withheld_count","warnings"], &["total","hits"])
            .ex(json!({"query": "notarization team id", "limit": 5})),
        B::new("get_note", "Get a note", Class::Read,
            "One note with metadata, body, cited sources, backlinks, lessons and versions. Use when you know the note. Do not use for raw vault files (use read_note).")
            .idem()
            .input(json!({ "type": "object", "additionalProperties": false,
                "properties": {
                    "id": sd("note_ id"),
                    "title": sd("Exact or fuzzy title; used when id is absent"),
                    "include": {"type": "array", "items": {"type": "string", "enum": ["body","sources","backlinks","lessons","versions","related"]}, "default": ["body","sources","backlinks"]},
                    "version": {"type": "integer", "minimum": 1, "description": "Read an older version"} },
                "oneOf": [ { "required": ["id"] }, { "required": ["title"] } ] }))
            .out(&["ref","title","slug","space","project","created_at","updated_at","created_by","summary","body_md","file_path","sources","backlinks","lessons","versions","related"], &["ref","title"])
            .ex(json!({"title": "Unifolio planning notes"})),
        B::new("list_notes", "List notes", Class::Read,
            "List notes by space, project, folder or title prefix. Use when browsing notes. Do not use for full-text search (use search).")
            .idem()
            .input(object(json!({
                "space": s(), "project": s(), "folder": s(),
                "query": sd("Title prefix filter"),
                "sort": en_d(&["updated","created","title","hub_score"], "updated"),
                "pinned_only": b(false),
                "stale_only": {"type": "boolean", "default": false, "description": "Notes with newer material than their last update"},
                "limit": int(1, 200, 50), "cursor": s(),
            }), &[]))
            .out(&["notes","next_cursor"], &["notes"])
            .ex(json!({"limit": 10})),
        B::new("remember", "Remember", Class::Write,
            "Store new knowledge as a machine-authored, sealed entry. Use when something should be kept for later sessions. Do not use for corrections (use correct) or decisions (use decide).")
            .input(object(json!({
                "text": {"type": "string", "minLength": 1, "maxLength": 20000},
                "kind": {"type": "string", "enum": ["fact","idea","decision","plan","code","log","question"], "description": "Hint; classifier may refine"},
                "space": s(), "project": s(),
                "about": {"type": "array", "items": {"type": "string"}, "description": "ObjectRefs this relates to (links rel=relates_to)"},
                "dedupe": {"type": "boolean", "default": true, "description": "Skip if the same text was remembered in the last 24 h"},
            }), &["text"]))
            .out(&["ref","seq","sealed_at","seal","space","duplicate_of","undo","redacted"], &["ref","seal"])
            .ex(json!({"text": "The build server is called atlas.", "kind": "fact"})),
        B::new("correct", "Record a correction", Class::Write,
            "Create a lesson right away when the user corrects you. Use when the user says you did something wrong. Do not use for new facts (use remember).")
            .input(object(json!({
                "mistake": {"type": "string", "minLength": 3, "maxLength": 2000},
                "fix": {"type": "string", "minLength": 3, "maxLength": 2000},
                "rule": {"type": "string", "maxLength": 500, "description": "Imperative rule; generated from mistake+fix if omitted"},
                "applies_when": {"type": "string", "maxLength": 500},
                "never_when": {"type": "string", "maxLength": 500},
                "severity": en_d(SEVERITIES, "med"),
                "project": s(),
                "evidence": {"type": "array", "items": {"type": "string"}, "description": "rec_ refs of the correction moment"},
            }), &["mistake","fix"]))
            .out(&["lesson","created","merged_into","severity","rule","record","seq","undo"], &["lesson","created","severity","rule"])
            .ex(json!({"mistake": "Started a 4K render without asking", "fix": "Ask before any render over 5 minutes", "severity": "high"})),
        B::new("decide", "Record a decision", Class::Write,
            "Keep a decision with its reasoning and rejected alternatives. Use when a decision is made. Do not use for loose ideas (use remember).")
            .input(object(json!({
                "title": {"type": "string", "maxLength": 200}, "decision": {"type": "string", "maxLength": 4000},
                "reasoning": {"type": "string", "maxLength": 8000},
                "alternatives": {"type": "array", "items": object(json!({"option": s(), "why_not": s()}), &["option"])},
                "project": s(), "space": s(),
                "supersedes": sd("dec_ ref this replaces"),
                "decided_at": sd("Defaults to now"),
            }), &["title","decision","reasoning"]))
            .out(&["decision","record","seq","superseded","undo"], &["decision"])
            .ex(json!({"title": "Desktop framework", "decision": "Use Tauri, not Electron.", "reasoning": "Smaller bundle."})),
        B::new("graph_neighbors", "Graph neighbours", Class::Read,
            "Objects linked to an object or entity. Use when you need connections. Do not use for text search.")
            .idem()
            .input(object(json!({
                "id": sd("Any ObjectRef or an entity name"),
                "depth": int(1, 3, 1),
                "rels": ens(RELS),
                "direction": en_d(&["out","in","both"], "both"),
                "limit": int(1, 500, 60),
            }), &["id"]))
            .out(&["root","nodes","edges","truncated"], &["root","nodes","edges","truncated"])
            .ex(json!({"id": "cortex"})),
        B::new("timeline", "Timeline", Class::Read,
            "What happened when, for an entity, a project or a period. Use when the order of events matters. Do not use for search.")
            .idem()
            .input(json!({ "type": "object", "additionalProperties": false,
                "properties": {
                    "entity": sd("Entity name or ent_ ref"), "project": s(),
                    "from": s(), "to": s(),
                    "granularity": en_d(&["event","day","week","month"], "event"),
                    "include": {"type": "array", "items": {"type": "string", "enum": ["records","decisions","lessons","directions","outcomes","dead_ends","seals","notes"]}, "default": ["decisions","lessons","directions","outcomes","dead_ends","notes"]},
                    "limit": int(1, 500, 100), "cursor": s() },
                "anyOf": [ { "required": ["entity"] }, { "required": ["project"] }, { "required": ["from"] } ] }))
            .out(&["resolved_period","events","buckets","next_cursor"], &["events"])
            .ex(json!({"from": "2026-01", "include": ["records"]})),
        B::new("feedback", "Give feedback", Class::Write,
            "Say whether a recall helped and which lessons you failed to follow. Use when a recall was used. Do not use to store knowledge.")
            .idem()
            .input(object(json!({
                "recall_id": {"type": "string", "pattern": "^(recall|rcl)_[0-9A-Za-z]+$"},
                "helpful": {"type": "boolean"},
                "items": {"type": "array", "items": object(json!({"ref": s(), "helpful": {"type": "boolean"}}), &["ref","helpful"])},
                "violated": {"type": "array", "items": {"type": "string"}, "description": "les_ refs the agent failed to follow"},
                "comment": {"type": "string", "maxLength": 1000},
            }), &["recall_id","helpful"]))
            .out(&["ok","strength_changes"], &["ok","strength_changes"])
            .ex(json!({"recall_id": "rcl_00000000000000000000000000", "helpful": true})),
        B::new("directions", "Open directions", Class::Read,
            "Open ideas and hypotheses with their first date and outcomes. Use when planning what to explore. Do not use for decided matters (see decide).")
            .idem()
            .input(object(json!({
                "topic": s(),
                "status": {"type": "array", "items": {"type": "string", "enum": ["open","tested","held","failed","dropped"]}, "default": ["open"]},
                "kind": ens(&["hypothesis","idea","question","plan"]),
                "project": s(), "space": s(),
                "sort": en_d(&["relevance","oldest","newest"], "relevance"),
                "limit": int(1, 100, 20),
            }), &[]))
            .out(&["directions"], &["directions"])
            .ex(json!({"limit": 5})),
        B::new("dead_ends", "Dead ends", Class::Read,
            "What was already tried and why it failed. Use when you are about to suggest an approach. Do not use for open ideas (use directions).")
            .idem()
            .input(object(json!({
                "topic": {"type": "string", "minLength": 1}, "project": s(),
                "limit": int(1, 50, 10),
            }), &["topic"]))
            .out(&["dead_ends"], &["dead_ends"])
            .ex(json!({"topic": "electron"})),
        B::new("record_outcome", "Record an outcome", Class::Write,
            "Write back the result of a direction as a new sealed entry. Use when an idea was tried. Do not use to change the idea's words.")
            .input(object(json!({
                "direction_id": {"type": "string", "pattern": "^dir_[0-9A-Za-z]+$"},
                "result": en(&["implemented","confirmed","refuted","dropped","partly"]),
                "summary": {"type": "string", "maxLength": 4000},
                "evidence": strs(),
                "dead_end": {"type": "object", "additionalProperties": false, "properties": {"reason": s()},
                             "description": "With result=refuted/dropped: also create a Dead End with this reason"},
            }), &["direction_id","result"]))
            .out(&["outcome_seq","direction","dead_end","undo"], &["outcome_seq","direction"])
            .ex(json!({"direction_id": "dir_00000000000000000000000000", "result": "confirmed"})),
        B::new("prove", "Export a proof", Class::Read,
            "Write a proof package for one sealed entry; nothing leaves the Mac. Use when the user needs to prove when something was written. Do not use to read the entry (use open_entry).")
            .streaming()
            .input(object(json!({
                "entry_id": sd("seq_, rec_ or a bare seq number"),
                "reveal_content": b(false),
                "out_dir": sd("Default ~/Downloads"),
                "include_pdf": b(true),
            }), &["entry_id"]))
            .out(&["path","bytes","seq","day","state","stamps","reveals_content","hint"], &["path","seq","state"])
            .ex(json!({"entry_id": "1"})),
    ]
}

#[allow(clippy::too_many_lines, reason = "the tool tables of 07 §2.8.2–§2.8.4")]
fn find_and_entries() -> Vec<ToolSpec> {
    vec![
        B::new("ask", "Ask the record", Class::Read,
            "Answer a question from the user's own record, with sources. Use when the user asks what they said or decided. Do not use for world knowledge.")
            .streaming()
            .input(object(json!({
                "question": {"type": "string", "minLength": 2, "maxLength": 4000},
                "filters": filters(),
                "world_knowledge": b(false),
                "max_sources": int(1, 50, 12),
                "show_in_window": b(false),
                "require_ai": b(false),
            }), &["question"]))
            .out(&["answer","mode","claims","used","model","tokens","cost","hidden","withheld_count"], &["answer","mode","claims","used"])
            .ex(json!({"question": "Why did we pick Tauri?"})),
        B::new("find_files", "Find files", Class::Read,
            "Files in the record: imported files and paths mentioned in conversations. Use when looking for a document. Do not use for text inside files (use search).")
            .idem()
            .input(object(json!({
                "query": s(),
                "types": ens(&["pdf","docx","md","txt","csv","image","audio","code","other"]),
                "mentioned": {"type": "boolean", "default": true, "description": "Also paths only mentioned in conversations"},
                "exists_only": b(false),
                "limit": int(1, 100, 20),
            }), &["query"]))
            .out(&["files"], &["files"])
            .ex(json!({"query": "thesis"})),
        B::new("first_mention", "First mention", Class::Read,
            "When the user first mentioned a topic, with the provable date. Use when asked 'since when'. Do not use for the latest state.")
            .idem()
            .input(object(json!({
                "topic": s(),
                "author": en_d(&["human","any"], "human"),
                "basis": en_d(&["claimed","sealed"], "claimed"),
                "candidates": int(1, 10, 3),
            }), &["topic"]))
            .out(&["first","also","note"], &["first","also"])
            .ex(json!({"topic": "ledger"})),
        B::new("what_next", "What next", Class::Read,
            "Suggestions what to work on next from open directions, active projects and stale notes. Use when the user asks what to do. Do not use for history.")
            .input(object(json!({
                "project": s(), "space": s(),
                "horizon_days": int(1, 90, 7),
                "limit": int(1, 20, 5),
            }), &[]))
            .out(&["suggestions"], &["suggestions"])
            .ex(json!({})),
        B::new("open_entry", "Open an entry", Class::Read,
            "One entry with authorship, seal and neighbouring messages. Use when you have a rec_ reference. Do not use for whole threads (use thread).")
            .idem()
            .input(object(json!({
                "id": s(),
                "context": {"type": "integer", "minimum": 0, "maximum": 20, "default": 2, "description": "Neighbouring messages before/after"},
                "versions": b(false),
                "show_in_window": b(false),
            }), &["id"]))
            .out(&["entry","before","after","versions"], &["entry","before","after"])
            .ex(json!({"id": "rec_00000000000000000000000000"})),
        B::new("thread", "Read a thread", Class::Read,
            "A whole conversation thread. Use when the context of a conversation matters. Do not use for one entry (use open_entry).")
            .idem()
            .input(object(json!({
                "id": sd("rec_ or conv_"),
                "machine_output": en_d(&["full","short","omit"], "short"),
                "limit": int(1, 500, 200), "cursor": s(),
            }), &["id"]))
            .out(&["conversation","messages","next_cursor"], &["conversation","messages"])
            .ex(json!({"id": "conv_000000000000000000000000000"})),
        B::new("replies", "Replies", Class::Read,
            "What followed an entry: next messages and later references. Use when tracing reactions. Do not use for the thread before it.")
            .idem()
            .input(object(json!({
                "id": s(),
                "scope": en_d(&["thread","everywhere"], "thread"),
                "limit": int(1, 100, 20),
            }), &["id"]))
            .out(&["replies"], &["replies"])
            .ex(json!({"id": "rec_00000000000000000000000000"})),
        B::new("preview_file", "Preview a file", Class::Read,
            "A text excerpt of a file of the record. Use when you need a file's content. Do not use to import files (use import).")
            .idem()
            .input(object(json!({
                "id": sd("rec_ of a file record, or a path inside the record"),
                "pages": {"type": "string", "pattern": "^[0-9]+(-[0-9]+)?$"},
                "max_chars": int(200, 20000, 4000),
            }), &["id"]))
            .out(&["file","excerpt","truncated"], &["file","excerpt","truncated"])
            .ex(json!({"id": "rec_00000000000000000000000000"})),
        B::new("edit_entry", "Edit an entry", Class::Write,
            "Add a new dated version of an entry; the original stays. Use when your own earlier entry was wrong. Do not use on the user's words directly: that becomes a proposal.")
            .input(object(json!({
                "id": s(),
                "text": {"type": "string", "minLength": 1, "maxLength": 50000},
                "reason": {"type": "string", "maxLength": 500},
                "expected_seq": {"type": "integer", "description": "Optimistic lock: latest version seq the caller saw"},
            }), &["id","text"]))
            .out(&["status","new_seq","previous_seq","inbox_item","undo","ref"], &["status"])
            .ex(json!({"id": "rec_00000000000000000000000000", "text": "corrected text"})),
    ]
}

#[allow(clippy::too_many_lines, reason = "the tool table of 07 §2.8.5")]
fn notes_folders() -> Vec<ToolSpec> {
    let mut refresh = json!({
        "notes": {"type": "array", "items": {"type": "string"}},
        "limit": int(1, 200, 25),
        "dry_run": b(false),
    });
    confirm_props(&mut refresh);
    let mut run = json!({
        "schema": {"description": "schema id, name or inline definition {name, labels[]}",
                   "type": ["string", "object"]},
        "scope": filters(),
        "sample": {"type": "integer", "minimum": 10, "maximum": 500},
        "model": s(),
    });
    confirm_props(&mut run);
    let mut make = json!({
        "name": {"type": "string", "minLength": 1, "maxLength": 80},
        "description": s(),
        "parent": s(),
        "from_proposal": object(json!({"proposal": s(), "index": {"type": "integer", "minimum": 0}}), &["proposal","index"]),
        "file_now": b(true),
    });
    let mut file = json!({
        "ids": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": 5000},
        "folder": s(),
        "mode": en_d(&["add","move"], "move"),
    });
    confirm_props(&mut file);
    let mut merge = json!({"a": s(), "b": s(), "keep_name": s()});
    confirm_props(&mut merge);
    make["parent"] = sd("fld_ id of the parent folder");
    vec![
        B::new("read_note", "Read a vault note", Class::Read,
            "Read a Markdown file of the vault word for word, also notes CORTEX never wrote. Use when you need the file as it is. Do not use for structured notes (use get_note).")
            .idem()
            .input(json!({"type": "object", "additionalProperties": false,
                "properties": {"path": sd("Relative to the vault"), "title": s(), "id": s()},
                "oneOf": [{"required": ["path"]}, {"required": ["title"]}, {"required": ["id"]}]}))
            .out(&["path","frontmatter","body_md","modified_at","ref","authored_by"], &["path","body_md"])
            .ex(json!({"title": "Unifolio planning notes"})),
        B::new("propose_folders", "Propose folders", Class::Read,
            "Propose folders for the record; nothing is created. Use when the user wants order. Do not use to file entries (use file_entries).")
            .input(object(json!({
                "scope": filters(),
                "max_folders": int(3, 60, 20),
                "style": en_d(&["projects","themes"], "projects"),
            }), &[]))
            .out(&["proposal","folders","unfiled_after"], &["proposal","folders","unfiled_after"])
            .ex(json!({})),
        B::new("make_folder", "Make a folder", Class::Write,
            "Create a folder, optionally from a proposal. Use when the user agrees to a folder. Do not use to move entries (use file_entries).")
            .input(object(make, &["name"]))
            .out(&["folder","filed","undo"], &["folder","filed"])
            .ex(json!({"name": "Thesis"})),
        B::new("file_entries", "File entries", Class::Write,
            "Put entries into a folder. Use when sorting entries. Do not use to create folders.")
            .input(object(file, &["ids","folder"]))
            .out(&["filed","skipped","undo","status","confirm","estimate","expires_at","message","confirm_by"], &[])
            .confirm()
            .ex(json!({"ids": ["rec_00000000000000000000000000"], "folder": "Thesis"})),
        B::new("merge_folders", "Merge folders", Class::Write,
            "Merge two folders; only assignments move. Use when two folders mean the same. Do not use to rename.")
            .input(object(merge, &["a","b"]))
            .out(&["folder","moved","undo","banner","from_name","into_name","status","confirm","estimate","expires_at","message","confirm_by"], &[])
            .confirm()
            .ex(json!({"a": "Thesis", "b": "Thesis notes"})),
        B::new("refresh_stale_notes", "Refresh stale notes", Class::Write,
            "Update notes that have newer material, citing the records. Use when notes are out of date. Do not use to write new notes.")
            .input(object(refresh, &[]))
            .out(&["updated","skipped","estimate","status","confirm","expires_at","message","confirm_by","undo","banner","queued"], &[])
            .confirm()
            .ex(json!({"dry_run": true})),
        B::new("propose_schemas", "Propose tagging schemas", Class::Read,
            "Propose tagging schemas for a scope. Use when the user wants to tag entries. Do not use to run one (use run_schema).")
            .input(object(json!({"scope": filters(), "max": int(1, 10, 5)}), &[]))
            .out(&["schemas"], &["schemas"])
            .ex(json!({})),
        B::new("run_schema", "Run a tagging schema", Class::Write,
            "Tag entries with a schema; runs only after the user approved the estimate. Use when a schema was tested on a sample. Do not use to propose schemas.")
            .input(object(run, &["schema","scope"]))
            .out(&["run","job","status","confirm","estimate","expires_at","message","confirm_by"], &["status"])
            .confirm()
            .ex(json!({"schema": {"name": "Mood", "labels": ["calm", "stressed"]}, "scope": {}, "sample": 20})),
        B::new("compare_runs", "Compare runs", Class::Read,
            "Agreement between two tagging runs. Use when judging a schema. Do not use to run one.")
            .idem()
            .input(object(json!({"a": s(), "b": s(), "limit": int(1, 500, 50)}), &["a","b"]))
            .out(&["agreement","cohen_kappa","per_label","disagreements","warnings"], &["agreement","per_label","disagreements"])
            .ex(json!({"a": "run_00000000000000000000000000", "b": "run_00000000000000000000000000"})),
        B::new("coverage", "Schema coverage", Class::Read,
            "How much of a scope a schema has tagged. Use when judging a schema. Do not use to run one.")
            .idem()
            .input(object(json!({"schema": s(), "scope": filters()}), &["schema"]))
            .out(&["schema","total","tagged","percent","by_label","untagged_examples"], &["schema","total","tagged","percent","by_label"])
            .ex(json!({"schema": "Mood"})),
    ]
}

fn window() -> Vec<ToolSpec> {
    let axis = json!({"type": "string", "description": AXES});
    vec![
        B::new("show_view", "Show a view", Class::Meta,
            "Show a form, answer or page in the CORTEX window, with a banner and undo. Use when the user wants to see something. Do not use to read data.")
            .ui().not_ro()
            .input(object(json!({
                "name": en(VIEWS),
                "params": {"type": "object"},
                "banner": {"type": "string", "maxLength": 120},
                "launch_if_closed": b(true),
            }), &["name"]))
            .out(&["shown","undo","banner"], &["shown","undo"])
            .ex(json!({"name": "clock"})),
        B::new("build_table", "Build a table", Class::Read,
            "Count entries across two axes; also shown in the window. Use when the user wants a breakdown. Do not use for single counts.")
            .ui()
            .input(object(json!({
                "across": axis, "down": axis,
                "filter": filters(),
                "form": en_d(&["table","columns","bars","heatmap","waves","dots"], "table"),
                "scale": en(&["linear","log"]),
                "smoothing": {"type": "number", "minimum": 0, "maximum": 1},
                "save_as": s(),
            }), &["across","down"]))
            .out(&["shown","cells","rows","columns","saved_table","undo"], &["cells","rows","columns"])
            .ex(json!({"across": "time:month", "down": "author"})),
        B::new("highlight", "Highlight", Class::Read,
            "Light entries in the canvas. Use when pointing the user at entries. Do not use for search results you only need yourself.")
            .ui().not_ro()
            .input(object(json!({
                "query": s(),
                "ids": {"type": "array", "items": {"type": "string"}, "maxItems": 5000},
                "mode": en_d(&["add","replace","clear"], "replace"),
                "searchlight": b(true),
            }), &[]))
            .out(&["highlighted","hidden","undo"], &["highlighted","hidden","undo"])
            .ex(json!({"query": "tauri"})),
        B::new("set_period", "Set the period", Class::Meta,
            "Set the time period of every view. Use when the user talks about a time span. Do not use to filter tool results.")
            .ui().not_ro()
            .input(object(json!({"from": s(), "to": s(), "basis": en(&["claimed","sealed"])}), &["from","to"]))
            .out(&["resolved_period","entries_in_period","undo"], &["resolved_period","undo"])
            .ex(json!({"from": "2026-03", "to": "2026-05"})),
        B::new("open_timeline", "Open the timeline", Class::Meta,
            "Open the timeline at a date. Use when the user wants to look at a day. Do not use for data (use timeline).")
            .ui().not_ro()
            .input(object(json!({"date": s(), "project": s(), "zoom": en(&["day","week","month"])}), &["date"]))
            .out(&["shown","resolved_date","undo"], &["shown","resolved_date","undo"])
            .ex(json!({"date": "2026-03-04"})),
        B::new("read_window", "Read the window", Class::Meta,
            "What the CORTEX window shows now. Use when you talk about what the user sees. Do not use for record content.")
            .ui().idem()
            .input(object(json!({"include_visible_ids": b(false)}), &[]))
            .out(&["window","view","params","period","selection","highlighted","panel","detail","banner","visible_ids","updated_at"], &["window"])
            .ex(json!({})),
        B::new("undo", "Undo", Class::Meta,
            "Undo your last undoable action, or a named one. Use when an action of yours was wrong. Do not use for the user's own actions.")
            .not_ro()
            .input(object(json!({
                "action": {"type": "string", "pattern": "^act_[0-9A-Za-z]+$"},
                "client_scope": en_d(&["mine","any"], "mine"),
            }), &[]))
            .out(&["undone","kind","restored","ledger_seq"], &["undone","kind"])
            .ex(json!({})),
    ]
}

fn admin() -> Vec<ToolSpec> {
    let mut import = json!({
        "path": s(),
        "source": en_d(IMPORT_SOURCES, "auto"),
        "url": s(),
        "content_base64": s(), "filename": s(),
        "whose_words": en(&["mine","mixed","others"]),
        "watch": b(false),
        "process": en_d(&["record_only","full"], "full"),
    });
    confirm_props(&mut import);
    let mut excl = json!({
        "rule": object(json!({
            "type": en(&["source","folder","project","keyword","conversation","app","regex"]),
            "value": s(),
            "scope": en_d(&["future","future_and_past"], "future"),
        }), &["type","value"]),
        "reason": s(),
    });
    confirm_props(&mut excl);
    let mut nm = json!({"conversation": sd("conv_ or rec_"), "note": s()});
    confirm_props(&mut nm);
    vec![
        B::new("import", "Import", Class::Admin,
            "Bring a file, folder or export into the record. Use when the user asks to import. Do not use for single notes (use remember).")
            .not_ro().confirm()
            .input(object(import, &[]))
            .out(&["job","detected_source","estimate","status","confirm","expires_at","message","confirm_by"], &["status"])
            .ex(json!({"path": "~/Documents/notes.md"})),
        B::new("import_status", "Job status", Class::Meta,
            "State of imports and other jobs. Use when waiting for a job. Do not use for record content.")
            .idem()
            .input(object(json!({
                "job": s(), "type": s(),
                "active_only": b(true),
                "limit": int(1, 200, 20),
            }), &[]))
            .out(&["jobs"], &["jobs"])
            .ex(json!({})),
        B::new("add_exclusion", "Add an exclusion", Class::Admin,
            "Keep sources, folders, projects or words out of the record. Use when the user wants something never stored. Do not use to delete.")
            .not_ro()
            .confirm()
            .input(object(excl, &["rule"]))
            .out(&["exclusion","affected_existing","undo","status","confirm","estimate","expires_at","message","confirm_by"], &[])
            .ex(json!({"rule": {"type": "keyword", "value": "payroll"}})),
        B::new("mark_not_mine", "Mark not mine", Class::Admin,
            "Mark a conversation as not the user's words. Use when a conversation belongs to someone else. Do not use to delete.")
            .not_ro()
            .confirm()
            .input(object(nm, &["conversation"]))
            .out(&["conversation","hidden_records","notes_affected","ledger_seq","undo","status","confirm","estimate","expires_at","message","confirm_by"], &[])
            .ex(json!({"conversation": "conv_000000000000000000000000000"})),
        B::new("backup", "Back up", Class::Admin,
            "Back up the record. Use when the user asks for a backup. Do not use while backup is off.")
            .not_ro().feature("backup")
            .input(object(json!({
                "target": s(),
                "include": ens(&["db","vault","proofs","config"]),
                "encrypt": b(true),
            }), &[]))
            .out(&["job","path","bytes_estimate"], &["job","path"])
            .ex(json!({})),
        B::new("timestamp", "Timestamp", Class::Outbound,
            "Send the fingerprint of sealed blocks to timestamp services; nothing else leaves. Use when the user wants public proof. Do not use while timestamps are off.")
            .not_ro().open().feature("timestamp")
            .input(object(json!({
                "block": s(),
                "services": ens(&["opentimestamps","rfc3161"]),
            }), &[]))
            .out(&["submitted"], &["submitted"])
            .ex(json!({})),
    ]
}

fn special() -> Vec<ToolSpec> {
    vec![
        B::new("check_resume", "Check a CV", Class::Read,
            "Check a CV point by point against the record. Use when the user wants evidence for claims. Do not use to import the CV.")
            .streaming()
            .input(json!({ "type": "object", "additionalProperties": false,
                "properties": {
                    "file": sd("Path to PDF, DOCX, MD or TXT"),
                    "content_base64": s(), "filename": s(),
                    "text": {"type": "string", "maxLength": 100_000},
                    "suggest_missing": b(true),
                    "show_in_window": b(false) },
                "oneOf": [ { "required": ["file"] }, { "required": ["content_base64","filename"] }, { "required": ["text"] } ] }))
            .out(&["items","missing_from_resume","summary"], &["items","missing_from_resume","summary"])
            .ex(json!({"text": "Led the migration to Tauri"})),
        B::new("bridges", "Bridges between fields", Class::Read,
            "Notes, directions or conversations that connect two or more fields, with evidence. Use when looking for cross-field ideas. Do not use for search.")
            .idem()
            .input(object(json!({"topic": s(), "limit": int(1, 100, 20)}), &[]))
            .out(&["bridges"], &["bridges"])
            .ex(json!({})),
        B::new("range", "Range of fields", Class::Read,
            "The fields the user thinks in during a period and how activity spreads over them. Use when asked how broad the work is. Do not use for one topic.")
            .idem()
            .input(object(json!({"period": period()}), &[]))
            .out(&["resolved_period","fields","active_fields","entropy","total"], &["fields","active_fields","entropy","total"])
            .ex(json!({"period": {"from": "2026-01"}})),
        B::new("usage_summary", "AI usage summary", Class::Meta,
            "Tokens, costs and the status of energy, water and CO2 estimates for a period, each with its source. Use when asked what AI use cost. Do not use for record content.")
            .idem()
            .input(object(json!({"period": en_d(&["today","week","month","30d","year"], "today")}), &[]))
            .out(&["period","tokens","cost","by_model","by_agent","recall","estimates","sources","text"], &["period","tokens","cost","estimates","sources"])
            .ex(json!({"period": "month"})),
        // phase 6 (13 §1.4, 14 §5)
        B::new("council", "Ask the council", Class::Outbound,
            "Send one hard question with the same memory to several models, let them check each other and compose an answer with the origin of every sentence. Use when a hard question is worth several models. Do not use for simple lookups; use recall.")
            .streaming()
            .input(object(json!({"question": {"type": "string", "minLength": 1, "maxLength": 8000},
                "models": {"type": "array", "items": s(), "maxItems": 5},
                "max_cost_usd": {"type": "number", "minimum": 0, "maximum": 50},
                "decompose": {"type": "boolean"}}), &["question"]))
            .out(&["run","outcome","cost_usd","task_kind","notes","header","steps"], &["run","outcome","cost_usd"])
            .ex(json!({"question": "Which database fits the sync feature?"})),
        B::new("best_model", "Best model for a task", Class::Meta,
            "The model with the best score for a kind of task, with its number of observations; under 20 it says too few. Use when choosing a model. Do not use to ask a model.")
            .idem()
            .input(object(json!({"task_kind": {"type": "string", "enum": ["code","debugging","writing","research","math","planning","design_critique","data","personal","other"]}}), &["task_kind"]))
            .out(&["task_kind","model","score","observations","cells"], &["task_kind","model","observations"])
            .ex(json!({"task_kind": "debugging"})),
        B::new("session_swarm", "Files of a coding session", Class::Read,
            "The files a coding session read, changed, created and deleted, with the links between them. Use when looking at your own work in a session. Do not use to read file contents.")
            .idem()
            .input(object(json!({"session_id": s(), "until": {"type": "integer"}}), &[]))
            .out(&["session","header","files","edges","timeline"], &["session","files","edges"])
            .ex(json!({"session_id": "latest"})),
        B::new("make_cards", "Make flashcards", Class::Write,
            "Propose flashcards from a note, lesson, highlight, entity, record or conversation, each with an evidence quote. Use when the user wants to learn what the record holds. Do not use to add accepted cards: proposals wait in Review until the user accepts them.")
            .input(object(json!({
                "source": sd("note:note_…, lesson:les_…, highlight:hl_…, entity:ent_…, record:rec_… or conversation:conv_…"),
                "deck": sd("Deck name, e.g. Uni::Bio (created if missing)"),
                "count": int(1, 50, 5),
            }), &["source", "deck"]))
            .out(&["proposals","merges","dropped","seen_before","accepted","text"], &["proposals","accepted","text"])
            .ex(json!({"source": "note:note_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD", "deck": "Uni::Bio", "count": 3})),
        B::new("due_cards", "Due flashcards", Class::Read,
            "Flashcards due today, per deck, with how well each is remembered. Use when asked what to study or what the user is forgetting. Do not use for record search.")
            .idem()
            .input(object(json!({"deck": sd("Deck name; all decks when left out")}), &[]))
            .out(&["total","decks","cards","text"], &["total","decks","cards","text"])
            .ex(json!({})),
        B::new("review_stats", "Review statistics", Class::Read,
            "Retention, answers, streak and the weakest deck of a period. Use when asked how studying goes. Do not use for AI usage or record statistics.")
            .idem()
            .input(object(json!({"period": en_d(&["today","week","month","year"], "month")}), &[]))
            .out(&["period","retention","reviews","today","decks","weakest","due_today","streak","text"], &["period","reviews","text"])
            .ex(json!({"period": "week"})),
        // Canvas board, Collections, Outliner (02 §3.5, §4.7, §5.5)
        B::new("canvas_create", "Make a canvas board", Class::Write,
            "Make a new, empty canvas board (an open .canvas file in the user's vault). Use when the user wants a board to lay things out on. Do not use to fill a board from a question (use canvas_fill).")
            .input(object(json!({"name": {"type": "string", "minLength": 1, "maxLength": 120}}), &["name"]))
            .out(&["canvas_id","name","file","text"], &["canvas_id","name","text"])
            .ex(json!({"name": "Pricing research"})),
        B::new("canvas_add", "Add cards to a board", Class::Write,
            "Add cards for notes, entries, entities, lessons, decisions, directions or dead ends to a canvas board, optionally in a labelled group. Cards are live windows: they always show the object's current words. Use when pointing the user at objects side by side. Do not use to write new text (use remember).")
            .input(object(json!({
                "canvas_id": {"type": "string", "pattern": "^cnv_[0-9A-Z]{26}$"},
                "refs": {"type": "array", "minItems": 1, "maxItems": 200,
                         "items": {"type": "string", "pattern": "^(rec|note|ent|les|dec|dir|dead)_[0-9A-Za-z]+$"},
                         "description": "Ids of the objects, e.g. note_…, rec_…, ent_…"},
                "group": {"type": "string", "maxLength": 120, "description": "Label of a frame around the new cards"},
            }), &["canvas_id", "refs"]))
            .out(&["canvas_id","cards","text"], &["canvas_id","cards","text"])
            .ex(json!({"canvas_id": "cnv_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD", "refs": ["note_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD"]})),
        B::new("canvas_fill", "Lay out a board from a question", Class::Write,
            "Make a board with a preview of up to 60 cards about a project or topic, grouped in phases where nothing happened for more than 14 days. The user keeps or discards the preview. Use when the user asks to lay out everything about something. Do not use to add single cards (use canvas_add).")
            .input(object(json!({
                "question": {"type": "string", "minLength": 1, "maxLength": 2000, "description": "e.g. Lay out everything about Fog Atlas by phase"},
                "selection": {"type": "object", "description": "Optional: {kind: project|space|folder|period|search|ids|collection|canvas, …} instead of reading the question"},
            }), &["question"]))
            .out(&["canvas_id","fill_id","cards","groups","kept","text"], &["canvas_id","fill_id","cards","kept","text"])
            .ex(json!({"question": "Lay out everything about Fog Atlas by phase"})),
        B::new("collection_query", "Query a collection", Class::Read,
            "Typed entities (books, people, projects, films, …) matching a filter such as type:Book status:reading rating>=4 author:\"Ursula\" -tag:essay since:2026-01-01, with their field values. Use when asked for a list of things of a kind. Do not use for full-text search of entries (use search).")
            .idem()
            .input(object(json!({
                "filter": {"type": "string", "maxLength": 2000},
                "sort": {"type": "array", "items": {"type": "string", "maxLength": 64}, "maxItems": 5, "description": "e.g. rating:desc, name"},
                "limit": int(1, 500, 50),
            }), &["filter"]))
            .out(&["total","rows","hidden","text"], &["total","rows","text"])
            .ex(json!({"filter": "type:Book status:reading rating>=4"})),
        B::new("set_field", "Suggest a field value", Class::Write,
            "Suggest a value for a field of an entity (e.g. the status of a book). It waits as a suggestion until the user accepts it; a value the user set stays. Use when you learned a value with evidence. Do not use for e-mail addresses or other sensitive fields.")
            .input(object(json!({
                "entity_id": {"type": "string", "pattern": "^ent_[0-9A-Z]{26}$"},
                "field": {"type": "string", "minLength": 1, "maxLength": 64},
                "value": {"description": "Text, number, date (2026-03-14), true/false, a list, or {entity_id} for a reference"},
            }), &["entity_id", "field", "value"]))
            .out(&["result","accepted","text"], &["result","accepted","text"])
            .ex(json!({"entity_id": "ent_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD", "field": "status", "value": "reading"})),
        B::new("get_block", "Read a block", Class::Read,
            "One block of an outline by its id (blk_…), the current version or an earlier one, with when it was edited. Use when a note refers to ((blk_…)). Do not use to read whole notes (use get_note).")
            .idem()
            .input(object(json!({
                "id": {"type": "string", "pattern": "^blk_[0-9a-z]{10}$"},
                "version": {"type": "integer", "minimum": 1},
            }), &["id"]))
            .out(&["id","note_id","note","text","version","current_version","edited","versions","referenced_by"], &["id","text","version","current_version"])
            .ex(json!({"id": "blk_a1b2c3d4e5"})),
        B::new("append_block", "Append a block", Class::Write,
            "Add a block to the end of a note's outline (or under a parent block); it is sealed at once as your entry. Use when adding a point to the user's outline. Do not use to change the user's blocks.")
            .input(object(json!({
                "note_id": {"type": "string", "pattern": "^note_[0-9A-Z]{26}$"},
                "text": {"type": "string", "minLength": 1, "maxLength": 20000},
                "parent_id": {"type": "string", "pattern": "^blk_[0-9a-z]{10}$"},
            }), &["note_id", "text"]))
            .out(&["id","record_id","seq","version","text"], &["id","record_id","text"])
            .ex(json!({"note_id": "note_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD", "text": "Check the annual plan price"})),
        // phase 8 (02 §6.9, §7.4, §8.5)
        B::new("studio_create", "Make a Studio output", Class::Write,
            "Make a report, presentation outline, mind map, timeline, quiz or card proposals from a selection of the record; every statement carries its source. Use when the user wants a document built from their own entries. Do not use for a quick answer; use ask.")
            .input(object(json!({
                "format": en(&["report","outline","mindmap","timeline","quiz","cards","audio"]),
                "selection": {"type": "object", "description": "A selection (02 §2.1): {\"kind\":\"search\",\"query\":\"…\"}, {\"kind\":\"space\",\"spaceId\":\"spc_…\"}, {\"kind\":\"ids\",\"ids\":[{\"type\":\"record\",\"id\":\"rec_…\"}]}, folder, project, period"},
                "options": {"type": "object", "description": "report: length (1 page, 3 pages, Full); outline: slides 5–25; quiz: count 5–50; cards: count 10–200, deck"},
            }), &["format", "selection"]))
            .out(&["id","status","job","format","title","mode","dropped_statements","version","text"], &["id","status","text"])
            .ex(json!({"format": "report", "selection": {"kind": "search", "query": "sync server"}})),
        B::new("studio_get", "Read a Studio output", Class::Read,
            "A Studio output with its footnotes and their state (live, amended, forgotten). Use when the user names an output, or after studio_create. Do not use to search the record.")
            .idem()
            .input(object(json!({"id": sd("std_…")}), &["id"]))
            .out(&["output","text"], &["output","text"])
            .ex(json!({"id": "std_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD"})),
        B::new("research", "Research a question", Class::Read,
            "Answer a question from the user's record first and, only if the user turned web research on, from web pages; own entries and web pages stay apart, every sentence is cited and checked against the user's decisions and dead ends. Use when a question needs what the user already knows plus outside sources. Do not use for record lookups alone; use ask.")
            .input(object(json!({
                "question": {"type": "string", "minLength": 3, "maxLength": 4000},
                "depth": en_d(&["quick","deep"], "quick"),
                "selection": {"type": "object", "description": "Narrow the own record to a selection (02 §2.1)"},
                "web": b(false),
            }), &["question"]))
            .out(&["id","answer","text"], &["id","answer","text"])
            .ex(json!({"question": "Which database fits the sync server?", "web": false})),
        B::new("reader_save", "Save a page to the Reader", Class::Write,
            "Load a web page once and save it to the user's Reader, every paragraph as a quoted entry. Use when the user asks to keep an article to read. Do not use to fetch pages for an answer; works only if the user allowed agents to save pages.")
            .input(object(json!({"url": {"type": "string", "pattern": "^https?://", "maxLength": 2000}}), &["url"]))
            .out(&["item","text"], &["item","text"])
            .ex(json!({"url": "https://example.org/article"})),
        B::new("highlights", "The user's highlights", Class::Read,
            "Highlights the user made in the Reader, newest first, with their article and margin notes. Use when asked what the user marked or found important in their reading. Do not use for the user's own notes; use search.")
            .idem()
            .input(object(json!({"query": s(), "since": {"type": "integer", "description": "Only highlights made since (UTC ms)"}}), &[]))
            .out(&["highlights","withheld_count","text"], &["highlights","text"])
            .ex(json!({"query": "local-first"})),
    ]
}

/// Every tool (07 §2.8, 19 §4, 13 §1.4, 14 §5).
#[must_use]
pub fn all() -> Vec<ToolSpec> {
    let mut v = memory();
    v.extend(find_and_entries());
    v.extend(notes_folders());
    v.extend(window());
    v.extend(admin());
    v.extend(special());
    for t in &mut v {
        if t.class == Class::Write || t.class == Class::Admin || t.class == Class::Outbound {
            t.ro = false;
        }
        if matches!(
            t.name,
            "file_entries" | "merge_folders" | "mark_not_mine" | "add_exclusion"
        ) {
            t.destructive = true;
        }
    }
    v
}

/// One tool by name.
#[must_use]
pub fn get(name: &str) -> Option<ToolSpec> {
    all().into_iter().find(|t| t.name == name)
}

/// The Citation schema, for documentation.
#[must_use]
pub fn citation_schema() -> Value {
    citation()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_schema_is_closed_and_has_no_ref() {
        let all = all();
        // 07 §2.8 and 19 §4: 50; usage_summary (12); phase 6: council, best_model, session_swarm;
        // Learn (15 A7): make_cards, due_cards, review_stats; 02 §3.5, §4.7, §5.5: seven more;
        // phase 8 (02 §6.9, §7.4, §8.5): studio_create, studio_get, research, reader_save, highlights
        assert_eq!(all.len(), 69);
        let mut names: Vec<&str> = all.iter().map(|t| t.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all.len(), "names are unique");
        for t in &all {
            assert_eq!(t.input["type"], "object", "{}", t.name);
            assert_eq!(t.input["additionalProperties"], false, "{}", t.name);
            assert!(!crate::schema::has_ref(&t.input), "{}", t.name);
            crate::schema::validate(&t.input, &t.example, "")
                .unwrap_or_else(|e| panic!("example of {}: {e}", t.name));
            assert!(t.description.contains("Use when"), "{}", t.name);
            assert!(t.description.contains("Do not use"), "{}", t.name);
        }
    }
}

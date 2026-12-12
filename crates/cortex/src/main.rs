//! `cortex` — one binary for the daemon and the command line (07 §1.1, §4).
//! Exit codes (07 §4.2): 0 ok · 1 internal · 2 usage · 3 service unreachable · 4 not found ·
//! 5 not allowed · 6 needs confirmation / off · 7 verify red · 9 locked · 10 conflict · 12 timeout · 13 upstream.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line program prints its result"
)]
#![allow(
    clippy::format_push_string,
    clippy::too_many_lines,
    clippy::items_after_statements,
    clippy::single_match_else,
    clippy::map_unwrap_or,
    clippy::doc_markdown,
    clippy::bool_to_int_with_if,
    clippy::while_let_loop,
    clippy::many_single_char_names,
    reason = "style lints in the command-line and HTTP glue; logic lints stay on"
)]

mod answers_api;
mod answers_b_api;
mod api;
mod app_trust;
#[cfg(all(test, target_os = "macos"))]
mod app_trust_tests;
mod audit;
mod builtin_api;
// the built-in AI (Apple silicon) and the spec-23 seats it runs as (macOS process tree)
#[cfg(all(test, target_os = "macos"))]
mod builtin_tests;
mod caller;
mod carry_api;
mod carry_cli;
// the pasteboard and the spec-23 seats (macOS)
#[cfg(all(test, target_os = "macos"))]
mod carry_tests;
mod cli;
mod client;
mod confirm;
mod daemon;
mod error;
// the process tree, terminals and exec of macOS (spec 23; Windows has its own check, D-104)
#[cfg(all(test, target_os = "macos"))]
#[path = "ffi/test_procs.rs"]
mod ffi_test_procs;
mod forget_api;
mod hook;
mod hooks_api;
mod hooks_install;
mod hub_api;
mod la_proof;
mod launcher_api;
// the launcher's seats of spec 23 (macOS process tree)
#[cfg(all(test, target_os = "macos"))]
mod launcher_tests;
mod learn_api;
mod local;
mod lock;
mod logs;
mod mcp_host;
mod mem;
mod memory_api;
mod notebooks_api;
mod p4ui_api;
mod p6a_api;
mod p6a_proxy;
#[cfg(test)]
mod p6a_tests;
mod p6b_api;
mod p6l_api;
mod p7_api;
#[cfg(test)]
mod p7_tests;
mod p8views_api;
mod plugins_api;
mod pulse_api;
mod range_api;
mod reader_api;
mod recall_api;
mod research_api;
#[cfg(all(test, target_os = "macos"))]
mod sec23_tests;
#[cfg(all(test, target_os = "macos"))]
mod sec23b_tests;
mod service;
mod setup_api;
mod ship_api;
mod ship_cli;
mod spaces_api;
mod state;
mod studio_api;
mod superset_api;
mod tables_api;
mod tutorial;
mod viz_layout;

use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

#[derive(Parser)]
#[allow(clippy::struct_excessive_bools, reason = "the global flags of 07 §4.1")]
#[command(
    name = "cortex",
    version,
    about = "Your private record, sealed as it happens."
)]
struct Cli {
    /// Record folder (same as CORTEX_HOME).
    #[arg(long, global = true)]
    home: Option<PathBuf>,
    /// One JSON object on stdout.
    #[arg(long, global = true)]
    json: bool,
    /// Indented JSON (with --json).
    #[arg(long, global = true)]
    pretty: bool,
    /// Print nothing but errors.
    #[arg(short, long, global = true)]
    quiet: bool,
    /// No colours (also NO_COLOR).
    #[arg(long, global = true)]
    no_color: bool,
    /// Log lines on stderr.
    #[arg(short, long, global = true)]
    verbose: bool,
    /// Timeout in milliseconds.
    #[arg(long, global = true, default_value_t = 30_000)]
    timeout: u64,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the background service.
    Daemon {
        /// First port to try (127.0.0.1 only).
        #[arg(long)]
        port: Option<u16>,
    },
    /// Pulse: tokens, costs, recall, ingest and the memory's health, as the tiles show them.
    Pulse,
    /// Service state, counts, ledger head, last block.
    Status {
        /// Show it again every 2 seconds (terminal only).
        #[arg(long)]
        watch: bool,
    },
    /// Packed memory for a task or question, as your AI gets it (`recall`).
    Recall {
        /// The task or question.
        query: Vec<String>,
        /// Project name, id or folder.
        #[arg(long)]
        project: Option<String>,
        /// Files involved, comma-separated.
        #[arg(long)]
        files: Option<String>,
        /// Token budget.
        #[arg(long, default_value_t = 2000)]
        budget: u32,
        /// cortex_memory, markdown or json.
        #[arg(long, default_value = "cortex_memory")]
        format: String,
    },
    /// Carry a conversation over to another AI (spec 25): without one, the five to choose from.
    Carry {
        /// The conversation (`conv_…`).
        conversation: Option<String>,
        /// Put the block on the pasteboard, hidden from clipboard managers (needs the setting
        /// `carry.allow_copy`).
        #[arg(long)]
        copy: bool,
        /// The block goes to a model on this Mac: keep the record's local-only spaces in it.
        #[arg(long)]
        local: bool,
        /// Token budget (standard 2,500).
        #[arg(long)]
        budget: Option<u32>,
    },
    /// The lessons that apply to a task, or all active ones (`lessons_for`).
    Lessons {
        /// The task.
        #[arg(long)]
        task: Option<String>,
        /// Files involved, comma-separated.
        #[arg(long)]
        files: Option<String>,
        /// Tool or command about to run.
        #[arg(long)]
        tool: Option<String>,
        /// low, med, high or critical.
        #[arg(long)]
        min_severity: Option<String>,
        /// Every active lesson, without a task.
        #[arg(long)]
        all: bool,
    },
    /// MCP over stdio (07 §2.1): a thin bridge to the service's socket, one per client session.
    Mcp {
        /// Client slug (written by CORTEX into the client's config).
        #[arg(long)]
        client: Option<String>,
        /// Profile (reserved).
        #[arg(long)]
        profile: Option<String>,
    },
    /// Search your record.
    Search {
        /// Words to find.
        query: Vec<String>,
        /// Maximum hits.
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Only `human`, `machine` or `quoted`.
        #[arg(long)]
        author: Option<String>,
        /// Only this project.
        #[arg(long)]
        project: Option<String>,
        /// Only this space.
        #[arg(long)]
        space: Option<String>,
        /// From this date.
        #[arg(long)]
        from: Option<String>,
        /// Until this date.
        #[arg(long)]
        to: Option<String>,
    },
    /// Ask your record a question; the answer cites its sources (`ask`).
    Ask {
        /// The question.
        question: Vec<String>,
        /// Allow general knowledge besides your record.
        #[arg(long)]
        world: bool,
        /// How many sources at most.
        #[arg(long, default_value_t = 12)]
        sources: u32,
    },
    /// A note: `cortex note new <title>` or `cortex note <title|id>`.
    Note {
        /// `new <title>` or a title or id.
        args: Vec<String>,
        /// Space of a new note.
        #[arg(long)]
        space: Option<String>,
        /// Project of a new note.
        #[arg(long)]
        project: Option<String>,
    },
    /// Your notes.
    Notes,
    /// Notebooks (15 B): `cortex notebook` lists them, `cortex notebook <id>` shows one,
    /// `cortex notebook ask <id> <question>` asks only its activated sources, `cortex notebook export <id>`
    /// writes the sharing folder into `exports/`.
    Notebook {
        /// Nothing, an id, `ask <id> <question>` or `export <id>`.
        args: Vec<String>,
    },
    /// Canvas boards (02 §3): `cortex canvas` lists them, `cortex canvas new <name>`,
    /// `cortex canvas add <cnv_id> <id>…`, `cortex canvas fill <cnv_id> <question> [--keep]`,
    /// `cortex canvas export <cnv_id>` (the open `.canvas` file).
    ///
    /// Example: `cortex canvas fill cnv_01J… Lay out everything about Fog Atlas by phase --keep`
    Canvas {
        /// Nothing, `new <name>`, `add <cnv_id> <id>…`, `fill <cnv_id> <question>`, `export <cnv_id>`.
        args: Vec<String>,
        /// `fill`: keep every card of the preview at once.
        #[arg(long)]
        keep: bool,
    },
    /// Types of entities (02 §4.7): `cortex types list`, `cortex types add-field <type> <label>
    /// <field_type> [--options '{"choices":["a","b"]}']`.
    ///
    /// Example: `cortex types add-field Book "Cooking time" duration`
    Types {
        /// `list` or `add-field <type> <label> <field_type>`.
        args: Vec<String>,
        /// Options of a new field as JSON.
        #[arg(long)]
        options: Option<String>,
    },
    /// A collection query (02 §4.5): `cortex collection query 'type:Book status:reading rating>=4'`.
    Collection {
        /// `query <filter>`.
        args: Vec<String>,
        /// Sort levels, e.g. `rating:desc,name`.
        #[arg(long)]
        sort: Option<String>,
    },
    /// Blocks of an outline (02 §5.5): `cortex block show <blk_id> [--version n]`,
    /// `cortex block append <note_id> <text>`.
    Block {
        /// `show <blk_id>` or `append <note_id> <text>`.
        args: Vec<String>,
        /// `show`: an earlier version.
        #[arg(long)]
        version: Option<i64>,
        /// `append`: under this block.
        #[arg(long)]
        parent: Option<String>,
    },
    /// Studio (02 §6.9): `cortex studio <format> --selection '<json>'` shows the estimate,
    /// `--yes` makes the output (report, outline, mindmap, timeline, quiz, cards; audio needs a model).
    Studio {
        /// report, outline, mindmap, timeline, quiz, cards, audio; or `list`, or an output id.
        format: String,
        /// The selection (02 §2.1), e.g. `{"kind":"search","query":"sync server"}`.
        #[arg(long)]
        selection: Option<String>,
        /// Format options as JSON, e.g. `{"length":"1 page"}`.
        #[arg(long)]
        options: Option<String>,
        /// Run without asking (after the estimate).
        #[arg(long)]
        yes: bool,
    },
    /// Research (02 §7.4): `cortex research "question" [--depth quick|deep] [--web]`. The web part
    /// runs only when "Research web search" is on in Settings → What can leave this Mac.
    Research {
        /// The question.
        question: Vec<String>,
        /// `quick` or `deep`.
        #[arg(long, default_value = "quick")]
        depth: String,
        /// Search the web too.
        #[arg(long)]
        web: bool,
    },
    /// Plugins (02 §10): `cortex plugin` lists them, `cortex plugin install <folder>` installs or
    /// updates one (it waits for your yes in Settings → Plugins, with Touch ID), `cortex plugin
    /// enable|disable|remove <id>`, `cortex plugin run <id> <command>`.
    Plugin {
        /// Nothing, `list`, `install <folder>`, `enable <id>`, `disable <id>`, `remove <id>`,
        /// `run <id> <command>`.
        args: Vec<String>,
    },
    /// The launcher from a terminal (02 §9): `cortex launch atlas` searches, `cortex launch "? …"`
    /// answers briefly with sources, `"+ …"` captures and seals, `"> seal now"` runs a command,
    /// `"save https://…"` saves into the Reader.
    Launch {
        /// The input as typed into the launcher.
        input: Vec<String>,
    },
    /// The sandboxed plugin process the service starts (02 §10.3); not for people.
    #[command(hide = true, name = "plugin-host")]
    PluginHost,
    /// Reader (02 §8.5): `cortex reader` lists the library, `cortex reader save <url|file>` saves
    /// (the page is loaded once), `cortex reader review` shows today's Daily Review.
    Reader {
        /// Nothing, `list`, `save <url|file>`, `review`, `highlights [query]`.
        args: Vec<String>,
    },
    /// Record a correction as a lesson (`correct`).
    Correct {
        /// What went wrong.
        #[arg(long)]
        mistake: String,
        /// What is right.
        #[arg(long)]
        fix: String,
        /// The rule to follow from now on.
        #[arg(long)]
        rule: Option<String>,
        /// low, med, high or critical.
        #[arg(long)]
        severity: Option<String>,
    },
    /// Record a decision (`decide`).
    Decide {
        /// Title.
        title: Vec<String>,
        /// What was decided.
        #[arg(long)]
        decision: String,
        /// Why.
        #[arg(long)]
        reasoning: Option<String>,
        /// A rejected alternative, `X: why not` (repeatable).
        #[arg(long = "alt")]
        alternatives: Vec<String>,
        /// The decision this one replaces.
        #[arg(long)]
        supersedes: Option<String>,
    },
    /// Directions you took and how they went (`directions`).
    Directions {
        /// Topic.
        #[arg(long)]
        topic: Option<String>,
        /// open, done, dropped, …
        #[arg(long)]
        status: Option<String>,
    },
    /// What was already tried and failed (`dead_ends`).
    DeadEnds {
        /// Topic.
        topic: Vec<String>,
    },
    /// Record how a direction turned out (`record_outcome`).
    Outcome {
        /// `dir_…`
        direction: String,
        /// worked, failed, mixed, abandoned (or the tool's words: implemented, confirmed, refuted,
        /// partly, dropped)
        result: String,
        /// One sentence.
        #[arg(long)]
        summary: Option<String>,
        /// Records that show it.
        #[arg(long)]
        evidence: Vec<String>,
    },
    /// What happened when (`timeline`).
    Timeline {
        /// Entity.
        #[arg(long)]
        entity: Option<String>,
        /// Project.
        #[arg(long)]
        project: Option<String>,
        /// From.
        #[arg(long)]
        from: Option<String>,
        /// To.
        #[arg(long)]
        to: Option<String>,
        /// day, week, month.
        #[arg(long)]
        granularity: Option<String>,
    },
    /// When a topic first came up (`first_mention`).
    First {
        /// Topic.
        topic: Vec<String>,
    },
    /// What to do next (`what_next`).
    Next,
    /// One entry with its seal.
    Open {
        /// `rec_…`
        id: String,
        /// Entries around it.
        #[arg(long)]
        context: Option<u32>,
        /// Show it in the window too.
        #[arg(long)]
        window: bool,
    },
    /// A whole conversation (`thread`).
    Thread {
        /// `rec_…` or `conv_…`
        id: String,
    },
    /// Export the record: `zip` (the Preservation Package in one file, default), `preservation`
    /// (the same as a folder), `json`, `csv` or `markdown` (07 §4.3, 17 C1).
    Export {
        /// zip, preservation, json, csv or markdown.
        #[arg(long, default_value = "zip")]
        format: String,
        /// Folder the export goes into (default: the record's exports folder).
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
        /// Only records of this space.
        #[arg(long)]
        space: Option<String>,
        /// Only records from this day on (YYYY-MM-DD).
        #[arg(long)]
        from: Option<String>,
        /// Only records up to this day (YYYY-MM-DD).
        #[arg(long = "to")]
        to_day: Option<String>,
        /// Add an unencrypted SQLite copy of the database (Preservation Package only).
        #[arg(long)]
        include_sqlite: bool,
    },
    /// Back up the record, encrypted with a passphrase (06 §6). The passphrase is asked in the
    /// terminal, or read from the first line of stdin with `--passphrase-stdin`.
    Backup {
        /// Target folder (outside the record folder, e.g. an external disk).
        #[arg(long)]
        to: PathBuf,
        /// Read the passphrase from stdin.
        #[arg(long)]
        passphrase_stdin: bool,
    },
    /// Restore a backup into an empty record folder (`--home`, or the default record folder when
    /// it holds no record): decrypt, check, new master key, verify, `restored_from_backup`.
    Restore {
        /// The `.cortexbackup` file.
        file: PathBuf,
        /// Read the passphrase from stdin.
        #[arg(long)]
        passphrase_stdin: bool,
        /// Only check the backup and show its manifest; restore nothing.
        #[arg(long)]
        check: bool,
    },
    /// Forget an entry for good (the person only).
    Forget {
        /// `rec_…`
        id: String,
        /// Confirm (terminal only).
        #[arg(long)]
        yes: bool,
    },
    /// The tools of the registry: `cortex tool list`, `cortex tool <name> [json|-] [--schema]`.
    Tool {
        /// `list` or a tool name.
        name: Option<String>,
        /// The input as JSON, or `-` for stdin.
        input: Option<String>,
        /// Show the input schema.
        #[arg(long)]
        schema: bool,
    },
    /// AI agents: `list`, `allow <c>`, `revoke <c>`, `config <c> [--http]`, `setup <c>`, `remove <c>`.
    Agents {
        /// list | allow | revoke | config | setup | remove
        action: String,
        /// The agent (claude-code, codex, cursor, …).
        client: Option<String>,
        /// The HTTP snippet instead of stdio.
        #[arg(long)]
        http: bool,
        /// Apply without asking.
        #[arg(long)]
        yes: bool,
    },
    /// Claude Code hooks: `install`, `uninstall`, `status [--fix]`, `test` (07 §3.8).
    Hooks {
        /// install | uninstall | status | test
        action: String,
        /// session-start,prompt,pre-tool,stop,session-end (default: all but pre-tool).
        #[arg(long)]
        events: Option<String>,
        /// user (~/.claude/settings.json) or project (<repo>/.claude/settings.json).
        #[arg(long, default_value = "user")]
        scope: String,
        /// The Claude Code settings file to change (overrides --scope).
        #[arg(long)]
        settings: Option<PathBuf>,
        /// A Claude Code config folder; its settings.json is changed.
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// The binary the hooks run (default: <record>/bin/cortex).
        #[arg(long)]
        bin: Option<PathBuf>,
        /// Apply without asking.
        #[arg(long)]
        yes: bool,
        /// With status: repair what is missing or outdated.
        #[arg(long)]
        fix: bool,
        /// Show the change, write nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Run by Claude Code: reads the hook JSON on stdin, prints the answer (07 §3).
    Hook {
        /// session-start | prompt | pre-tool | stop | session-end
        event: String,
    },
    /// The memory proxy (phase 6).
    Proxy {
        /// status | enable | disable | apps | add-app | remove-app | stats
        action: String,
        /// App name.
        name: Option<String>,
    },
    /// Settings: `get <key>`, `set <key> <value>`, `list`, `path`, `edit`.
    Config {
        /// get | set | list | path | edit
        action: String,
        /// Key.
        key: Option<String>,
        /// Value (JSON or text).
        value: Option<String>,
    },
    /// Lock the record now.
    Lock,
    /// Unlock: asks for your password or Touch ID in the app.
    Unlock,
    /// Open the app, optionally at a view.
    OpenApp {
        /// View name.
        view: Option<String>,
    },
    /// Log lines (they hold no content).
    Logs {
        /// Keep printing new lines.
        #[arg(long)]
        follow: bool,
        /// Only lines of this level.
        #[arg(long)]
        level: Option<String>,
        /// mcp, proxy, hooks or jobs.
        #[arg(long)]
        component: Option<String>,
        /// How many lines.
        #[arg(long, default_value_t = 50)]
        lines: usize,
    },
    /// Shell completions (bash, zsh, fish).
    Completions {
        /// bash | zsh | fish
        shell: String,
    },
    /// Add an entry (`-` reads stdin).
    Add {
        /// The text.
        text: Vec<String>,
        /// Kind (idea, decision, plan, …).
        #[arg(long)]
        kind: Option<String>,
        /// Write as machine even in a terminal.
        #[arg(long)]
        as_machine: bool,
    },
    /// The latest ledger entries.
    Ledger {
        /// How many.
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// Day blocks and their stamps.
    Blocks,
    /// Seal every past day that is still open.
    Seal,
    /// Check the whole ledger (exit 7 when red).
    Verify,
    /// Export a proof package for a ledger entry.
    Prove {
        /// Ledger seq (`812` or `seq_812`).
        seq: String,
        /// Prove without revealing the content.
        #[arg(long)]
        sealed: bool,
        /// Write the package here.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Public time stamps: on, off, status.
    Timestamps {
        /// on | off | status
        action: String,
        /// Services (opentimestamps, digicert, freetsa, sectigo).
        #[arg(long = "service")]
        services: Vec<String>,
    },
    /// Stamp a sealed day now.
    Stamp {
        /// Day `YYYY-MM-DD`.
        day: String,
    },
    /// Import a source: `claude_code` (optionally with a folder), another kind with `--path`, or
    /// `auto` to let the importers recognise the path.
    Import {
        /// `claude_code`, `auto`, or a kind such as `chatgpt_export`
        source: String,
        /// File, ZIP or folder (default for `claude_code`: ~/.claude/projects).
        #[arg(long)]
        path: Option<PathBuf>,
    },
    /// Show what the importers recognise a file, ZIP or folder as. Imports nothing.
    Detect {
        /// File, ZIP or folder.
        path: PathBuf,
    },
    /// Jobs; `cortex jobs pause|resume|cancel <job>`.
    Jobs {
        /// pause | resume | cancel
        action: Option<String>,
        /// Job id.
        job: Option<String>,
    },
    /// Record Live: on, off, status.
    Live {
        /// on | off | status
        action: String,
    },
    /// Sources of the Bring-in hub with their state; `cortex sources scan` looks at the known
    /// places again (nothing is read or imported by a scan).
    Sources {
        /// scan
        action: Option<String>,
    },
    /// Exclusion rules: `cortex exclude add "<rule>"`, `cortex exclude list`,
    /// `cortex exclude remove <id>`.
    Exclude {
        /// add | list | remove
        action: String,
        /// The rule line (add) or the rule id (remove).
        rule: Vec<String>,
        /// Instead of a rule line: source, folder, project, keyword, conversation, app, regex, …
        #[arg(long = "type")]
        kind: Option<String>,
        /// The value for `--type`.
        #[arg(long)]
        value: Option<String>,
        /// Also hide the entries that are already there.
        #[arg(long)]
        past: bool,
    },
    /// Mark a conversation (or a record, source, project) as not yours; `--undo` takes it back.
    NotMine {
        /// `conv_…`, `rec_…`, `src_…` or `prj_…`
        id: String,
        /// Take the mark back.
        #[arg(long)]
        undo: bool,
    },
    /// launchd service: install, uninstall, start, stop, restart, status.
    Service {
        /// Action.
        action: String,
    },
    /// Spec 23 §4: count, read-only, what the person's own profiles read before the CLI gap was
    /// closed (D-066). Counts only, no contents. `scripts/audit_cli_reads.mjs` wraps it.
    #[command(name = "audit-cli-reads", hide = true)]
    AuditCliReads,
    /// Check the installation (07 §4.3): service, ports, symlink, launchd, agents and hooks,
    /// FileVault, cloud folder, Spotlight marker, keychain, free disk, logs and crash reports, and
    /// the memory of every CORTEX process (20 §3.7). `--fix` repairs what needs no question.
    Doctor {
        /// Repair what can be repaired without asking.
        #[arg(long)]
        fix: bool,
    },
    /// Local API address (the app token lives only in the app, spec 23).
    Api {
        /// Kept for old scripts: the token is never printed any more.
        #[arg(long)]
        show_token: bool,
    },
    /// Take over a v1 record (06 §3.5): `cortex v1 verify --from <folder>` checks a copy with the v1
    /// rules; `cortex v1 bridge --from <folder> --home <new folder>` builds a new record bound to it.
    /// The v1 folder is only read, never changed.
    V1 {
        /// verify | bridge
        action: String,
        /// The v1 record folder (contains cortex.db and db.key).
        #[arg(long)]
        from: std::path::PathBuf,
    },
    /// Council (13 §1.4): one hard question to several models with the same memory, cross-checked.
    Council {
        /// The question.
        question: Vec<String>,
        /// Models, comma separated (`claude,gpt,gemini`).
        #[arg(long)]
        models: Option<String>,
        /// Cost limit in USD (standard 0.50).
        #[arg(long)]
        max_cost: Option<f64>,
    },
    /// Code Swarm of a coding session (14 §5): the files it read, changed, created and their links.
    Swarm {
        /// Session (`conv_…`); none with `--live`.
        session: Option<String>,
        /// The newest coding session.
        #[arg(long)]
        live: bool,
    },
    /// Agent Ops of a coding session (14 §5): roles, metric row, verification matrix.
    Ops {
        /// Session (`conv_…`); none with `--live`.
        session: Option<String>,
        /// The newest coding session.
        #[arg(long)]
        live: bool,
    },
    /// The built-in AI (spec 22): `cortex builtin status`, or `cortex builtin bench [model]` — the
    /// throughput benchmark of an installed model on this Mac (nothing leaves it). Downloading a
    /// model is the app's, with Touch ID.
    Builtin {
        /// status or bench
        action: String,
        /// Catalogue name (bench; the chosen model when left out).
        model: Option<String>,
    },
    /// Demo record and animation demos: `cortex demo install [--limit N]`, or
    /// `cortex demo <boot|birth|morph|dimension|click|magnet|search|scrub|panels|candidates|tree|scoreboard|spectrum|crt-boot>`
    /// `[--motion m] [--record out.mp4]`
    /// (09 §12; development builds, runs scripts/demo.mjs against the dev server).
    Demo {
        /// install, or the name of an animation
        action: String,
        /// Records to import.
        #[arg(long)]
        limit: Option<usize>,
        /// Motion mode for an animation demo: full, calm or off.
        #[arg(long)]
        motion: Option<String>,
        /// Record the animation as video (film mode, frame-exact).
        #[arg(long)]
        record: Option<std::path::PathBuf>,
    },
    /// Promo Studio (spec 18): `cortex promo list`, `cortex promo render <script.yaml>
    /// [--format 9x16|16x9|1x1]`, `cortex promo check <video.mp4>` (development builds; runs
    /// promo/promo.mjs of the source tree; only writes files, nothing is uploaded).
    Promo {
        /// list, render or check
        action: String,
        /// The script (render) or the video (check).
        target: Option<std::path::PathBuf>,
        /// Output format for render: 9x16, 16x9 or 1x1 (both 9x16 and 16x9 when left out).
        #[arg(long)]
        format: Option<String>,
    },
}

/// `cortex promo …` (18 §7): hands over to the Promo Studio of the source tree (`promo/promo.mjs`),
/// which records the real app in film mode and composes the video with ffmpeg (D-107).
fn run_promo(
    action: &str,
    target: Option<&std::path::Path>,
    format: Option<&str>,
) -> std::result::Result<(), String> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(r) = std::env::var("CORTEX_REPO") {
        dirs.push(r.into());
    }
    if let Ok(c) = std::env::current_dir() {
        dirs.extend(c.ancestors().map(std::path::Path::to_path_buf));
    }
    if let Ok(e) = std::env::current_exe() {
        dirs.extend(e.ancestors().map(std::path::Path::to_path_buf));
    }
    let script = dirs
        .iter()
        .map(|d| d.join("promo/promo.mjs"))
        .find(|p| p.is_file())
        .ok_or("the Promo Studio (promo/promo.mjs) is part of the source tree; run this from the repository or set CORTEX_REPO")?;
    let mut cmd = std::process::Command::new("node");
    cmd.arg(&script).arg(action);
    if let Some(t) = target {
        cmd.arg(t);
    }
    if let Some(f) = format {
        cmd.args(["--format", f]);
    }
    let st = cmd
        .status()
        .map_err(|e| format!("could not start node: {e}"))?;
    if st.success() {
        Ok(())
    } else {
        Err(format!("promo {action} failed ({st})"))
    }
}

/// `cortex demo <name>` (09 §12): hands over to the demo runner of the source tree, which plays the
/// animation in headless Chrome on the GPU and prints frame statistics or records a video (D-024).
fn run_demo(
    name: &str,
    motion: Option<&str>,
    record: Option<&std::path::Path>,
) -> std::result::Result<(), String> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(r) = std::env::var("CORTEX_REPO") {
        dirs.push(r.into());
    }
    if let Ok(c) = std::env::current_dir() {
        dirs.extend(c.ancestors().map(std::path::Path::to_path_buf));
    }
    if let Ok(e) = std::env::current_exe() {
        dirs.extend(e.ancestors().map(std::path::Path::to_path_buf));
    }
    let script = dirs
        .iter()
        .map(|d| d.join("scripts/demo.mjs"))
        .find(|p| p.is_file())
        .ok_or("the demo runner (scripts/demo.mjs) is part of the source tree; run this from the repository or set CORTEX_REPO")?;
    let mut cmd = std::process::Command::new("node");
    cmd.arg(&script).arg(name);
    if let Some(m) = motion {
        cmd.args(["--motion", m]);
    }
    if let Some(r) = record {
        cmd.arg("--record").arg(r);
    } else {
        cmd.arg("--json");
    }
    let st = cmd
        .status()
        .map_err(|e| format!("could not start node: {e}"))?;
    if st.success() {
        Ok(())
    } else {
        Err(format!("demo {name} failed ({st})"))
    }
}

/// The human at an interactive terminal, not an agent (07 §4.1).
fn human_tty() -> bool {
    let agent = ["CLAUDECODE", "CODEX_SANDBOX", "GEMINI_CLI", "CURSOR_AGENT"]
        .iter()
        .any(|k| std::env::var_os(k).is_some());
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal() && !agent
}

/// The outcome words of the command line in the words of `record_outcome` (07 §2.8.1).
fn outcome_word(w: &str) -> &str {
    match w {
        "worked" => "confirmed",
        "failed" => "refuted",
        "mixed" => "partly",
        "abandoned" => "dropped",
        other => other,
    }
}

fn detected_agent() -> String {
    for (k, n) in [
        ("CLAUDECODE", "claude-code"),
        ("CODEX_SANDBOX", "codex"),
        ("GEMINI_CLI", "gemini-cli"),
        ("CURSOR_AGENT", "cursor"),
    ] {
        if std::env::var_os(k).is_some() {
            return format!("cli:{n}");
        }
    }
    "cli".into()
}

#[allow(clippy::struct_excessive_bools, reason = "the global flags of 07 §4.1")]
struct Ctx {
    sock: PathBuf,
    json: bool,
    pretty: bool,
    quiet: bool,
    timeout: Duration,
    home: cortex_core::paths::Home,
    /// Start the launchd service when it is not running: only for the person's own record (the
    /// launchd service serves that one), never for a record named by --home or CORTEX_HOME.
    autostart: bool,
}

impl Ctx {
    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<client::Resp, u8> {
        let tty = human_tty();
        match client::request(&self.sock, method, path, body, tty, self.timeout) {
            Ok(r) => Ok(r),
            // the service took the call and is still working on it (or waits for the person)
            Err(e) if client::connected_but_silent(&e) => {
                Err(self.fail(&client::silent_error(&self.sock, self.timeout)))
            }
            Err(_) if !self.autostart => {
                self.fail(&json!({"error": {"code": "CORTEX_UNAVAILABLE", "message": "the CORTEX service is not running", "retryable": true,
                    "hint": "Start it with `cortex daemon` for this record."}}));
                Err(3)
            }
            Err(_) => {
                // try once to start the service (07 §1.5), wait up to 3 s
                let _ = service::control("start");
                for _ in 0..30 {
                    std::thread::sleep(Duration::from_millis(100));
                    match client::request(&self.sock, method, path, body, tty, self.timeout) {
                        Ok(r) => return Ok(r),
                        Err(e) if client::connected_but_silent(&e) => {
                            return Err(self.fail(&client::silent_error(&self.sock, self.timeout)));
                        }
                        Err(_) => {}
                    }
                }
                self.fail(&json!({"error": {"code": "CORTEX_UNAVAILABLE", "message": "the CORTEX service is not running", "retryable": true,
                    "hint": "Start it with `cortex service start` or `cortex daemon`."}}));
                Err(3)
            }
        }
    }
    fn fail(&self, body: &Value) -> u8 {
        let code = body
            .pointer("/error/code")
            .and_then(Value::as_str)
            .unwrap_or("INTERNAL");
        if self.json {
            println!("{}", self.render(body));
        } else {
            eprintln!(
                "{}",
                body.pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("error")
            );
            if let Some(h) = body.pointer("/error/hint").and_then(Value::as_str) {
                eprintln!("{h}");
            }
        }
        error::ApiError::exit_code(code)
    }
    /// GET/POST JSON; prints errors; returns the value on 2xx.
    fn json_call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, u8> {
        let r = self.call(method, path, body)?;
        let v = r.json();
        if (200..300).contains(&r.status) {
            Ok(v)
        } else {
            Err(self.fail(&v))
        }
    }
    fn render(&self, v: &Value) -> String {
        if self.pretty {
            serde_json::to_string_pretty(v).unwrap_or_default()
        } else {
            v.to_string()
        }
    }
    fn out(&self, v: &Value, text: impl FnOnce(&Value) -> String) {
        if self.json {
            println!("{}", self.render(v));
        } else if !self.quiet {
            println!("{}", text(v));
        }
    }
}

fn day_time(ms: i64) -> String {
    let tz = jiff::tz::TimeZone::system();
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| "?".into(),
        |t| tz.to_datetime(t).strftime("%-d %b %Y %H:%M").to_string(),
    )
}

fn notebook_cmd(cx: &Ctx, args: &[String]) -> Result<(), u8> {
    let enc = |s: &str| s.replace('/', "%2F");
    match args.first().map(String::as_str) {
        None => {
            let v = cx.json_call("GET", "/api/notebooks", None)?;
            cx.out(&v, |v| {
                let list = v["notebooks"].as_array().cloned().unwrap_or_default();
                if list.is_empty() {
                    return "No notebooks yet. Make one in Lab → Notebooks.".into();
                }
                list.iter()
                    .map(|n| {
                        format!(
                            "{}  {} · {} of {} sources on · {} outputs",
                            n["id"].as_str().unwrap_or(""),
                            n["title"].as_str().unwrap_or(""),
                            n["enabled"],
                            n["sources"],
                            n["outputs"]
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            Ok(())
        }
        Some("ask") if args.len() >= 3 => {
            let q = args[2..].join(" ");
            let v = cx.json_call(
                "POST",
                &format!("/api/notebooks/{}/chat", enc(&args[1])),
                Some(&json!({"question": q})),
            )?;
            cx.out(&v, |v| {
                let mut s = v["answer"].as_str().unwrap_or("").to_string();
                for f in v["footnotes"].as_array().into_iter().flatten() {
                    s.push_str(&format!(
                        "\n[{}] {} · {} · {}",
                        f["n"],
                        f["label"].as_str().unwrap_or(""),
                        f["date"].as_str().unwrap_or(""),
                        f["unit_id"].as_str().unwrap_or("")
                    ));
                }
                s
            });
            Ok(())
        }
        Some("export") if args.len() == 2 => {
            let v = cx.json_call("POST", &format!("/api/notebooks/{}/export", enc(&args[1])), None)?;
            cx.out(&v, |v| format!("Exported to {}", v["export"]["path"].as_str().unwrap_or("")));
            Ok(())
        }
        Some(id) if args.len() == 1 && id.starts_with("nbk_") => {
            let v = cx.json_call("GET", &format!("/api/notebooks/{}", enc(id)), None)?;
            cx.out(&v, |v| {
                let n = &v["notebook"];
                let mut s = n["title"].as_str().unwrap_or("").to_string();
                for src in n["sources"].as_array().into_iter().flatten() {
                    s.push_str(&format!(
                        "\n  [{}] {} · {} · {}",
                        if src["enabled"] == true { "on " } else { "off" },
                        src["label"].as_str().unwrap_or(""),
                        src["type"].as_str().unwrap_or(""),
                        src["id"].as_str().unwrap_or("")
                    ));
                }
                s
            });
            Ok(())
        }
        _ => Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
            "message": "use: cortex notebook | cortex notebook <nbk_id> | cortex notebook ask <nbk_id> <question> | cortex notebook export <nbk_id>"}}))),
    }
}

fn bad_use(cx: &Ctx, text: &str) -> u8 {
    cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": text}}))
}

fn canvas_cmd(cx: &Ctx, args: &[String], keep: bool) -> Result<(), u8> {
    let enc = |s: &str| s.replace('/', "%2F");
    match args.first().map(String::as_str) {
        None | Some("list") => {
            let v = cx.json_call("GET", "/api/canvas", None)?;
            cx.out(&v, |v| {
                let list = v["boards"].as_array().cloned().unwrap_or_default();
                if list.is_empty() {
                    return "No boards yet. Start one with: cortex canvas new <name>".into();
                }
                list.iter()
                    .map(|b| format!("{}  {} · {} cards · {}", b["id"].as_str().unwrap_or(""),
                        b["name"].as_str().unwrap_or(""), b["cards"], b["file"].as_str().unwrap_or("")))
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            Ok(())
        }
        Some("new") if args.len() >= 2 => {
            let v = cx.json_call("POST", "/api/canvas", Some(&json!({"name": args[1..].join(" ")})))?;
            cx.out(&v, |v| format!("{}  {}", v["board"]["id"].as_str().unwrap_or(""), v["board"]["file"].as_str().unwrap_or("")));
            Ok(())
        }
        Some("add") if args.len() >= 3 => {
            let refs: Vec<Value> = args[2..]
                .iter()
                .map(|id| match cortex_core::superset::ObjectRef::from_id(id) {
                    Some(r) => Ok(json!({"type": r.kind, "id": r.id})),
                    None => Err(id.clone()),
                })
                .collect::<Result<_, _>>()
                .map_err(|id| bad_use(cx, &format!("{id} is not an object id (rec_, note_, ent_, les_, dec_, dir_, dead_)")))?;
            let v = cx.json_call("POST", &format!("/api/canvas/{}/cards", enc(&args[1])), Some(&json!({"refs": refs})))?;
            cx.out(&v, |v| format!("{} card(s) added", v["cards"].as_array().map_or(0, Vec::len)));
            Ok(())
        }
        Some("fill") if args.len() >= 3 => {
            let id = enc(&args[1]);
            let v = cx.json_call("POST", &format!("/api/canvas/{id}/fill"), Some(&json!({"question": args[2..].join(" ")})))?;
            let fid = v["proposal"]["fill_id"].as_str().unwrap_or("").to_string();
            if keep {
                let k = cx.json_call("POST", &format!("/api/canvas/{id}/fill/{fid}/keep"), Some(&json!({})))?;
                cx.out(&k, |k| format!("{} · cortex canvas export {}", k["text"].as_str().unwrap_or(""), args[1]));
            } else {
                cx.out(&v, |v| format!("Preview {fid}: {}. Keep it in the app, or run again with --keep.",
                    v["proposal"]["text"].as_str().unwrap_or("")));
            }
            Ok(())
        }
        Some("export") if args.len() == 2 => {
            let v = cx.json_call("GET", &format!("/api/canvas/{}/export", enc(&args[1])), None)?;
            cx.out(&v, |v| v["text"].as_str().unwrap_or("").to_string());
            Ok(())
        }
        _ => Err(bad_use(cx, "use: cortex canvas | new <name> | add <cnv_id> <id>… | fill <cnv_id> <question> [--keep] | export <cnv_id>")),
    }
}

fn types_cmd(cx: &Ctx, args: &[String], options: Option<&str>) -> Result<(), u8> {
    match args.first().map(String::as_str) {
        None | Some("list") => {
            let v = cx.json_call("GET", "/api/types", None)?;
            cx.out(&v, |v| {
                v["types"].as_array().into_iter().flatten().map(|t| {
                    let fields: Vec<String> = t["fields"].as_array().into_iter().flatten()
                        .map(|f| format!("{}: {}", f["key"].as_str().unwrap_or(""), f["field_type"].as_str().unwrap_or("")))
                        .collect();
                    format!("{} {} ({}) · {}", t["mark"].as_str().unwrap_or(""), t["label"].as_str().unwrap_or(""), t["count"], fields.join(", "))
                }).collect::<Vec<_>>().join("\n")
            });
            Ok(())
        }
        Some("add-field") if args.len() == 4 => {
            let opts: Value = match options {
                Some(o) => serde_json::from_str(o).map_err(|e| bad_use(cx, &format!("--options is no JSON: {e}")))?,
                None => json!({}),
            };
            let v = cx.json_call(
                "POST",
                &format!("/api/types/{}/fields", args[1].replace('/', "%2F")),
                Some(&json!({"label": args[2], "field_type": args[3], "options": opts})),
            )?;
            cx.out(&v, |v| format!("{} · {}", v["field"]["key"].as_str().unwrap_or(""), v["field"]["field_type"].as_str().unwrap_or("")));
            Ok(())
        }
        _ => Err(bad_use(cx, "use: cortex types list | cortex types add-field <type> <label> <field_type> [--options JSON]")),
    }
}

fn collection_cmd(cx: &Ctx, args: &[String], sort: Option<&str>) -> Result<(), u8> {
    match args.first().map(String::as_str) {
        Some("query") if args.len() >= 2 => {
            let sort: Vec<&str> = sort.map(|s| s.split(',').collect()).unwrap_or_default();
            let v = cx.json_call(
                "POST",
                "/api/collections/query",
                Some(&json!({"q": args[1..].join(" "), "sort": sort, "limit": 1000})),
            )?;
            cx.out(&v, |v| {
                let cols: Vec<(String, String)> = v["columns"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| {
                        (
                            c["key"].as_str().unwrap_or("").to_string(),
                            c["label"].as_str().unwrap_or("").to_string(),
                        )
                    })
                    .collect();
                let mut s = format!("{} match", v["total"]);
                for r in v["rows"].as_array().into_iter().flatten() {
                    let cells: Vec<String> = cols
                        .iter()
                        .filter_map(|(k, l)| {
                            r["cells"][k]["display"]
                                .as_str()
                                .filter(|d| !d.is_empty())
                                .map(|d| format!("{l}: {d}"))
                        })
                        .collect();
                    s.push_str(&format!(
                        "\n{}  {} · {}",
                        r["id"].as_str().unwrap_or(""),
                        r["name"].as_str().unwrap_or(""),
                        cells.join(" · ")
                    ));
                }
                s
            });
            Ok(())
        }
        _ => Err(bad_use(
            cx,
            "use: cortex collection query '<filter>' [--sort rating:desc,name]",
        )),
    }
}

fn block_cmd(
    cx: &Ctx,
    args: &[String],
    version: Option<i64>,
    parent: Option<&str>,
) -> Result<(), u8> {
    match args.first().map(String::as_str) {
        Some("show") if args.len() == 2 => {
            let q = version.map(|v| format!("?version={v}")).unwrap_or_default();
            let v = cx.json_call("GET", &format!("/api/blocks/{}{q}", args[1].replace('/', "%2F")), None)?;
            cx.out(&v, |v| {
                let b = &v["block"];
                format!("{} · v{} of {}{} · {}\n{}", b["id"].as_str().unwrap_or(""), b["version"], b["current_version"],
                    b["edited"].as_str().map(|e| format!(" · {e}")).unwrap_or_default(),
                    b["note_title"].as_str().unwrap_or(""), b["text"].as_str().unwrap_or(""))
            });
            Ok(())
        }
        Some("append") if args.len() >= 3 => {
            let v = cx.json_call(
                "POST",
                &format!("/api/outline/{}/blocks", args[1].replace('/', "%2F")),
                Some(&json!({"text": args[2..].join(" "), "parent_id": parent})),
            )?;
            cx.out(&v, |v| format!("{} sealed (seq {})", v["block"]["id"].as_str().unwrap_or(""), v["committed"]["seq"]));
            Ok(())
        }
        _ => Err(bad_use(cx, "use: cortex block show <blk_id> [--version n] | cortex block append <note_id> <text> [--parent blk_id]")),
    }
}

fn parse_json_arg(cx: &Ctx, what: &str, s: Option<&str>) -> Result<Value, u8> {
    match s {
        None => Ok(Value::Null),
        Some(t) => serde_json::from_str(t).map_err(|e| {
            cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
                "message": format!("--{what} is not JSON: {e}")}}))
        }),
    }
}

fn studio_cmd(
    cx: &Ctx,
    format: &str,
    selection: Option<&str>,
    options: Option<&str>,
    yes: bool,
) -> Result<(), u8> {
    if format == "list" {
        let v = cx.json_call("GET", "/api/studio", None)?;
        cx.out(&v, |v| {
            let list = v["outputs"].as_array().cloned().unwrap_or_default();
            if list.is_empty() {
                return "No Studio outputs yet. Make one in Lab → Studio or with `cortex studio report --selection …`.".into();
            }
            list.iter()
                .map(|o| {
                    format!(
                        "{}  {} · v{} · {} sources · {}",
                        o["id"].as_str().unwrap_or(""),
                        o["title"].as_str().unwrap_or(""),
                        o["version"],
                        o["sources"],
                        o["mode"].as_str().unwrap_or("")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        });
        return Ok(());
    }
    if format.starts_with("std_") {
        let v = cx.json_call("GET", &format!("/api/studio/{format}/markdown"), None)?;
        cx.out(&v, |v| v["markdown"].as_str().unwrap_or("").to_string());
        return Ok(());
    }
    let sel = parse_json_arg(cx, "selection", selection)?;
    if sel.is_null() {
        return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
            "message": "use: cortex studio <format> --selection '{\"kind\":\"search\",\"query\":\"…\"}' [--options '{…}'] --yes"}})));
    }
    let body = json!({"format": format, "selection": sel, "options": parse_json_arg(cx, "options", options)?});
    let est = cx.json_call("POST", "/api/studio/estimate", Some(&body))?;
    if let Some(n) = est["estimate"]["needs_model"].as_str() {
        return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": n}})));
    }
    if !yes {
        cx.out(&est, |v| {
            format!(
                "{}\n{}Run it with --yes.",
                v["estimate"]["line"].as_str().unwrap_or(""),
                v["estimate"]["large"]
                    .as_str()
                    .map(|l| format!("{l}\n"))
                    .unwrap_or_default()
            )
        });
        return Ok(());
    }
    let v = cx.json_call("POST", "/api/studio", Some(&body))?;
    let id = v["output"]["id"].as_str().unwrap_or_default().to_string();
    if matches!(format, "report" | "outline") {
        let md = cx.json_call("GET", &format!("/api/studio/{id}/markdown"), None)?;
        cx.out(&v, |_| md["markdown"].as_str().unwrap_or("").to_string());
    } else {
        cx.out(&v, |v| {
            format!(
                "{} made: {} ({} sources). Open it in Lab → Studio.",
                v["output"]["title"].as_str().unwrap_or(""),
                v["output"]["id"].as_str().unwrap_or(""),
                v["output"]["live"].as_array().map_or(0, Vec::len)
            )
        });
    }
    Ok(())
}

fn research_cmd(cx: &Ctx, question: &str, depth: &str, web: bool) -> Result<(), u8> {
    if question.trim().is_empty() {
        return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
            "message": "use: cortex research \"question\" [--depth quick|deep] [--web]"}})));
    }
    let v = cx.json_call(
        "POST",
        "/api/research",
        Some(&json!({"question": question, "depth": depth, "web": web})),
    )?;
    cx.out(&v, |v| {
        let a = &v["run"]["answer"];
        let mut s = String::new();
        if let Some(n) = a["notice"].as_str() {
            s.push_str(n);
            s.push('\n');
        }
        for x in a["sentences"].as_array().into_iter().flatten() {
            let tag = match x["mark"].as_str().unwrap_or("") {
                "known" => "KNOWN ",
                "new" => "NEW   ",
                "contradicts_decision" => "CONTRADICTS A DECISION ",
                _ => "CONTRADICTS A DEAD END ",
            };
            s.push_str(&format!("{tag}{}\n", x["text"].as_str().unwrap_or("")));
        }
        s.push_str("FROM YOUR RECORD\n");
        let own = a["own"].as_array().cloned().unwrap_or_default();
        if own.is_empty() {
            s.push_str("  Nothing in your record about this yet.\n");
        }
        for o in own {
            s.push_str(&format!(
                "  {} · {} · {}\n",
                o["id"].as_str().unwrap_or(""),
                o["label"].as_str().unwrap_or(""),
                o["date"].as_str().unwrap_or("")
            ));
        }
        let web = a["web"].as_array().cloned().unwrap_or_default();
        if !web.is_empty() {
            s.push_str("FROM THE WEB\n");
            for w in web {
                s.push_str(&format!(
                    "  W{} {} · {}\n",
                    w["n"],
                    w["domain"].as_str().unwrap_or(""),
                    w["url"].as_str().unwrap_or("")
                ));
            }
        }
        s.trim_end().to_string()
    });
    Ok(())
}

/// `cortex launch …` (02 §9): the launcher's modes through the same routes as the window.
fn launch_cmd(cx: &Ctx, input: &str) -> Result<(), u8> {
    use cortex_core::launcher::Mode;
    let enc = |q: &str| -> String {
        q.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    };
    let lines = |v: &Value| -> String {
        v["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| {
                format!(
                    "{:<8} {}  ·  {}",
                    i["kind"].as_str().unwrap_or(""),
                    i["title"].as_str().unwrap_or(""),
                    i["subtitle"].as_str().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    match cortex_core::launcher::mode(input) {
        Mode::Search(_) => {
            let v = cx.json_call("GET", &format!("/api/launcher?q={}", enc(input)), None)?;
            cx.out(&v, |v| {
                let l = lines(v);
                if l.is_empty() {
                    "Nothing found.".into()
                } else {
                    l
                }
            });
        }
        Mode::Ask(q) => {
            let v = cx.json_call("POST", "/api/launcher/ask", Some(&json!({"question": q})))?;
            cx.out(&v, |v| {
                let src: Vec<String> = v["citations"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| {
                        format!(
                            "  [{}] {} · {}",
                            c["n"],
                            c["date"].as_str().unwrap_or("undated"),
                            c["quote"].as_str().unwrap_or("")
                        )
                    })
                    .collect();
                format!("{}\n{}", v["answer"].as_str().unwrap_or(""), src.join("\n"))
            });
        }
        Mode::Capture(text) => {
            let v = cx.json_call(
                "POST",
                "/api/add",
                Some(&json!({"text": text, "client": "launcher"})),
            )?;
            cx.out(&v, |v| {
                let at = v["sealed_at"]
                    .as_i64()
                    .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                    .map(|t| {
                        jiff::tz::TimeZone::system()
                            .to_datetime(t)
                            .strftime("%H:%M")
                            .to_string()
                    })
                    .unwrap_or_default();
                format!(
                    "Sealed {at} · {}",
                    if v["verified"] == json!(true) {
                        "verified"
                    } else {
                        "not verified"
                    }
                )
            });
        }
        Mode::Command(c) => {
            let v = cx.json_call(
                "GET",
                &format!("/api/launcher?q={}", enc(&format!("> {c}"))),
                None,
            )?;
            let Some(first) = v["items"].as_array().and_then(|a| a.first()).cloned() else {
                return Err(cx.fail(&json!({"error": {"code": "NOT_FOUND", "message": format!("no command {c:?}")}})));
            };
            let id = first["id"].as_str().unwrap_or("");
            let out = match (first["plugin"].as_str(), id) {
                (Some(p), _) => {
                    cx.json_call("POST", &format!("/api/plugins/{p}/commands/{id}"), None)?
                }
                (None, "seal-now") => cx.json_call("POST", "/api/seal", None)?,
                (None, "verify-ledger") => cx.json_call("POST", "/api/verify", None)?,
                (None, "lock") => cx.json_call("POST", "/api/lock", None)?,
                _ => json!({"opens": id, "message": "This command opens in the CORTEX window."}),
            };
            cx.out(&out, |o| {
                format!(
                    "{}: {}",
                    first["title"].as_str().unwrap_or(id),
                    o.get("message")
                        .and_then(Value::as_str)
                        .map_or_else(|| "done".to_string(), str::to_string)
                )
            });
        }
        Mode::Save(url) => {
            let v = cx.json_call("POST", "/api/reader/save", Some(&json!({"url": url})))?;
            cx.out(&v, |v| {
                format!(
                    "Saved \u{201c}{}\u{201d} to the Reader.",
                    v["item"]["title"].as_str().unwrap_or("")
                )
            });
        }
    }
    Ok(())
}

fn plugin_line(p: &Value) -> String {
    format!(
        "{}  {} {} · {}{}",
        p["manifest"]["id"].as_str().unwrap_or(""),
        p["manifest"]["name"].as_str().unwrap_or(""),
        p["manifest"]["version"].as_str().unwrap_or(""),
        p["state"].as_str().unwrap_or(""),
        p["disabled_reason"]
            .as_str()
            .map(|r| format!(" ({r})"))
            .unwrap_or_default()
    )
}

/// `cortex plugin …` (02 §10.1): the same routes as Settings → Plugins. The yes that lets a plugin
/// run is only given in the app, with Touch ID (D-069).
fn plugin_cmd(cx: &Ctx, args: &[String]) -> Result<(), u8> {
    let a = |i: usize| args.get(i).map(String::as_str);
    match (a(0), a(1), a(2)) {
        (None | Some("list"), None, None) => {
            let v = cx.json_call("GET", "/api/plugins", None)?;
            cx.out(&v, |v| {
                let list = v["plugins"].as_array().cloned().unwrap_or_default();
                if list.is_empty() {
                    return "No plugins. Install one with `cortex plugin install <folder>`.".into();
                }
                list.iter().map(plugin_line).collect::<Vec<_>>().join("\n")
            });
            Ok(())
        }
        (Some("install"), Some(path), None) => {
            let p = std::fs::canonicalize(path).map_err(|e| {
                cx.fail(&json!({"error": {"code": "NOT_FOUND", "message": format!("{path}: {e}")}}))
            })?;
            let v = cx.json_call("POST", "/api/plugins/install", Some(&json!({"path": p})))?;
            cx.out(&v, |v| {
                let i = &v["installed"];
                let rights: Vec<String> = i["plugin"]["rights"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r.as_str().map(|r| format!("  {r}")))
                    .collect();
                format!(
                    "{}\n{}\nIt runs after your yes in Settings → Plugins (Touch ID).",
                    plugin_line(&i["plugin"]),
                    rights.join("\n")
                )
            });
            Ok(())
        }
        (Some(op @ ("enable" | "disable")), Some(id), None) => {
            let v = cx.json_call("POST", &format!("/api/plugins/{id}/{op}"), None)?;
            cx.out(&v, |v| plugin_line(&v["plugin"]));
            Ok(())
        }
        (Some("remove"), Some(id), None) => {
            let v = cx.json_call("DELETE", &format!("/api/plugins/{id}"), None)?;
            cx.out(&v, |_| format!("Removed {id}. What it wrote stays in your record."));
            Ok(())
        }
        (Some("run"), Some(id), Some(cmd)) => {
            let v = cx.json_call("POST", &format!("/api/plugins/{id}/commands/{cmd}"), None)?;
            cx.out(&v, |v| {
                let r = &v["result"];
                if r["ok"] == json!(true) {
                    format!("Done. {}", r["value"])
                } else {
                    r["message"].as_str().unwrap_or("failed").to_string()
                }
            });
            Ok(())
        }
        _ => Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
            "message": "cortex plugin [list | install <folder> | enable <id> | disable <id> | remove <id> | run <id> <command>]"}}))),
    }
}

fn reader_cmd(cx: &Ctx, args: &[String]) -> Result<(), u8> {
    match args.first().map(String::as_str) {
        None | Some("list") => {
            let v = cx.json_call("GET", "/api/reader", None)?;
            cx.out(&v, |v| {
                let list = v["items"].as_array().cloned().unwrap_or_default();
                if list.is_empty() {
                    return "The Reader is empty. Save a page with `cortex reader save <url>`.".into();
                }
                list.iter()
                    .map(|i| {
                        format!(
                            "{}  {} · {} · {} highlights · {:.0} % read",
                            i["id"].as_str().unwrap_or(""),
                            i["title"].as_str().unwrap_or(""),
                            i["site"].as_str().unwrap_or("—"),
                            i["highlights"],
                            i["progress"].as_f64().unwrap_or(0.0) * 100.0
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            Ok(())
        }
        Some("save") if args.len() == 2 => {
            let a = &args[1];
            let body = if a.starts_with("http://") || a.starts_with("https://") {
                json!({"url": a})
            } else {
                let p = std::fs::canonicalize(a).map_err(|e| {
                    cx.fail(&json!({"error": {"code": "NOT_FOUND", "message": format!("{a}: {e}")}}))
                })?;
                json!({"path": p})
            };
            let v = cx.json_call("POST", "/api/reader/save", Some(&body))?;
            cx.out(&v, |v| {
                format!(
                    "Saved \u{201c}{}\u{201d} ({} paragraphs).",
                    v["item"]["title"].as_str().unwrap_or(""),
                    v["item"]["paragraphs"]
                )
            });
            Ok(())
        }
        Some("review") => {
            let v = cx.json_call("GET", "/api/reader/review", None)?;
            cx.out(&v, |v| {
                let r = &v["review"];
                if let Some(e) = r["empty"].as_str() {
                    return e.to_string();
                }
                r["cards"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| {
                        format!(
                            "\u{201c}{}\u{201d}\n  {} · {}",
                            c["highlight"]["text"].as_str().unwrap_or(""),
                            c["highlight"]["title"].as_str().unwrap_or(""),
                            c["highlight"]["id"].as_str().unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            Ok(())
        }
        Some("highlights") => {
            let q = args[1..].join(" ");
            let path = if q.is_empty() {
                "/api/reader/highlights".to_string()
            } else {
                format!(
                    "/api/reader/highlights?q={}",
                    q.replace('%', "%25").replace(' ', "%20").replace('&', "%26")
                )
            };
            let v = cx.json_call("GET", &path, None)?;
            cx.out(&v, |v| {
                v["highlights"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|h| {
                        format!(
                            "\u{201c}{}\u{201d} — {}",
                            h["text"].as_str().unwrap_or(""),
                            h["title"].as_str().unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            Ok(())
        }
        _ => Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
            "message": "use: cortex reader | cortex reader save <url|file> | cortex reader review | cortex reader highlights [query]"}}))),
    }
}

fn status_text(v: &Value) -> String {
    let mut s = format!(
        "cortex {} · {}\nrecords {} · conversations {} · sealed days {}\nledger head #{} {} · sealed {}",
        v["version"].as_str().unwrap_or(""),
        v["service"].as_str().unwrap_or(""),
        v["counts"]["records"],
        v["counts"]["conversations"],
        v["counts"]["sealed_blocks"],
        v["head"]["seq"],
        v["head"]["hash"].as_str().unwrap_or(""),
        v["head"]["sealed_at"].as_str().unwrap_or("")
    );
    if let Some(b) = v.get("last_block").filter(|b| !b.is_null()) {
        s.push_str(&format!(
            "\nlast block {} · {} · {} entries",
            b["day"].as_str().unwrap_or(""),
            b["status"].as_str().unwrap_or(""),
            b["entries"]
        ));
    }
    s.push_str(&format!(
        "\nrecord live {} · time stamps {}",
        if v["record_live"].as_bool() == Some(true) {
            "on"
        } else {
            "off"
        },
        if v["stamping"]["enabled"].as_bool() == Some(true) {
            "on"
        } else {
            "off"
        }
    ));
    s
}

fn author_mark(a: &str) -> &'static str {
    match a {
        "human" => "[you]",
        "machine" => "[ai]",
        "quoted" => "[quoted]",
        _ => "[system]",
    }
}

fn init_logging(home: &cortex_core::paths::Home, daemon: bool) {
    let filter = tracing_subscriber::EnvFilter::try_from_env("CORTEX_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    if daemon {
        // 07 §8.10: JSON lines, rotated daily, no content; a panic leaves a crash report
        let dir = logs::dir_for(home);
        logs::install_panic_hook(dir.clone(), "daemon", Some(70));
        let _ = tracing_subscriber::fmt()
            .json()
            .with_env_filter(filter)
            .with_writer(logs::Make(logs::DailyLog::new(&dir, "cortexd")))
            .try_init();
        return;
    }
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .without_time()
        .try_init();
}

#[allow(clippy::too_many_lines, reason = "one arm per command")]
fn run(cli: Cli) -> u8 {
    let home = match cortex_core::paths::Home::resolve(cli.home.as_deref()) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let explicit_home = cli.home.is_some() || std::env::var_os("CORTEX_HOME").is_some();
    if let Cmd::Hook { event } = &cli.cmd {
        // 07 §3.1 / 20 §3.1: thin and fast — no logging setup, no database, always exit 0
        return hook::main(event, &home, cli.home.is_some());
    }
    // the stdio bridge stays thin (20 §3.1): no log subscriber, stdout is JSON-RPC only
    if !matches!(cli.cmd, Cmd::Mcp { .. }) && (cli.verbose || matches!(cli.cmd, Cmd::Daemon { .. }))
    {
        init_logging(&home, matches!(cli.cmd, Cmd::Daemon { .. }));
    }
    let cx = Ctx {
        sock: home.socket(),
        json: cli.json || cli.pretty,
        pretty: cli.pretty,
        quiet: cli.quiet,
        timeout: Duration::from_millis(cli.timeout),
        home: home.clone(),
        autostart: !explicit_home,
    };
    let r: Result<(), u8> = (|| {
        match cli.cmd {
        Cmd::Mcp { .. } => Err(3), // handled in `main`
        Cmd::Daemon { port } => Err(daemon::run(&daemon::Options {
            home: cli.home.clone(),
            port,
        })),
        Cmd::V1 { action, from } => {
            let src = cortex_core::keys::KeySource::from_env();
            let v = match action.as_str() {
                "verify" => {
                    let scratch = std::env::temp_dir().join(format!("cortex-v1-verify-{}", std::process::id()));
                    serde_json::to_value(cortex_core::v1_bridge::verify_folder(&from, &scratch).map_err(|e| cx.fail(&json!({"error": {"code": "V1", "message": e.to_string()}})))?)
                }
                "bridge" => serde_json::to_value(
                    cortex_core::v1_bridge::bridge(&from, cli.home.as_deref(), &src, &cortex_core::clock::SystemClock)
                        .map_err(|e| cx.fail(&json!({"error": {"code": "V1", "message": e.to_string()}})))?,
                ),
                _ => return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": "use verify or bridge"}}))),
            }
            .unwrap_or_default();
            cx.out(&v, |v| serde_json::to_string_pretty(v).unwrap_or_default());
            Ok(())
        }
        Cmd::Status { watch } => {
            if watch && std::io::stdout().is_terminal() && !cx.json {
                loop {
                    let v = cx.json_call("GET", "/api/status", None)?;
                    print!("\x1b[2J\x1b[H");
                    println!("{}", status_text(&v));
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
            let v = cx.json_call("GET", "/api/status", None)?;
            cx.out(&v, status_text);
            Ok(())
        }
        Cmd::Pulse => {
            let v = cx.json_call("GET", "/api/pulse", None)?;
            cx.out(&v, cortex_core::pulse::tiles::text);
            Ok(())
        }
        Cmd::Recall { query, project, files, budget, format } => {
            cli::recall(&cx, &query, project, files, budget, &format)
        }
        Cmd::Carry { conversation, copy, local, budget } => carry_cli::run(
            &cx,
            &carry_cli::Args {
                conversation,
                copy,
                local,
                budget,
                pasteboard: None,
            },
        ),
        Cmd::Lessons { task, files, tool, min_severity, all } => {
            cli::lessons(&cx, task, files, tool, min_severity, all)
        }
        Cmd::Ask { question, world, sources } => cli::tool(
            &cx,
            "ask",
            &json!({"question": question.join(" "), "world_knowledge": world, "max_sources": sources}),
            "ask",
        ),
        Cmd::Note { args, .. } => match args.first().map(String::as_str) {
            Some("new") => {
                Err(cli::later(&cx, "note new", "writing a note by hand (notes are written by the notes step; `cortex add` keeps a thought)", "phase 6 (Write editor)"))
            }
            Some(_) => {
                let n = args.join(" ");
                let key = if n.starts_with("note_") { "id" } else { "title" };
                cli::tool(&cx, "get_note", &json!({key: n}), "note")
            }
            None => Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": "use: cortex note new <title> | cortex note <title|id>"}}))),
        },
        Cmd::Notes => cli::tool(&cx, "list_notes", &json!({}), "notes"),
        Cmd::Notebook { args } => notebook_cmd(&cx, &args),
        Cmd::Studio {
            format,
            selection,
            options,
            yes,
        } => studio_cmd(&cx, &format, selection.as_deref(), options.as_deref(), yes),
        Cmd::Research {
            question,
            depth,
            web,
        } => research_cmd(&cx, &question.join(" "), &depth, web),
        Cmd::Reader { args } => reader_cmd(&cx, &args),
        Cmd::Plugin { args } => plugin_cmd(&cx, &args),
        Cmd::Launch { input } => launch_cmd(&cx, &input.join(" ")),
        Cmd::Canvas { args, keep } => canvas_cmd(&cx, &args, keep),
        Cmd::Types { args, options } => types_cmd(&cx, &args, options.as_deref()),
        Cmd::Collection { args, sort } => collection_cmd(&cx, &args, sort.as_deref()),
        Cmd::Block { args, version, parent } => block_cmd(&cx, &args, version, parent.as_deref()),
        Cmd::Correct { mistake, fix, rule, severity } => cli::tool(
            &cx,
            "correct",
            &json!({"mistake": mistake, "fix": fix, "rule": rule, "severity": severity}),
            "correct",
        ),
        Cmd::Decide { title, decision, reasoning, alternatives, supersedes } => {
            let alts: Vec<Value> = alternatives
                .iter()
                .map(|a| match a.split_once(':') {
                    Some((o, w)) => json!({"option": o.trim(), "why_not": w.trim()}),
                    None => json!({"option": a.trim()}),
                })
                .collect();
            cli::tool(
                &cx,
                "decide",
                &json!({"title": title.join(" "), "decision": decision, "reasoning": reasoning, "alternatives": alts, "supersedes": supersedes}),
                "decide",
            )
        }
        Cmd::Directions { topic, status } => {
            cli::tool(&cx, "directions", &json!({"topic": topic, "status": status.map(|s| vec![s])}), "directions")
        }
        Cmd::DeadEnds { topic } => {
            cli::tool(&cx, "dead_ends", &json!({"topic": topic.join(" ")}), "dead-ends")
        }
        Cmd::Outcome { direction, result, summary, evidence } => cli::tool(
            &cx,
            "record_outcome",
            &json!({"direction_id": direction, "result": outcome_word(&result), "summary": summary, "evidence": evidence}),
            "outcome",
        ),
        Cmd::Timeline { entity, project, from, to, granularity } => cli::tool(
            &cx,
            "timeline",
            &json!({"entity": entity, "project": project, "from": from, "to": to, "granularity": granularity}),
            "timeline",
        ),
        Cmd::First { topic } => {
            cli::tool(&cx, "first_mention", &json!({"topic": topic.join(" ")}), "first")
        }
        Cmd::Next => cli::tool(&cx, "what_next", &json!({}), "next"),
        Cmd::Open { id, context, window } => {
            if context.is_some() || window {
                return cli::tool(
                    &cx,
                    "open_entry",
                    &json!({"id": id, "context": context, "show_in_window": window}),
                    "open",
                );
            }
            let v = cx.json_call("GET", &format!("/api/records/{}", url_encode(&id)), None)?;
            cx.out(&v, |v| {
                let r = v.get("record").unwrap_or(v);
                format!(
                    "{}  {}  {}\n{}",
                    r["id"].as_str().unwrap_or(&id),
                    day_time(r["created_at"].as_i64().unwrap_or(0)),
                    author_mark(r["author"].as_str().unwrap_or("")),
                    r["text"].as_str().unwrap_or("")
                )
            });
            Ok(())
        }
        Cmd::Thread { id } => cli::tool(&cx, "thread", &json!({"id": id}), "thread"),
        Cmd::Export { format, out, space, from, to_day, include_sqlite } => {
            ship_cli::export(&cx, &format, out.as_deref(), space, from, to_day, include_sqlite)
        }
        Cmd::Backup { to, passphrase_stdin } => ship_cli::backup(&cx, &to, passphrase_stdin),
        Cmd::Restore { file, passphrase_stdin, check } => {
            ship_cli::restore(&cx, &file, passphrase_stdin, check)
        }
        Cmd::Forget { id, yes } => cli::forget(&cx, &id, yes, human_tty()),
        Cmd::Tool { name, input, schema } => {
            cli::tool_cmd(&cx, name.as_deref(), input.as_deref(), schema)
        }
        Cmd::Agents { action, client, .. } if action == "allow" => {
            // spec 23 §3 rule 2: the terminal does not decide; it opens the Touch-ID panel in the app
            let c = client.unwrap_or_default();
            let v = cx.json_call("GET", "/api/agents/approvals", None)?;
            let req = v["requests"].as_array().into_iter().flatten().find(|r| r["client"] == c.as_str()).and_then(|r| r["request"].as_str()).map(str::to_string);
            let Some(req) = req.filter(|r| r.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')) else {
                return Err(cx.fail(&json!({"error": {"code": "NOT_FOUND", "message": format!("no request of {c} is waiting"), "hint": "It appears when the agent first reads from CORTEX; then allow it in the app."}})));
            };
            let _ = std::process::Command::new("/usr/bin/open").args(["-g", "-j", &format!("cortex://approve?request={req}")]).status();
            cx.out(&json!({"request": req, "message": "CORTEX asks for Touch ID now."}), |v| v["message"].as_str().unwrap_or("").to_string());
            Ok(())
        }
        Cmd::Agents { action, client, http, yes } => {
            let c = client.clone().unwrap_or_default();
            let (m, path, body) = match action.as_str() {
                "list" => ("GET", "/api/agents".to_string(), None),
                "revoke" if !c.is_empty() => ("POST", format!("/api/agents/{}/revoke", url_encode(&c)), Some(json!({}))),
                "config" if !c.is_empty() => ("GET", format!("/api/agents/{}/snippet?transport={}", url_encode(&c), if http { "http" } else { "stdio" }), None),
                "setup" if !c.is_empty() => ("POST", format!("/api/agents/{}/config/{}", url_encode(&c), if yes { "apply" } else { "preview" }), Some(json!({}))),
                "remove" if !c.is_empty() => ("POST", format!("/api/agents/{}/config/remove", url_encode(&c)), Some(json!({}))),
                _ => return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": "use: cortex agents list | allow <c> | revoke <c> | config <c> [--http] | setup <c> [--yes] | remove <c>"}}))),
            };
            let v = cx.feature_call(m, &path, body.as_ref(), &format!("agents {action}"))?;
            cx.out(&v, |v| v.get("snippet").or_else(|| v.get("diff")).and_then(Value::as_str).map_or_else(|| serde_json::to_string_pretty(v).unwrap_or_default(), str::to_string));
            Ok(())
        }
        Cmd::Hooks { action, events, scope, settings, config_dir, bin, yes, fix, dry_run } => {
            cli::hooks(&cx, &cli::HooksOpts { action, events, scope, settings, config_dir, bin, yes, fix, dry_run })
        }
        Cmd::Hook { .. } | Cmd::PluginHost => Ok(()),
        Cmd::Proxy { .. } => Err(cli::later(&cx, "proxy", "the memory proxy for apps with a changeable base URL", "phase 6 (Memory-Proxy)")),
        Cmd::Config { action, key, value } => cli::config(&cx, &action, key.as_deref(), value.as_deref()),
        Cmd::Lock => cli::lock(&cx, false),
        Cmd::Unlock => cli::lock(&cx, true),
        Cmd::OpenApp { view } => cli::open_app(&cx, view.as_deref()),
        Cmd::Logs { follow, level, component, lines } => {
            cli::logs(&cx, component.as_deref(), level.as_deref(), lines, follow, explicit_home)
        }
        Cmd::Completions { shell } => {
            use clap::CommandFactory as _;
            match cli::completions(&shell, &Cli::command()) {
                Some(script) => {
                    print!("{script}");
                    Ok(())
                }
                None => Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": "use: cortex completions bash | zsh | fish"}}))),
            }
        }
        Cmd::Search {
            query,
            limit,
            author,
            project,
            space,
            from,
            to,
        } => {
            let q = query.join(" ");
            let mut path = format!("/api/records?limit={limit}&q={}", url_encode(&q));
            for (k, v) in [("author", author), ("project", project), ("space", space), ("from", from), ("to", to)] {
                if let Some(v) = v {
                    path.push_str(&format!("&{k}={}", url_encode(&v)));
                }
            }
            let v = cx.json_call("GET", &path, None)?;
            cx.out(&v, |v| {
                let rows: Vec<String> = v["records"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|h| {
                                format!(
                                    "{:<10} {}  {:<8} {}",
                                    h["short"].as_str().unwrap_or(""),
                                    day_time(h["created_at"].as_i64().unwrap_or(0)),
                                    author_mark(h["author"].as_str().unwrap_or("")),
                                    h["excerpt"].as_str().unwrap_or("").replace('\n', " ")
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if rows.is_empty() {
                    "No entries found.".into()
                } else {
                    rows.join("\n")
                }
            });
            Ok(())
        }
        Cmd::Add {
            text,
            kind,
            as_machine,
        } => {
            let mut t = text.join(" ");
            if t == "-" {
                let mut s = String::new();
                let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut s);
                t = s;
            }
            if t.trim().is_empty() {
                return Err(cx.fail(
                    &json!({"error": {"code": "INVALID_ARGUMENT", "message": "nothing to add"}}),
                ));
            }
            let body = json!({"text": t, "kind": kind, "as_machine": as_machine || !human_tty(), "client": detected_agent()});
            let v = cx.json_call("POST", "/api/add", Some(&body))?;
            cx.out(&v, |v| {
                format!(
                    "{} sealed {} · {} · {}",
                    v["short"].as_str().unwrap_or(""),
                    day_time(v["sealed_at"].as_i64().unwrap_or(0)),
                    if v["verified"].as_bool() == Some(true) {
                        "verified"
                    } else {
                        "unverified"
                    },
                    v["author"].as_str().unwrap_or("")
                )
            });
            Ok(())
        }
        Cmd::Ledger { limit } => {
            let v = cx.json_call("GET", &format!("/api/ledger?limit={limit}"), None)?;
            cx.out(&v, |v| {
                v["entries"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|e| {
                                format!(
                                    "#{:<7} {}  {:<8} {:<9} {}  {}",
                                    e["seq"],
                                    day_time(e["sealed_at"].as_i64().unwrap_or(0)),
                                    e["author"].as_str().unwrap_or(""),
                                    e["op"].as_str().unwrap_or(""),
                                    &e["hash"].as_str().unwrap_or("")
                                        [..12.min(e["hash"].as_str().unwrap_or("").len())],
                                    e["excerpt"]
                                        .as_str()
                                        .unwrap_or("")
                                        .replace('\n', " ")
                                        .chars()
                                        .take(60)
                                        .collect::<String>()
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default()
            });
            Ok(())
        }
        Cmd::Blocks => {
            let v = cx.json_call("GET", "/api/blocks", None)?;
            cx.out(&v, |v| {
                v["blocks"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|b| {
                                format!(
                                    "{}  {:<8} {:>6} entries  {}",
                                    b["day"].as_str().unwrap_or(""),
                                    b["status"].as_str().unwrap_or(""),
                                    b["entries"],
                                    b["fingerprint"].as_str().unwrap_or("")
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default()
            });
            Ok(())
        }
        Cmd::Seal => {
            let v = cx.json_call("POST", "/api/seal", Some(&json!({})))?;
            cx.out(&v, |v| {
                let d = v["sealed"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                if d.is_empty() {
                    "Nothing to seal: today's block seals at midnight.".into()
                } else {
                    format!("sealed {d}")
                }
            });
            Ok(())
        }
        Cmd::Verify => {
            let v = cx.json_call("POST", "/api/verify", Some(&json!({})))?;
            cx.out(&v, |v| {
                let mut lines: Vec<String> = v["report"]["days"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|d| {
                                format!(
                                    "{}  {:<8} {:>6} entries  {}",
                                    d["day"].as_str().unwrap_or(""),
                                    d["status"].as_str().unwrap_or("").to_uppercase(),
                                    d["entries"],
                                    d["block_status"].as_str().unwrap_or("")
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for f in v["report"]["findings"].as_array().into_iter().flatten() {
                    lines.push(format!(
                        "{} {}  {}",
                        f["check"].as_str().unwrap_or(""),
                        f["severity"].as_str().unwrap_or("").to_uppercase(),
                        f["message"].as_str().unwrap_or("")
                    ));
                }
                lines.push(format!(
                    "{} · {} entries checked",
                    v["result"].as_str().unwrap_or("").to_uppercase(),
                    v["report"]["entries_checked"]
                ));
                lines.join("\n")
            });
            match v["result"].as_str() {
                Some("broken") => Err(7),
                _ => Ok(()),
            }
        }
        Cmd::Prove { seq, sealed, out } => {
            let r = cx.call(
                "GET",
                &format!(
                    "/api/proof/{}?reveal={}",
                    seq.trim_start_matches("seq_"),
                    if sealed { 0 } else { 1 }
                ),
                None,
            )?;
            if !(200..300).contains(&r.status) {
                return Err(cx.fail(&r.json()));
            }
            let saved = r.header("x-cortex-path").map(PathBuf::from);
            let path = match out {
                Some(p) => {
                    if std::fs::write(&p, &r.body).is_err() {
                        return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": format!("cannot write {}", p.display())}})));
                    }
                    p
                }
                None => saved.unwrap_or_default(),
            };
            let stamped = r.header("x-cortex-stamped") == Some("1");
            cx.out(
                &json!({"path": path, "bytes": r.body.len(), "stamped": stamped}),
                |v| {
                    format!(
                        "{} · {} bytes · {}",
                        v["path"].as_str().unwrap_or(""),
                        v["bytes"],
                        if stamped {
                            "publicly stamped"
                        } else {
                            "local only: no public time stamp yet"
                        }
                    )
                },
            );
            Ok(())
        }
        Cmd::Timestamps { action, services } => {
            let v = match action.as_str() {
                "status" => cx.json_call("GET", "/api/stamping", None)?,
                "on" | "off" => {
                    let svc = if services.is_empty() { None } else { Some(services) };
                    cx.json_call("POST", "/api/stamping", Some(&json!({"enabled": action == "on", "services": svc})))?
                }
                _ => return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": "use on, off or status"}}))),
            };
            cx.out(&v, |v| {
                format!(
                    "time stamps {} · RFC 3161: {} · OpenTimestamps: {}",
                    if v["enabled"].as_bool() == Some(true) {
                        "on"
                    } else {
                        "off"
                    },
                    v["rfc3161"]
                        .as_array()
                        .map(|a| a
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", "))
                        .unwrap_or_default(),
                    if v["opentimestamps"].as_bool() == Some(true) {
                        "on"
                    } else {
                        "off"
                    }
                )
            });
            Ok(())
        }
        Cmd::Stamp { day } => {
            let v = cx.json_call(
                "POST",
                &format!("/api/blocks/{day}/stamp"),
                Some(&json!({})),
            )?;
            cx.out(&v, |v| {
                format!(
                    "confirmed {} · pending {} · failed {}",
                    v["confirmed"], v["pending"], v["failed"]
                )
            });
            Ok(())
        }
        Cmd::Import { source, path } => {
            let v = cx.json_call(
                "POST",
                "/api/import",
                Some(&json!({"source": source, "path": path})),
            )?;
            cx.out(&v, |v| {
                let job = v["job"].as_str().unwrap_or("");
                if v["files"].is_null() {
                    format!("{job} queued")
                } else {
                    format!("{job} queued · {} files", v["files"])
                }
            });
            Ok(())
        }
        Cmd::Detect { path } => {
            let v = cx.json_call("POST", "/api/import/detect", Some(&json!({"path": path})))?;
            cx.out(&v, |v| {
                let list = v["detections"].as_array().cloned().unwrap_or_default();
                if list.is_empty() {
                    return "No importer recognises this.".to_string();
                }
                list.iter()
                    .map(|d| {
                        format!(
                            "{}  {:.2}{}",
                            d["kind"].as_str().unwrap_or(""),
                            d["confidence"].as_f64().unwrap_or(0.0),
                            if d["automatic"].as_bool() == Some(true) {
                                ""
                            } else {
                                "  (ask)"
                            }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            Ok(())
        }
        Cmd::Jobs { action, job } => {
            if let (Some(a), Some(j)) = (action.as_deref(), job.as_deref()) {
                let v = cx.json_call("POST", &format!("/api/jobs/{j}/{a}"), Some(&json!({})))?;
                cx.out(&v, |_| format!("{j}: {a}"));
                return Ok(());
            }
            let v = cx.json_call("GET", "/api/jobs", None)?;
            cx.out(&v, |v| {
                v["jobs"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|j| {
                                format!(
                                    "{}  {:<14} {:<10} {:>4.0}%",
                                    j["id"].as_str().unwrap_or(""),
                                    j["type"].as_str().unwrap_or(""),
                                    j["status"].as_str().unwrap_or(""),
                                    j["progress"].as_f64().unwrap_or(0.0) * 100.0
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default()
            });
            Ok(())
        }
        Cmd::Live { action } => {
            let v = match action.as_str() {
                "status" => cx.json_call("GET", "/api/live", None)?,
                "on" | "off" => cx.json_call("POST", "/api/live", Some(&json!({"on": action == "on"})))?,
                _ => return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": "use on, off or status"}}))),
            };
            cx.out(&v, |v| {
                format!(
                    "record live {}",
                    if v["on"].as_bool() == Some(true) {
                        "on"
                    } else {
                        "off"
                    }
                )
            });
            Ok(())
        }
        Cmd::Sources { action } => {
            let v = match action.as_deref() {
                None | Some("list") => cx.json_call("GET", "/api/sources", None)?,
                Some("scan") => cx.json_call("POST", "/api/sources/scan", Some(&json!({})))?,
                _ => return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": "use: cortex sources [scan]"}}))),
            };
            cx.out(&v, |v| {
                let rows: Vec<String> = v["sources"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|s| {
                                format!(
                                    "{}  {:<15} {:<19} {}  {}",
                                    s["id"].as_str().unwrap_or(""),
                                    s["kind"].as_str().unwrap_or(""),
                                    s["status"].as_str().unwrap_or(""),
                                    s["estimate"]["label"].as_str().unwrap_or("-"),
                                    s["path"].as_str().unwrap_or("")
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let live = if v["record_live"]["on"].as_bool() == Some(true) {
                    "on"
                } else {
                    "off"
                };
                if rows.is_empty() {
                    format!("No sources yet. Run `cortex sources scan`.\nrecord live {live}")
                } else {
                    format!("{}\nrecord live {live}", rows.join("\n"))
                }
            });
            Ok(())
        }
        Cmd::Exclude {
            action,
            rule,
            kind,
            value,
            past,
        } => {
            let text = rule.join(" ");
            match action.as_str() {
                "list" => {
                    let v = cx.json_call("GET", "/api/exclusions", None)?;
                    cx.out(&v, |v| {
                        let rows: Vec<String> = v["rules"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .map(|r| {
                                        format!(
                                            "{}  {:<9} {:<3} {:>6} hits  {}",
                                            r["id"].as_str().unwrap_or(""),
                                            r["action"].as_str().unwrap_or(""),
                                            if r["enabled"].as_bool() == Some(true) {
                                                "on"
                                            } else {
                                                "off"
                                            },
                                            r["hits"],
                                            r["rule"].as_str().unwrap_or("")
                                        )
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if rows.is_empty() {
                            "No exclusion rules.".into()
                        } else {
                            rows.join("\n")
                        }
                    });
                }
                "add" => {
                    let body = json!({
                        "rule": if text.is_empty() { None } else { Some(text) },
                        "type": kind, "value": value,
                        "existing": if past { "hide" } else { "leave" },
                    });
                    let v = cx.json_call("POST", "/api/exclusions", Some(&body))?;
                    cx.out(&v, |v| {
                        format!(
                            "{} added · {}",
                            v["rule"]["id"].as_str().unwrap_or(""),
                            v["preview"]["sentence"].as_str().unwrap_or("")
                        )
                    });
                }
                "remove" if !text.is_empty() => {
                    let v = cx.json_call(
                        "DELETE",
                        &format!("/api/exclusions/{}", url_encode(&text)),
                        None,
                    )?;
                    cx.out(&v, |v| {
                        format!(
                            "removed · {} entries back",
                            v["brought_back"]["restored"].as_u64().unwrap_or(0)
                                + v["brought_back"]["ai_restored"].as_u64().unwrap_or(0)
                        )
                    });
                }
                _ => {
                    return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
                    "message": "use: cortex exclude add \"<rule>\" | list | remove <id>"}})))
                }
            }
            Ok(())
        }
        Cmd::NotMine { id, undo } => {
            if undo {
                let v = cx.json_call(
                    "DELETE",
                    &format!("/api/not-mine/{}", url_encode(&id)),
                    None,
                )?;
                cx.out(&v, |v| {
                    format!("undone · {} entries back", v["restored_records"])
                });
            } else {
                let v = cx.json_call("POST", "/api/not-mine", Some(&json!({"id": id})))?;
                cx.out(&v, |v| {
                    format!(
                        "marked as not yours · {} entries hidden · ledger #{}",
                        v["records"], v["ledger_seq"]
                    )
                });
            }
            Ok(())
        }
        Cmd::Service { action } => {
            let r = match action.as_str() {
                "install" => service::install(&cx.home),
                "uninstall" => service::uninstall(),
                "start" | "stop" | "restart" => service::control(&action),
                "status" => {
                    let v = service::status();
                    cx.out(&v, |v| {
                        format!(
                            "{} · registered {} · pid {}",
                            v["label"].as_str().unwrap_or(""),
                            v["registered"],
                            v["pid"]
                        )
                    });
                    return Ok(());
                }
                _ => Err("use install, uninstall, start, stop, restart or status".into()),
            };
            match r {
                Ok(m) => {
                    cx.out(&json!({"ok": true, "message": m}), |v| {
                        v["message"].as_str().unwrap_or("").to_string()
                    });
                    Ok(())
                }
                Err(e) => Err(cx.fail(&json!({"error": {"code": "INTERNAL", "message": e}}))),
            }
        }
        Cmd::Doctor { fix } => ship_cli::doctor(&cx, fix),
        Cmd::AuditCliReads => match audit::run(&cx.home, &cortex_core::keys::KeySource::from_env()) {
            Ok(v) => {
                cx.out(&v, |v| serde_json::to_string_pretty(v).unwrap_or_default());
                Ok(())
            }
            Err(e) => Err(cx.fail(&json!({"error": {"code": "INTERNAL", "message": e}}))),
        },
        Cmd::Api { show_token } => {
            // spec 23 §3 rule 5: the app token lives only in the service's memory and goes only
            // to the signed app; the command line uses the socket
            let _ = show_token;
            let port = std::fs::read_to_string(cx.home.api_port()).unwrap_or_default();
            cx.out(
                &json!({"url": format!("http://127.0.0.1:{}", port.trim()), "token": null,
                        "note": "The API token lives only in the CORTEX app; the command line talks to the service over its socket."}),
                |v| {
                    format!(
                        "{}\n{}",
                        v["url"].as_str().unwrap_or(""),
                        v["note"].as_str().unwrap_or("")
                    )
                },
            );
            Ok(())
        }
        Cmd::Council {
            question,
            models,
            max_cost,
        } => {
            let mut input = json!({"question": question.join(" ")});
            if let Some(m) = models {
                input["models"] = json!(m.split(',').map(str::trim).collect::<Vec<_>>());
            }
            if let Some(c) = max_cost {
                input["max_cost_usd"] = json!(c);
            }
            cli::tool(&cx, "council", &input, "council")
        }
        Cmd::Swarm { session, live } => {
            let id = if live { "latest".to_string() } else { session.unwrap_or_else(|| "latest".into()) };
            cli::tool(&cx, "session_swarm", &json!({"session_id": id}), "swarm")
        }
        Cmd::Ops { session, live } => {
            let id = if live { "latest".to_string() } else { session.unwrap_or_else(|| "latest".into()) };
            let v = cx.json_call("GET", &format!("/api/p6b/ops/{}", url_encode(&id)), None)?;
            cx.out(&v, |v| {
                let m = &v["metrics"];
                let mut t = format!(
                    "{} · {} TOOL CALLS · {} TOKENS · STATUS {}",
                    v["agent"].as_str().unwrap_or("").to_uppercase(),
                    m["tool_calls"],
                    m["tokens"],
                    m["status"].as_str().unwrap_or("")
                );
                for r in v["roles"].as_array().into_iter().flatten() {
                    t.push_str(&format!("\n{} / {:<28} {}", r["n"].as_str().unwrap_or(""), r["title"].as_str().unwrap_or(""), r["calls"]));
                }
                t
            });
            Ok(())
        }
        Cmd::Builtin { action, model } => {
            match action.as_str() {
                "status" => {
                    let v = cx.json_call("GET", "/api/builtin", None)?;
                    cx.out(&v, |v| {
                        let mut t = format!(
                            "engine {} · model {}",
                            v["engine"].as_str().unwrap_or("?"),
                            v["model"].as_str().unwrap_or("none")
                        );
                        for l in v["quality_lines"].as_array().into_iter().flatten() {
                            t.push_str(&format!("\n{}", l.as_str().unwrap_or("")));
                        }
                        t
                    });
                }
                "bench" => {
                    let v = cx.json_call("POST", "/api/builtin/bench", Some(&json!({"model": model})))?;
                    cx.out(&v, |v| format!("benchmark queued: {}", v["job"].as_str().unwrap_or("")));
                }
                _ => {
                    return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
                        "message": "use: cortex builtin status | cortex builtin bench [model]"}})));
                }
            }
            Ok(())
        }
        Cmd::Promo {
            action,
            target,
            format,
        } => {
            if !matches!(action.as_str(), "list" | "render" | "check") {
                return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
                    "message": "use: cortex promo list | render <script.yaml> [--format 9x16|16x9|1x1] | check <video.mp4>"}})));
            }
            if action != "list" && target.is_none() {
                return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
                    "message": format!("cortex promo {action} needs a file")}})));
            }
            run_promo(&action, target.as_deref(), format.as_deref()).map_err(|m| {
                cx.fail(&json!({"error": {"code": "PROMO_FAILED", "message": m}}))
            })
        }
        Cmd::Demo {
            action,
            limit,
            motion,
            record,
        } => {
            const DEMOS: [&str; 18] = [
                "boot",
                "birth",
                "morph",
                "dimension",
                "click",
                "magnet",
                "search",
                "scrub",
                "panels",
                // phase 8 (D-065): the Lab views, the Scoreboard, the Session Spectrum, the CRT start
                "candidates",
                "tree",
                "scoreboard",
                "spectrum",
                "crt-boot",
                // phase 6 (13 §3, 14 §5): light dots, a Council running, the swarm's fly-in and scrub,
                // Agent Ops live
                "constellation",
                "pipeline",
                "swarm",
                "ops",
            ];
            if DEMOS.contains(&action.as_str()) {
                return run_demo(&action, motion.as_deref(), record.as_deref()).map_err(|m| {
                    cx.fail(&json!({"error": {"code": "DEMO_FAILED", "message": m}}))
                });
            }
            if action != "install" {
                return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
                    "message": format!("use: cortex demo install | cortex demo <{}>", DEMOS.join("|"))}})));
            }
            let v = cx.json_call("POST", "/api/demo/install", Some(&json!({"limit": limit})))?;
            cx.out(&v, |v| format!("{} demo entries sealed", v["new"]));
            Ok(())
        }
    }
    })();
    match r {
        Ok(()) => 0,
        Err(c) => c,
    }
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// `cortex mcp`: copy JSON-RPC lines between stdio and the service (07 §2.1, 20 §3.1). When the
/// socket is missing and this is the person's own record, the service is started once through
/// launchd and given 3 s (07 §1.5); a test or development home is never started this way.
fn mcp_bridge(sock: &std::path::Path, client: Option<String>, own_home: bool) -> u8 {
    if !cortex_sys::link::present(sock) && !own_home && std::env::var_os("CORTEX_HOME").is_none() {
        service::kickstart();
        for _ in 0..30 {
            if cortex_sys::link::present(sock) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let o = cortex_mcp::bridge::Options {
        client,
        peer_pid: cortex_sys::parent_pid(),
        retries: 3,
        retry_pause: Duration::from_secs(1),
    };
    let code = cortex_mcp::bridge::run(sock, &o, std::io::stdin(), std::io::stdout());
    if code == 0 {
        0
    } else {
        3
    }
}

/// `cortex [--home H] mcp [--client S] [--profile P]`, read without clap: parsing the whole command
/// line costs the bridge about a megabyte of stack (20 §3.1, ≤ 4 MB per bridge). `None`: not a
/// plain bridge call, clap decides.
fn bridge_args() -> Option<(Option<PathBuf>, Option<String>)> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut home = None;
    let mut client = None;
    let mut seen_mcp = false;
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "mcp" if !seen_mcp => seen_mcp = true,
            "--home" => home = Some(PathBuf::from(it.next()?)),
            "--client" if seen_mcp => client = Some(it.next()?),
            "--profile" if seen_mcp => {
                it.next()?;
            }
            _ => return None,
        }
    }
    seen_mcp.then_some((home, client))
}

fn main() -> ExitCode {
    if let Some((home_arg, client)) = bridge_args() {
        mem::restart_with_space_saving_allocator();
        return match cortex_core::paths::Home::resolve(home_arg.as_deref()) {
            Ok(home) => ExitCode::from(mcp_bridge(&home.socket(), client, home_arg.is_some())),
            Err(_) => ExitCode::from(3),
        };
    }
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            return ExitCode::from(if e.use_stderr() { 2 } else { 0 });
        }
    };
    if matches!(cli.cmd, Cmd::Daemon { .. } | Cmd::Mcp { .. }) {
        // 20 §3.2: the service and the bridges run with the allocator's space-saving mode
        // (docs/RAM.md)
        mem::restart_with_space_saving_allocator();
    }
    // the plugin process runs nothing of the CLI: it locks itself into its sandbox (02 §10.3)
    if matches!(cli.cmd, Cmd::PluginHost) {
        return ExitCode::from(u8::try_from(cortex_core::plugins::host::run()).unwrap_or(1));
    }
    // the stdio bridge leaves before `run`: its large frame alone would cost the bridge about a
    // megabyte of stack (20 §3.1, ≤ 4 MB per bridge)
    if let Cmd::Mcp { client, .. } = cli.cmd {
        return match cortex_core::paths::Home::resolve(cli.home.as_deref()) {
            Ok(home) => ExitCode::from(mcp_bridge(&home.socket(), client, cli.home.is_some())),
            Err(_) => ExitCode::from(3),
        };
    }
    ExitCode::from(run(cli))
}

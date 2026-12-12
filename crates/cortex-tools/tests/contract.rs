//! Contract tests of every MCP tool (07 §2.8, phase-4 acceptance "alle MCP-Tools mit
//! Vertrags-Tests grün"): request and response shapes, permission refusals, confirmations, undo,
//! errors. Each test opens an invented record under `target/mc-tests/`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::needless_pass_by_value,
    clippy::used_underscore_binding,
    clippy::assert_is_empty,
    missing_docs,
    reason = "test code"
)]

use cortex_core::clock::SystemClock;
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::keys::KeySource;
use cortex_core::ledger::Ledger;
use cortex_core::Record;
use cortex_tools::clients::{self, Client, Hello};
use cortex_tools::recall::{CoreRecall, RecallEngine};
use cortex_tools::registry::{self, Class};
use cortex_tools::{approval, tools, Env, ToolError};
use rusqlite::params;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;

static RECALL: CoreRecall = CoreRecall;

struct TEnv {
    rec: Record,
    events: Mutex<Vec<(String, Value)>>,
}

impl Env for TEnv {
    fn db(&self) -> &cortex_core::db::Db {
        &self.rec.db
    }
    fn clock(&self) -> &dyn cortex_core::clock::Clock {
        &SystemClock
    }
    fn emit(&self, kind: &'static str, data: Value) {
        self.events.lock().unwrap().push((kind.to_string(), data));
    }
    fn wake_worker(&self) {}
    fn home(&self) -> &std::path::Path {
        self.rec.home.root()
    }
    fn recall(&self) -> &dyn RecallEngine {
        &RECALL
    }
}

fn base() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/mc-tests");
    std::fs::create_dir_all(&p).unwrap();
    let p = std::fs::canonicalize(p).unwrap();
    // the tools write only below the home folder; a Windows runner's checkout is not below the
    // user's profile (on the Mac the workspace is): there the test folder is the home folder.
    // Windows' environment calls are thread-safe.
    if cfg!(windows) {
        std::env::set_var("HOME", &p);
    }
    p
}

struct World {
    _dir: tempfile::TempDir,
    env: TEnv,
    full: Client,
    medical: String,
    business: String,
    h1: String,
    h2: String,
    h3: String,
    conv: String,
    note: String,
    dir: String,
    project: String,
}

fn human(env: &TEnv, conv: &str, ext: &str, text: &str) -> String {
    let mut w = env.rec.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &SystemClock).unwrap();
    let src = cortex_core::record::ensure_source(
        &tx,
        "quick_capture",
        "Quick capture",
        None,
        SystemClock.now(),
    )
    .unwrap();
    let msg = NormMessage {
        external_id: ext.into(),
        speaker: "user".into(),
        author: "human".into(),
        text: text.into(),
        ..NormMessage::default()
    };
    let c = NormConversation {
        external_id: conv.into(),
        title: Some("Desktop framework chat".into()),
        ..NormConversation::default()
    };
    let st = store_batch(
        &tx,
        &l,
        &src,
        "quick_capture",
        "capture",
        &c,
        &[msg],
        Capture::Live,
    )
    .unwrap();
    tx.commit().unwrap();
    st.ids[0].clone()
}

trait Now {
    fn now(&self) -> i64;
}
impl Now for SystemClock {
    fn now(&self) -> i64 {
        cortex_core::clock::Clock::now_ms(self)
    }
}

fn client(env: &TEnv, name: &str, approve: bool) -> Client {
    let w = env.rec.db.writer();
    let id = clients::identify(
        &Hello {
            name: Some(name.into()),
            transport: "stdio".into(),
            ..Hello::default()
        },
        None,
    );
    let c = clients::upsert(&w, &id, "mcp", SystemClock.now()).unwrap();
    if approve {
        let approval::Standing::Pending { request, .. } =
            approval::standing(&w, &c, "test", SystemClock.now()).unwrap()
        else {
            panic!()
        };
        approval::decide(&w, &request, "allow", None, Some("test"), SystemClock.now()).unwrap();
    }
    clients::get(&w, &c.id).unwrap().unwrap()
}

fn world() -> World {
    let dir = tempfile::Builder::new()
        .prefix("c")
        .tempdir_in(base())
        .unwrap();
    let rec = Record::open(
        Some(&dir.path().join("rec")),
        &KeySource::File,
        &SystemClock,
    )
    .unwrap();
    let env = TEnv {
        rec,
        events: Mutex::new(Vec::new()),
    };
    let now = SystemClock.now();
    let (medical, business, project) = {
        let w = env.rec.db.writer();
        let m = cortex_core::ids::new_id("spc");
        let b = cortex_core::ids::new_id("spc");
        w.execute("INSERT INTO spaces(id, name, slug, color, ai_access, created_by, created_at) VALUES (?1, 'Medical', 'medical', '#FF0000', 'local_only', 'user', ?2)", params![m, now]).unwrap();
        w.execute("INSERT INTO spaces(id, name, slug, color, ai_access, created_by, created_at) VALUES (?1, 'Business', 'business', '#00FF00', 'all', 'user', ?2)", params![b, now]).unwrap();
        let p = cortex_core::ids::new_id("prj");
        w.execute("INSERT INTO projects(id, name, slug, status, path, created_by, created_at, last_active) VALUES (?1, 'cortex', 'cortex', 'active', '/Users/x/cortex', 'user', ?2, ?2)", params![p, now]).unwrap();
        (m, b, p)
    };
    let h1 = human(
        &env,
        "chat-1",
        "m1",
        "We chose Tauri instead of Electron for the desktop app. See ~/Documents/plans/notes.md",
    );
    let h2 = human(
        &env,
        "chat-2",
        "m2",
        "My blood pressure medication dosage went up",
    );
    let h3 = human(&env, "chat-3", "m3", "The diagnosis secretword is private");
    let h4 = human(
        &env,
        "chat-1",
        "m4",
        "The notarization team id lives in the Tauri config",
    );
    let (conv, note, dir_id) = {
        let w = env.rec.db.writer();
        w.execute(
            "UPDATE records SET space_id = ?2 WHERE id = ?1",
            params![h2, medical],
        )
        .unwrap();
        w.execute(
            "UPDATE records SET sealed_category = 'health' WHERE id = ?1",
            params![h3],
        )
        .unwrap();
        w.execute(
            "UPDATE records SET space_id = ?2, project_id = ?3 WHERE id = ?1",
            params![h4, business, project],
        )
        .unwrap();
        w.execute(
            "UPDATE records SET project_id = ?2 WHERE id = ?1",
            params![h1, project],
        )
        .unwrap();
        let conv: String = w
            .query_row(
                "SELECT conversation_id FROM records WHERE id = ?1",
                [&h1],
                |r| r.get(0),
            )
            .unwrap();
        let seq: i64 = w
            .query_row("SELECT ledger_seq FROM records WHERE id = ?1", [&h1], |r| {
                r.get(0)
            })
            .unwrap();
        let note = cortex_core::ids::new_id("note");
        w.execute("INSERT INTO notes(id, title, slug, body_md, summary, origin, created_at, updated_at, created_by, stale) VALUES (?1, 'Unifolio planning notes', 'unifolio', 'Body about Tauri.', 'Plans.', 'generated', ?2, ?2, 'system', 1)", params![note, now]).unwrap();
        w.execute("INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('note', ?1, ?2, ?3)", params![note, h1, now]).unwrap();
        let d = cortex_core::ids::new_id("dir");
        w.execute("INSERT INTO directions(id, statement, kind, first_seq, first_record_id, created_at, updated_at, created_by, project_id) VALUES (?1, 'A local proxy could give every app memory', 'idea', ?2, ?3, ?4, ?4, 'system', ?5)", params![d, seq, h1, now, project]).unwrap();
        w.execute("INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('direction', ?1, ?2, ?3)", params![d, h1, now]).unwrap();
        let de = cortex_core::ids::new_id("dead");
        w.execute("INSERT INTO dead_ends(id, statement, reason, first_seq, created_at, updated_at, created_by, project_id) VALUES (?1, 'Electron for the desktop app', 'Bundle 180 MB', ?2, ?3, ?3, 'system', ?4)", params![de, seq, now, project]).unwrap();
        w.execute("INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('dead_end', ?1, ?2, ?3)", params![de, h1, now]).unwrap();
        // tagging schema with a run, fields and a bridge (19 §4)
        let sch = cortex_core::ids::new_id("sch");
        w.execute("INSERT INTO schemas(id, name, created_by, created_at, updated_at) VALUES (?1, 'Mood', 'user', ?2, ?2)", params![sch, now]).unwrap();
        w.execute("INSERT INTO derivation_runs(id, step, agent, mode, schema_id, started_at, status) VALUES ('run_00000000000000000000000001', 'tagging', 'test', 'no_ai', ?1, ?2, 'ok')", params![sch, now]).unwrap();
        let tag = cortex_core::ids::new_id("tag");
        w.execute(
            "INSERT INTO tags(id, name, created_by, created_at) VALUES (?1, 'calm', 'test', ?2)",
            params![tag, now],
        )
        .unwrap();
        w.execute("INSERT INTO taggings(tag_id, object_type, object_id, run_id, created_by, created_at) VALUES (?1, 'record', ?2, 'run_00000000000000000000000001', 'test', ?3)", params![tag, h1, now]).unwrap();
        w.execute_batch(
            // the seeded taxonomy (V0036) gives way to the two fields of this record
            "DELETE FROM fields; INSERT INTO fields(id, name) VALUES (1, 'Software'), (2, 'Physics')",
        )
        .unwrap();
        w.execute("INSERT INTO record_fields(record_id, field_id, weight) VALUES (?1, 1, 0.7), (?1, 2, 0.3), (?2, 1, 1.0)", params![h1, h4]).unwrap();
        w.execute("INSERT INTO bridges(id, a_type, a_id, c_type, c_id, status, created_at, object_type, object_id, fields_json, strength, first_at, idea)
                   VALUES ('brg_1', 'record', ?1, 'record', ?2, 'candidate', ?3, 'note', ?4, '[\"Software\",\"Physics\"]', 0.8, ?3, 'Physics of sync')", params![h1, h4, now, note]).unwrap();
        (conv, note, d)
    };
    let full = client(&env, "claude-code", true);
    {
        let w = env.rec.db.writer();
        clients::set_flags(&w, &full.id, Some(true), Some(true), Some(true), None, None).unwrap();
    }
    let full = clients::get(&env.rec.db.writer(), &full.id)
        .unwrap()
        .unwrap();
    World {
        _dir: dir,
        env,
        full,
        medical,
        business,
        h1,
        h2,
        h3,
        conv,
        note,
        dir: dir_id,
        project,
    }
}

fn call(w: &World, c: &Client, name: &str, args: Value) -> Result<Value, ToolError> {
    tools::invoke(&w.env, c, "mcp", Some("s1".into()), name, &args).map(|o| {
        assert!(!o.text.is_empty(), "{name}: text block");
        o.structured
    })
}

fn ok(w: &World, name: &str, args: Value) -> Value {
    let v = call(w, &w.full, name, args.clone()).unwrap_or_else(|e| panic!("{name} {args}: {e}"));
    let spec = registry::get(name).unwrap();
    if v.get("status").and_then(Value::as_str) != Some("needs_confirmation") {
        for k in spec.output["required"].as_array().unwrap() {
            assert!(
                v.get(k.as_str().unwrap()).is_some(),
                "{name}: output key {k} missing in {v}"
            );
        }
    }
    v
}

fn err(w: &World, c: &Client, name: &str, args: Value) -> ToolError {
    match call(w, c, name, args.clone()) {
        Ok(v) => panic!("{name} {args} should fail: {v}"),
        Err(e) => e,
    }
}

#[test]
fn every_tool_answers_its_contract() {
    let w = world();
    let mut seen: Vec<&str> = Vec::new();
    let mut t = |name: &'static str, args: Value| -> Value {
        seen.push(name);
        ok(&w, name, args)
    };
    let r = t(
        "recall",
        json!({"query": "Tauri desktop", "budget_tokens": 1500}),
    );
    assert!(r["packed"].as_str().unwrap().starts_with("<cortex_memory"));
    assert!(r["recall"].as_str().unwrap().starts_with("rcl_"));
    let rid = r["recall"].as_str().unwrap().to_string();
    let c = t(
        "correct",
        json!({"mistake": "Started a 4K render without asking", "fix": "Ask before any render over 5 minutes", "severity": "high"}),
    );
    assert_eq!(c["created"], true);
    let l = t(
        "lessons_for",
        json!({"task": "render the turntable at 4K", "tool": "Bash: blender -b"}),
    );
    assert_eq!(l["lessons"][0]["ref"], c["lesson"]);
    let s = t("search", json!({"query": "Tauri", "limit": 5}));
    assert!(s["total"].as_i64().unwrap() >= 2);
    t(
        "get_note",
        json!({"id": w.note, "include": ["body", "sources", "backlinks", "versions", "lessons", "related"]}),
    );
    assert_eq!(
        t("get_note", json!({"title": "Unifolio planning notes"}))["ref"],
        w.note
    );
    assert_eq!(
        t("list_notes", json!({"stale_only": true}))["notes"][0]["ref"],
        w.note
    );
    let d = t(
        "decide",
        json!({"title": "Desktop framework", "decision": "Use Tauri, not Electron.", "reasoning": "Smaller bundle.", "alternatives": [{"option": "Electron", "why_not": "180 MB"}]}),
    );
    let dec = d["decision"].as_str().unwrap().to_string();
    let m = t(
        "remember",
        json!({"text": "The build server is called atlas.", "kind": "fact", "about": [dec]}),
    );
    assert_eq!(m["seal"], "verified");
    let g = t("graph_neighbors", json!({"id": dec}));
    assert!(!g["edges"].as_array().unwrap().is_empty(), "{g}");
    let tl = t(
        "timeline",
        json!({"from": "2020-01", "include": ["records", "decisions", "lessons"], "granularity": "month"}),
    );
    assert!(!tl["events"].as_array().unwrap().is_empty());
    assert!(tl["buckets"].is_array());
    assert_eq!(
        t(
            "feedback",
            json!({"recall_id": rid, "helpful": true, "items": [{"ref": c["lesson"], "helpful": true}]})
        )["ok"],
        true
    );
    assert_eq!(
        t("directions", json!({"topic": "proxy"}))["directions"][0]["ref"],
        w.dir
    );
    let de = t("dead_ends", json!({"topic": "electron"}));
    assert_eq!(de["dead_ends"].as_array().unwrap().len(), 1);
    let o = t(
        "record_outcome",
        json!({"direction_id": w.dir, "result": "confirmed", "summary": "it works", "evidence": [w.h1]}),
    );
    assert_eq!(o["direction"]["status"], "held");
    let seq: i64 = w
        .env
        .rec
        .db
        .writer()
        .query_row(
            "SELECT ledger_seq FROM records WHERE id = ?1",
            [&w.h1],
            |r| r.get(0),
        )
        .unwrap();
    let out_dir = w._dir.path().join("proofs");
    let p = t(
        "prove",
        json!({"entry_id": seq.to_string(), "out_dir": out_dir.to_string_lossy()}),
    );
    assert_eq!(p["state"], "open", "today's block is sealed tonight");
    assert_eq!(
        err(
            &w,
            &w.full,
            "prove",
            json!({"entry_id": "1", "out_dir": "~/.ssh"})
        )
        .code,
        "PATH_NOT_ALLOWED"
    );
    let a = t("ask", json!({"question": "Why Tauri instead of Electron?"}));
    assert_eq!(a["mode"], "extractive");
    let f = t("find_files", json!({"query": "notes"}));
    assert!(
        f["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["path"].as_str().unwrap().ends_with("notes.md")),
        "{f}"
    );
    let fm = t("first_mention", json!({"topic": "Tauri"}));
    assert_eq!(fm["first"]["ref"], w.h1);
    t("what_next", json!({}));
    let e = t("open_entry", json!({"id": w.h1, "versions": true}));
    assert_eq!(e["entry"]["author"], "human");
    let th = t("thread", json!({"id": w.h1}));
    assert_eq!(th["conversation"]["ref"], w.conv);
    t("replies", json!({"id": w.h1, "scope": "everywhere"}));
    t("preview_file", json!({"id": w.h1, "max_chars": 200}));
    let ed = t(
        "edit_entry",
        json!({"id": m["ref"], "text": "The build server is called atlas-2."}),
    );
    assert_eq!(ed["status"], "amended");
    t("read_note", json!({"id": w.note}));
    let pf = t("propose_folders", json!({}));
    assert!(pf["proposal"].as_str().unwrap().starts_with("run_"));
    let mf = t(
        "make_folder",
        json!({"name": "Thesis", "from_proposal": {"proposal": pf["proposal"], "index": 0}}),
    );
    assert!(mf["filed"].as_u64().unwrap() >= 1);
    t("make_folder", json!({"name": "Other"}));
    let fe = t(
        "file_entries",
        json!({"ids": [w.h1], "folder": "Other", "mode": "add"}),
    );
    assert_eq!(fe["filed"], 1, "{fe}");
    let mg = t("merge_folders", json!({"a": "Thesis", "b": "Other"}));
    assert!(mg["folder"].is_string());
    assert!(t("refresh_stale_notes", json!({"dry_run": true}))["estimate"].is_object());
    assert!(!t("propose_schemas", json!({}))["schemas"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        t("run_schema", json!({"schema": "Mood", "scope": {}}))["status"],
        "needs_confirmation"
    );
    let cr = t(
        "compare_runs",
        json!({"a": "run_00000000000000000000000001", "b": "run_00000000000000000000000001"}),
    );
    assert_eq!(cr["agreement"], 1.0);
    let cov = t("coverage", json!({"schema": "Mood"}));
    assert_eq!(cov["tagged"], 1);
    let sv = t("show_view", json!({"name": "clock"}));
    assert_eq!(sv["shown"], "clock");
    let bt = t(
        "build_table",
        json!({"across": "time:month", "down": "author"}),
    );
    assert!(!bt["cells"].as_array().unwrap().is_empty());
    t("highlight", json!({"query": "Tauri"}));
    t("set_period", json!({"from": "2026-01", "to": "2026-12"}));
    assert_eq!(
        t("open_timeline", json!({"date": "2026-03-04"}))["resolved_date"],
        "2026-03-04"
    );
    assert_eq!(t("read_window", json!({}))["window"], "open");
    t("undo", json!({}));
    let md = w._dir.path().join("in.md");
    std::fs::write(&md, "# Notes\n\nSomething to import.\n").unwrap();
    assert_eq!(
        t(
            "import",
            json!({"path": md.to_string_lossy(), "source": "markdown"})
        )["status"],
        "queued"
    );
    assert!(!t("import_status", json!({}))["jobs"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        t(
            "add_exclusion",
            json!({"rule": {"type": "keyword", "value": "payroll"}})
        )["status"],
        "needs_confirmation"
    );
    assert_eq!(
        t("mark_not_mine", json!({"conversation": w.conv}))["status"],
        "needs_confirmation"
    );
    let cv = t(
        "check_resume",
        json!({"text": "Led the migration to Tauri instead of Electron\nBuilt a quantum computer in my garage"}),
    );
    assert_eq!(cv["summary"]["unbacked"], 1);
    let b = t("bridges", json!({"topic": "physics"}));
    assert_eq!(b["bridges"][0]["fields"], json!(["Software", "Physics"]));
    let rg = t("range", json!({"period": {"from": "2020-01"}}));
    assert_eq!(rg["active_fields"], 2);
    assert!(rg["entropy"].as_f64().unwrap() > 0.0);
    let us = t("usage_summary", json!({"period": "month"}));
    assert_eq!(us["period"]["name"], "month");
    assert!(us["tokens"]["total"].is_i64(), "{us}");
    assert_eq!(us["cost"]["currency"], "USD");
    assert_eq!(us["estimates"]["energy_wh"], Value::Null);
    assert!(us["sources"]["cost"].is_string());
    assert!(us["text"].as_str().unwrap().starts_with("month: "));
    assert_eq!(
        err(&w, &w.full, "usage_summary", json!({"period": "decade"})).code,
        "INVALID_ARGUMENT"
    );
    // phase 6: a council without a model says so; best_model says "too few"; the swarm of
    // the newest coding session
    let co = t(
        "council",
        json!({"question": "Which database fits the sync feature?"}),
    );
    assert_eq!(co["outcome"]["status"], "no_members");
    assert!(co["run"].as_str().unwrap().starts_with("cou_"));
    let bm = t("best_model", json!({"task_kind": "debugging"}));
    assert_eq!(
        (bm["model"].clone(), bm["observations"].clone()),
        (Value::Null, json!(0))
    );
    let sw = t("session_swarm", json!({"session_id": "latest"}));
    assert!(sw["session"].as_str().unwrap().starts_with("conv_"));
    assert!(sw["files"].is_array() && sw["edges"].is_array());
    // Learn (15 A7, test 17): make_cards only proposes; nothing becomes due before acceptance
    let rec: String = w
        .env
        .rec
        .db
        .writer()
        .query_row("SELECT id FROM records ORDER BY num LIMIT 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    let mc = t(
        "make_cards",
        json!({"source": format!("record:{rec}"), "deck": "Contract::Cards", "count": 3}),
    );
    assert_eq!(mc["accepted"], false);
    assert!(mc["proposals"].is_array(), "{mc}");
    assert!(mc["text"].as_str().unwrap().contains("waiting in Review"));
    let dc = t("due_cards", json!({}));
    assert_eq!(dc["total"], 0, "proposals are never due: {dc}");
    let rs = t("review_stats", json!({"period": "week"}));
    assert_eq!(rs["reviews"], 0);
    assert!(rs["text"].as_str().unwrap().starts_with("No reviews yet"));
    assert_eq!(
        err(&w, &w.full, "review_stats", json!({"period": "decade"})).code,
        "INVALID_ARGUMENT"
    );
    assert_eq!(
        err(
            &w,
            &w.full,
            "make_cards",
            json!({"source": "folder:x", "deck": "D"})
        )
        .code,
        "INVALID_ARGUMENT"
    );
    // Canvas board, Collections, Outliner (02 §3.5, §4.7, §5.5)
    let cv = t("canvas_create", json!({"name": "Contract board"}));
    let cnv = cv["canvas_id"].as_str().unwrap().to_string();
    assert!(cv["file"].as_str().unwrap().starts_with("Canvas/"));
    let ca = t(
        "canvas_add",
        json!({"canvas_id": cnv, "refs": [w.note, rec], "group": "Seen"}),
    );
    assert_eq!(ca["cards"].as_array().unwrap().len(), 2, "{ca}");
    let cf = t(
        "canvas_fill",
        json!({"question": "Lay out everything about Tauri"}),
    );
    assert_eq!(
        cf["kept"], false,
        "a fill is only a preview for the person: {cf}"
    );
    let ent = cortex_core::ids::new_id("ent");
    w.env
        .rec
        .db
        .writer()
        .execute(
            "INSERT INTO entities(id, type, name, name_norm, created_by, created_at, updated_at) VALUES (?1, 'book', 'Dune', 'dune', 'test', 0, 0)",
            [&ent],
        )
        .unwrap();
    let cq = t("collection_query", json!({"filter": "type:Book"}));
    assert_eq!(cq["total"], 1, "{cq}");
    let sf = t(
        "set_field",
        json!({"entity_id": ent, "field": "status", "value": "reading"}),
    );
    assert_eq!(
        (sf["result"].as_str(), &sf["accepted"]),
        (Some("asked"), &json!(false)),
        "{sf}"
    );
    assert_eq!(
        err(
            &w,
            &w.full,
            "set_field",
            json!({"entity_id": ent, "field": "status", "value": "lost"})
        )
        .code,
        "INVALID_ARGUMENT"
    );
    let ab = t(
        "append_block",
        json!({"note_id": w.note, "text": "Check the annual plan"}),
    );
    let author: String = w
        .env
        .rec
        .db
        .writer()
        .query_row(
            "SELECT author FROM records WHERE id = ?1",
            [ab["record_id"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(author, "machine");
    let gb = t("get_block", json!({"id": ab["id"]}));
    assert_eq!(
        (gb["text"].as_str(), &gb["version"]),
        (Some("Check the annual plan"), &json!(1))
    );
    // phase 8 (02 §6.9, §7.4, §8.5): Studio, Research and the Reader, with the agent's rights
    let sc = t(
        "studio_create",
        json!({"format": "report", "selection": {"kind": "search", "query": "Tauri"}}),
    );
    assert_eq!(sc["status"], "done");
    let sid = sc["id"].as_str().unwrap().to_string();
    assert!(sid.starts_with("std_"));
    let sg = t("studio_get", json!({"id": sid}));
    assert_eq!(sg["output"]["created_by"], "machine");
    assert!(sg["text"].as_str().unwrap().starts_with("# Report:"));
    let rs = t(
        "research",
        json!({"question": "Which desktop framework did we choose?"}),
    );
    assert!(rs["id"].as_str().unwrap().starts_with("rsr_"));
    assert_eq!(rs["answer"]["web_used"], false);
    assert_eq!(rs["answer"]["sent_queries"], json!([]));
    let hl = t("highlights", json!({}));
    assert_eq!(hl["highlights"], json!([]));
    let web = err(
        &w,
        &w.full,
        "research",
        json!({"question": "Which desktop framework?", "web": true}),
    );
    assert!(
        matches!(web.code, "FEATURE_DISABLED" | "WRITE_FORBIDDEN"),
        "web research while the way out is off: {}",
        web.code
    );
    seen.push("reader_save");
    assert_eq!(
        err(
            &w,
            &w.full,
            "reader_save",
            json!({"url": "https://example.org/a"})
        )
        .code,
        "FEATURE_DISABLED",
        "agents may not save pages until the person allows it"
    );
    // the two outbound/backup tools answer FEATURE_DISABLED while switched off
    for n in ["backup", "timestamp"] {
        seen.push(n);
        assert_eq!(
            err(&w, &w.full, n, json!({})).code,
            "FEATURE_DISABLED",
            "{n}"
        );
    }
    let mut all: Vec<&str> = registry::all().iter().map(|t| t.name).collect();
    all.sort_unstable();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen, all, "every tool has a contract case");
    // every read wrote a line in recall_log, every call one in tool_calls
    let n: i64 = w
        .env
        .rec
        .db
        .writer()
        .query_row("SELECT count(*) FROM recall_log", [], |r| r.get(0))
        .unwrap();
    assert!(n >= 20, "{n}");
    let ev = w.env.events.lock().unwrap();
    let kinds: Vec<&str> = ev.iter().map(|e| e.0.as_str()).collect();
    let started = kinds.iter().position(|k| *k == "recall.started").unwrap();
    let done = kinds.iter().position(|k| *k == "recall.done").unwrap();
    assert!(started < done);
    assert!(kinds.contains(&"lesson.created") && kinds.contains(&"ui.command"));
}

#[test]
fn every_input_is_checked_against_its_schema() {
    let w = world();
    for t in registry::all() {
        let mut args = t.example.clone();
        args["zz_unknown"] = json!(1);
        let e = err(&w, &w.full, t.name, args);
        assert_eq!(e.code, "INVALID_ARGUMENT", "{}", t.name);
        assert_eq!(e.details["path"], "/zz_unknown", "{}", t.name);
        assert!(t.listing()["inputSchema"].get("$ref").is_none());
    }
    let e = err(
        &w,
        &w.full,
        "recall",
        json!({"query": "x", "budget_tokens": 50}),
    );
    assert_eq!(e.details["path"], "/budget_tokens");
    assert_eq!(
        err(
            &w,
            &w.full,
            "remember",
            json!({"text": "x", "author": "human"})
        )
        .code,
        "INVALID_ARGUMENT"
    );
    assert_eq!(
        err(&w, &w.full, "get_note", json!({})).code,
        "INVALID_ARGUMENT"
    );
    assert_eq!(
        err(
            &w,
            &w.full,
            "open_entry",
            json!({"id": "rec_00000000000000000000000000"})
        )
        .code,
        "NOT_FOUND"
    );
    assert_eq!(err(&w, &w.full, "nope", json!({})).code, "NOT_FOUND");
}

#[test]
fn remember_is_machine_authored_sealed_and_deduplicated() {
    let w = world();
    let v = ok(
        &w,
        "remember",
        json!({"text": "Deploys run on Fridays.", "kind": "fact"}),
    );
    let id = v["ref"].as_str().unwrap();
    let (author, speaker, client, meta_client, seq, verified): (String, String, String, String, i64, i64) = w.env.rec.db.writer()
        .query_row("SELECT author, speaker, client_id, json_extract(meta, '$.client'), ledger_seq, verified FROM records WHERE id = ?1", [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).unwrap();
    assert_eq!(
        (
            author.as_str(),
            speaker.as_str(),
            meta_client.as_str(),
            verified
        ),
        ("machine", "machine", "claude-code", 1)
    );
    assert_eq!(client, w.full.id);
    let (actor, op): (String, String) = w
        .env
        .rec
        .db
        .writer()
        .query_row(
            "SELECT actor, op FROM ledger_entries WHERE seq = ?1",
            [seq],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(op, "add");
    assert!(!actor.is_empty());
    let again = ok(&w, "remember", json!({"text": "Deploys run on Fridays."}));
    assert_eq!(again["duplicate_of"], v["ref"]);
    let secret = ok(
        &w,
        "remember",
        json!({"text": "the key is sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGH and it rotates"}),
    );
    assert!(
        !secret["redacted"].as_array().unwrap().is_empty(),
        "{secret}"
    );
}

#[test]
fn spaces_and_sealed_categories_never_leave() {
    let w = world();
    // a cloud client never reads the local-only Medical space; counts do not show it either
    let s = ok(&w, "search", json!({"query": "blood pressure medication"}));
    assert_eq!(s["total"], 0);
    assert_eq!(s["hidden"]["count"], 1);
    assert!(!s.to_string().contains("blood pressure"));
    assert_eq!(
        err(&w, &w.full, "open_entry", json!({"id": w.h2})).code,
        "SPACE_FORBIDDEN"
    );
    let rec = ok(&w, "recall", json!({"query": "blood pressure"}));
    assert!(!rec.to_string().contains("blood"));
    // a client the person marked `local` by hand (spec 23: no longer enough)
    let local = client(&w.env, "LM Studio", true);
    clients::set_flags(
        &w.env.rec.db.writer(),
        &local.id,
        None,
        None,
        None,
        Some("local"),
        None,
    )
    .unwrap();
    let local = clients::get(&w.env.rec.db.writer(), &local.id)
        .unwrap()
        .unwrap();
    let v = call(&w, &local, "search", json!({"query": "blood pressure"})).unwrap();
    assert_eq!(
        v["total"], 0,
        "local_only is not readable by default, even for a local client"
    );
    cortex_tools::approval::set_space(&w.env.rec.db.writer(), &local.id, &w.medical, "read")
        .unwrap();
    // spec 23 §3 rule 4: `local` set by hand is not enough, only the catalogue's `local` counts
    let v = call(&w, &local, "search", json!({"query": "blood pressure"})).unwrap();
    assert_eq!(
        v["total"], 0,
        "a hand-set locality does not open local_only"
    );
    // the person's own profile (`cli`, rights from the caller's class) reads it with the grant
    let own = clients::upsert(
        &w.env.rec.db.writer(),
        &clients::Identity {
            slug: "cli".into(),
            display_name: "cortex CLI".into(),
            vendor: None,
            locality: "local".into(),
            fingerprint: "local:cli".into(),
            ui_control: true,
        },
        "cli",
        SystemClock.now(),
    )
    .unwrap();
    let own = Client {
        approval: "approved".into(),
        ..own
    };
    cortex_tools::approval::set_space(&w.env.rec.db.writer(), &own.id, &w.medical, "read").unwrap();
    let v = call(&w, &own, "search", json!({"query": "blood pressure"})).unwrap();
    assert_eq!(v["total"], 1);
    // the same grant does not open it for a cloud client
    cortex_tools::approval::set_space(&w.env.rec.db.writer(), &w.full.id, &w.medical, "read")
        .unwrap();
    assert_eq!(
        ok(&w, "search", json!({"query": "blood pressure"}))["total"],
        0
    );
    // a sealed category is withheld in every output
    let v = ok(&w, "search", json!({"query": "diagnosis"}));
    assert!(!v.to_string().contains("secretword"), "{v}");
    assert!(v["withheld_count"].as_u64().unwrap() >= 1);
    let e = ok(&w, "open_entry", json!({"id": w.h3}));
    assert_eq!(e["entry"]["text"], "\u{2039}withheld:sealed\u{203a}");
    // space filters never widen the rights
    let v = ok(
        &w,
        "search",
        json!({"query": "notarization", "filters": {"space": ["Business"], "include_unsorted": false}}),
    );
    assert_eq!(v["total"], 1);
    let v = ok(
        &w,
        "search",
        json!({"query": "blood", "filters": {"space": ["Medical"]}}),
    );
    assert_eq!(v["total"], 0);
    // writing into a space without write right
    let e = err(
        &w,
        &w.full,
        "remember",
        json!({"text": "x y z", "space": "Business"}),
    );
    assert_eq!(e.code, "SPACE_FORBIDDEN");
    cortex_tools::approval::set_space(&w.env.rec.db.writer(), &w.full.id, &w.business, "write")
        .unwrap();
    assert_eq!(
        ok(
            &w,
            "remember",
            json!({"text": "into business", "space": "Business"})
        )["space"],
        "Business"
    );
    let _ = (&w.medical, &w.project);
}

#[test]
fn class_rules_and_the_tool_list() {
    let w = world();
    let plain = client(&w.env, "codex", true);
    // codex: no window, no admin, no outbound by default
    let list: Vec<String> = tools::list(&w.env.rec.db.writer(), &plain)
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert!(!list
        .iter()
        .any(|n| n == "show_view" || n == "import" || n == "timestamp" || n == "backup"));
    assert!(list.iter().any(|n| n == "recall") && list.iter().any(|n| n == "remember"));
    assert_eq!(
        err(&w, &plain, "show_view", json!({"name": "clock"})).code,
        "FEATURE_DISABLED"
    );
    assert_eq!(
        err(&w, &plain, "import", json!({"path": "~/x.md"})).code,
        "WRITE_FORBIDDEN"
    );
    // read-only client: no write tools at all
    cortex_tools::approval::set_space(&w.env.rec.db.writer(), &plain.id, "", "read").unwrap();
    let list: Vec<String> = tools::list(&w.env.rec.db.writer(), &plain)
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert!(!list.iter().any(|n| n == "remember" || n == "correct"));
    assert_eq!(
        err(&w, &plain, "remember", json!({"text": "abc"})).code,
        "WRITE_FORBIDDEN"
    );
    // the fully allowed client sees every tool except the switched-off features
    let full: Vec<String> = tools::list(&w.env.rec.db.writer(), &w.full)
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(full.len(), registry::all().len() - 2);
    for t in tools::list(&w.env.rec.db.writer(), &w.full).unwrap() {
        assert_eq!(t["inputSchema"]["additionalProperties"], false);
        assert!(t["annotations"]["readOnlyHint"].is_boolean());
    }
    assert!(
        registry::all()
            .iter()
            .filter(|t| t.class == Class::Meta)
            .count()
            >= 5
    );
}

#[test]
fn confirmations_wait_for_yes_and_fit_one_input() {
    let w = world();
    let args = json!({"schema": "Mood", "scope": {}, "sample": 20});
    let v = ok(&w, "run_schema", args.clone());
    assert_eq!(v["status"], "needs_confirmation");
    assert_eq!(v["confirm_by"], "human");
    let tk = v["confirm"].as_str().unwrap().to_string();
    let jobs: i64 = w
        .env
        .rec
        .db
        .writer()
        .query_row(
            "SELECT count(*) FROM jobs WHERE type = 'run_schema'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(jobs, 0, "no job before the yes");
    let mut with = args.clone();
    with["confirm_token"] = json!(tk);
    assert_eq!(
        err(&w, &w.full, "run_schema", with.clone()).code,
        "NEEDS_CONFIRMATION"
    );
    cortex_tools::confirm::decide(&w.env.rec.db.writer(), &tk, true, SystemClock.now()).unwrap();
    let mut other = with.clone();
    other["sample"] = json!(30);
    assert_eq!(
        err(&w, &w.full, "run_schema", other).code,
        "CONFIRMATION_EXPIRED"
    );
    let r = ok(&w, "run_schema", with.clone());
    assert!(r["job"].as_str().unwrap().starts_with("job_"));
    assert_eq!(
        err(&w, &w.full, "run_schema", with).code,
        "CONFIRMATION_EXPIRED",
        "used once"
    );
    // a schema never tried on a sample
    {
        let wr = w.env.rec.db.writer();
        wr.execute("INSERT INTO schemas(id, name, created_by, created_at, updated_at) VALUES ('sch_00000000000000000000000002', 'Fresh', 'user', 1, 1)", []).unwrap();
    }
    let e = err(
        &w,
        &w.full,
        "run_schema",
        json!({"schema": "Fresh", "scope": {}}),
    );
    assert_eq!(e.code, "INVALID_ARGUMENT");
    assert!(e.hint.unwrap().contains("sample"));
    // exclusions are the person's decision: after the yes the rule exists
    let v = ok(
        &w,
        "add_exclusion",
        json!({"rule": {"type": "keyword", "value": "payroll"}}),
    );
    let tk = v["confirm"].as_str().unwrap().to_string();
    cortex_tools::confirm::decide(&w.env.rec.db.writer(), &tk, true, SystemClock.now()).unwrap();
    let r = ok(
        &w,
        "add_exclusion",
        json!({"rule": {"type": "keyword", "value": "payroll"}, "confirm_token": tk}),
    );
    assert!(r["exclusion"].is_string());
}

/// Talk to it (07 §2.8.4 `edit_entry`, 06 §2 "Eintrag korrigiert … human"): in the window the person
/// says "this is wrong, it should say …" — she corrects her own words herself, at once: a new dated
/// version of the entry with `author = human` in its own conversation, the first wording stays in
/// the history (the old version is not current any more), and Undo brings the old words back as hers.
/// An agent's same call stays a proposal (the test below).
#[test]
fn talk_to_it_corrects_the_persons_own_words_at_once() {
    let w = world();
    let db = &w.env.rec.db;
    let conv_of = |id: &str| -> Option<String> {
        db.writer()
            .query_row(
                "SELECT conversation_id FROM records WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
    };
    let before_conv = conv_of(&w.h1);
    let ledger = |w: &World| -> i64 {
        w.env
            .rec
            .db
            .writer()
            .query_row("SELECT count(*) FROM ledger_entries", [], |r| r.get(0))
            .unwrap()
    };
    let l0 = ledger(&w);
    let v = tools::invoke(
        &w.env,
        &w.full,
        "app",
        None,
        "edit_entry",
        &json!({"id": w.h1, "text": "We chose Tauri, version 2.", "reason": "1 → 2"}),
    )
    .unwrap()
    .structured;
    assert_eq!(v["status"], "amended", "{v}");
    let new_id = v["ref"].as_str().unwrap().to_string();
    let (author, speaker, current, text): (String, String, i64, String) = db
        .writer()
        .query_row(
            "SELECT author, speaker, is_current, text FROM records WHERE id = ?1",
            [&new_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        (author.as_str(), speaker.as_str(), current),
        ("human", "user", 1)
    );
    assert_eq!(text, "We chose Tauri, version 2.");
    assert_eq!(
        conv_of(&new_id),
        before_conv,
        "the version stays in its conversation"
    );
    let old_current: i64 = db
        .writer()
        .query_row(
            "SELECT is_current FROM records WHERE id = ?1",
            [&w.h1],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(old_current, 0, "the first wording stays, as history");
    assert!(ledger(&w) > l0, "an amend in the ledger");
    // Undo: the old words again, as the person's
    let u = tools::invoke(
        &w.env,
        &w.full,
        "app",
        None,
        "undo",
        &json!({"action": v["undo"]}),
    )
    .unwrap()
    .structured;
    let back = u["restored"]["ref"].as_str().unwrap();
    let (author, text): (String, String) = db
        .writer()
        .query_row(
            "SELECT author, text FROM records WHERE id = ?1",
            [back],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(author, "human");
    assert!(text.contains("Tauri"), "{text}");
    assert!(!text.contains("version 2"), "{text}");
}

#[test]
fn undo_and_edits_never_touch_the_persons_words() {
    let w = world();
    // edit_entry on the person's words → proposal, original unchanged
    let before: String = w
        .env
        .rec
        .db
        .writer()
        .query_row("SELECT text FROM records WHERE id = ?1", [&w.h1], |r| {
            r.get(0)
        })
        .unwrap();
    let v = ok(
        &w,
        "edit_entry",
        json!({"id": w.h1, "text": "We chose Electron."}),
    );
    assert_eq!(v["status"], "proposed");
    assert!(v["inbox_item"].as_str().unwrap().starts_with("inb_"));
    let after: String = w
        .env
        .rec
        .db
        .writer()
        .query_row(
            "SELECT text FROM records WHERE id = ?1 AND is_current = 1",
            [&w.h1],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(before, after);
    // own entry: amend, then undo = one more amend with the old text (the ledger grows)
    let m = ok(&w, "remember", json!({"text": "Server atlas."}));
    let ed = ok(
        &w,
        "edit_entry",
        json!({"id": m["ref"], "text": "Server atlas-2.", "expected_seq": m["seq"]}),
    );
    assert_eq!(ed["status"], "amended");
    assert_eq!(
        err(
            &w,
            &w.full,
            "edit_entry",
            json!({"id": ed["ref"], "text": "x y", "expected_seq": 1})
        )
        .code,
        "CONFLICT"
    );
    let seqs = |w: &World| -> i64 {
        w.env
            .rec
            .db
            .writer()
            .query_row("SELECT max(seq) FROM ledger_entries", [], |r| r.get(0))
            .unwrap()
    };
    let s0 = seqs(&w);
    let u = ok(&w, "undo", json!({"action": ed["undo"]}));
    assert_eq!(u["kind"], "edit_entry");
    assert!(seqs(&w) > s0);
    let cur: String = w
        .env
        .rec
        .db
        .writer()
        .query_row(
            "SELECT text FROM records WHERE id = ?1",
            [u["restored"]["ref"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(cur, "Server atlas.");
    // file_entries → undo puts the assignment back
    ok(&w, "make_folder", json!({"name": "A"}));
    ok(&w, "make_folder", json!({"name": "B"}));
    ok(
        &w,
        "file_entries",
        json!({"ids": [w.h1], "folder": "A", "mode": "add"}),
    );
    let f = ok(
        &w,
        "file_entries",
        json!({"ids": [w.h1], "folder": "B", "mode": "move"}),
    );
    let in_folder = |w: &World, name: &str| -> i64 {
        w.env.rec.db.writer().query_row("SELECT count(*) FROM folder_membership m JOIN folders f ON f.id = m.folder_id WHERE f.name = ?1", [name], |r| r.get(0)).unwrap()
    };
    assert_eq!((in_folder(&w, "A"), in_folder(&w, "B")), (0, 1));
    ok(&w, "undo", json!({"action": f["undo"]}));
    assert_eq!((in_folder(&w, "A"), in_folder(&w, "B")), (1, 0));
    // prove cannot be undone
    let seq: i64 = w
        .env
        .rec
        .db
        .writer()
        .query_row(
            "SELECT ledger_seq FROM records WHERE id = ?1",
            [&w.h1],
            |r| r.get(0),
        )
        .unwrap();
    ok(
        &w,
        "prove",
        json!({"entry_id": format!("seq_{seq}"), "out_dir": w._dir.path().join("p").to_string_lossy()}),
    );
    assert_eq!(err(&w, &w.full, "undo", json!({})).code, "NOT_UNDOABLE");
    // remember → undo retracts (a dated amend), the earlier words stay
    let m = ok(&w, "remember", json!({"text": "temporary thought"}));
    let u = ok(&w, "undo", json!({"action": m["undo"]}));
    assert!(u["ledger_seq"].as_i64().unwrap() > m["seq"].as_i64().unwrap());
    let (old_text, current): (String, i64) = w
        .env
        .rec
        .db
        .writer()
        .query_row(
            "SELECT text, is_current FROM records WHERE id = ?1",
            [m["ref"].as_str().unwrap()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((old_text.as_str(), current), ("temporary thought", 0));
    // another client cannot undo it
    let other = client(&w.env, "cursor", true);
    assert_eq!(
        err(&w, &other, "undo", json!({"action": m["undo"]})).code,
        "NOT_FOUND"
    );
}

#[test]
fn correct_merges_and_becomes_critical() {
    let w = world();
    let a = ok(
        &w,
        "correct",
        json!({"mistake": "Deleted the build folder", "fix": "Ask first"}),
    );
    assert_eq!(
        a["rule"],
        "Do not: Deleted the build folder. Instead: Ask first."
    );
    let b = ok(
        &w,
        "correct",
        json!({"mistake": "Deleted the build folder", "fix": "Ask first"}),
    );
    assert_eq!(
        (b["created"].clone(), b["merged_into"].clone()),
        (json!(false), a["lesson"].clone())
    );
    let c = ok(
        &w,
        "correct",
        json!({"mistake": "Deleted the build folder", "fix": "Ask first"}),
    );
    assert_eq!(c["severity"], "critical");
    let r = ok(
        &w,
        "lessons_for",
        json!({"task": "clean the build folder", "min_severity": "critical"}),
    );
    assert_eq!(r["lessons"].as_array().unwrap().len(), 1);
}

#[test]
fn approvals_follow_their_states() {
    let w = world();
    let c = client(&w.env, "gemini-cli", false);
    let db = || w.env.rec.db.writer();
    let s = approval::standing(&db(), &c, "recall", SystemClock.now()).unwrap();
    let approval::Standing::Pending { request, new: true } = s else {
        panic!("{s:?}")
    };
    let panel = approval::panel(&db(), &request).unwrap();
    assert!(panel["text"].as_str().unwrap().starts_with(
        "Gemini CLI wants to read from your record. Passages it reads will be sent to Google."
    ));
    assert!(panel["text"]
        .as_str()
        .unwrap()
        .contains("Medical stays local"));
    assert_eq!(
        approval::standing(&db(), &c, "recall", SystemClock.now()).unwrap(),
        approval::Standing::Pending {
            request: request.clone(),
            new: false
        }
    );
    approval::decide(&db(), &request, "not_now", None, None, SystemClock.now()).unwrap();
    assert_eq!(
        approval::standing(&db(), &c, "recall", SystemClock.now()).unwrap(),
        approval::Standing::NotNow
    );
    let later = SystemClock.now() + approval::NOT_NOW_MS + 1;
    let approval::Standing::Pending { request: r2, .. } =
        approval::standing(&db(), &c, "recall", later).unwrap()
    else {
        panic!()
    };
    approval::decide(&db(), &r2, "never", None, None, later).unwrap();
    assert_eq!(
        approval::standing(&db(), &c, "recall", later).unwrap(),
        approval::Standing::Denied
    );
    // a new signature is a new client that needs its own approval
    let id = clients::identify(
        &Hello {
            name: Some("claude-code".into()),
            ..Hello::default()
        },
        Some(&clients::Program {
            path: "/other/claude".into(),
            team_id: "X".into(),
            signing_id: "y".into(),
        }),
    );
    let c2 = clients::upsert(&db(), &id, "mcp", SystemClock.now()).unwrap();
    assert_ne!(c2.id, w.full.id);
    assert!(c2.display_name.ends_with("(new signature)"));
    assert_eq!(c2.approval, "unknown");
    // tokens: only the hash is stored, revoke ends it
    let t = clients::issue_token(&db(), &c.id, "test", 1).unwrap();
    assert!(t.starts_with("ctx_") && t.len() == 4 + 52);
    assert_eq!(
        clients::check_token(&db(), &t, 2).unwrap().unwrap().id,
        c.id
    );
    let raw: i64 = db()
        .query_row(
            "SELECT count(*) FROM agent_tokens WHERE instr(CAST(token_hash AS TEXT), ?1) > 0",
            [&t],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(raw, 0);
    clients::revoke_tokens(&db(), &c.id, 3).unwrap();
    assert!(clients::check_token(&db(), &t, 4).unwrap().is_none());
}

#[test]
fn bridges_and_range_answer_from_their_tables() {
    let w = world();
    let b = ok(&w, "bridges", json!({}));
    let first = &b["bridges"][0];
    assert_eq!(first["object"]["ref"], w.note);
    assert_eq!(first["evidence"].as_array().unwrap().len(), 2);
    assert!(ok(&w, "bridges", json!({"topic": "gardening"}))["bridges"]
        .as_array()
        .unwrap()
        .is_empty());
    let r = ok(&w, "range", json!({"period": {"from": "2020-01"}}));
    assert_eq!(r["total"], 2);
    let sw = r["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["field"] == "Software")
        .unwrap();
    assert!(sw["share"].as_f64().unwrap() > 0.8);
    // a client without the right to a field's evidence does not see the bridge
    let plain = client(&w.env, "windsurf", true);
    cortex_tools::approval::set_space(&w.env.rec.db.writer(), &plain.id, "", "none").unwrap();
    cortex_tools::approval::set_space(&w.env.rec.db.writer(), &plain.id, &w.business, "none")
        .unwrap();
    let v = call(&w, &plain, "bridges", json!({})).unwrap();
    assert!(v["bridges"].as_array().unwrap().is_empty(), "{v}");
}

#[test]
fn resources_and_prompts() {
    let w = world();
    ok(
        &w,
        "correct",
        json!({"mistake": "Started a long render", "fix": "Ask first", "severity": "critical"}),
    );
    let cx = tools::context(&w.env, &w.full, "mcp", None).unwrap();
    let (mime, l) = cortex_tools::resources::read(&cx, "cortex://lessons").unwrap();
    assert_eq!(mime, "text/markdown");
    assert!(l.contains("[critical]"));
    assert!(cortex_tools::resources::read(&cx, "cortex://preferences").is_ok());
    assert!(cortex_tools::resources::read(&cx, "cortex://brief/today")
        .unwrap()
        .1
        .contains("entries today"));
    assert!(
        cortex_tools::resources::read(&cx, "cortex://project/cortex")
            .unwrap()
            .1
            .contains("Dead ends")
    );
    assert!(
        cortex_tools::resources::read(&cx, &format!("cortex://note/{}", w.note))
            .unwrap()
            .1
            .starts_with("---")
    );
    assert!(
        cortex_tools::resources::read(&cx, &format!("cortex://entry/{}", w.h1))
            .unwrap()
            .1
            .starts_with("[you]")
    );
    assert_eq!(
        cortex_tools::resources::read(&cx, &format!("cortex://entry/{}", w.h2))
            .unwrap_err()
            .code,
        "SPACE_FORBIDDEN"
    );
    let p = cortex_tools::resources::prompt(&cx, "start_with_memory", &json!({"task": "render"}))
        .unwrap();
    let text = p["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(text.starts_with("<cortex_memory") && text.ends_with("Task: render"));
    assert!(cortex_tools::resources::prompt(
        &cx,
        "review_against_lessons",
        &json!({"diff_or_plan": "render it"})
    )
    .unwrap()["messages"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("Ask first"));
    assert!(cortex_tools::resources::prompt(&cx, "wrap_up_session", &json!({})).is_ok());
    assert_eq!(
        cortex_tools::resources::complete(&cx, "project", "cor").unwrap(),
        vec!["cortex".to_string()]
    );
    assert_eq!(
        cortex_tools::resources::complete(&cx, "space", "b").unwrap(),
        vec!["Business".to_string()]
    );
}

#[test]
fn prove_writes_a_package_for_a_sealed_day() {
    let w = world();
    let seq: i64 = w
        .env
        .rec
        .db
        .writer()
        .query_row(
            "SELECT ledger_seq FROM records WHERE id = ?1",
            [&w.h1],
            |r| r.get(0),
        )
        .unwrap();
    {
        let wr = w.env.rec.db.writer();
        let l = Ledger::load(&wr, &SystemClock).unwrap();
        let day: String = wr
            .query_row(
                "SELECT day FROM blocks WHERE status = 'open' ORDER BY day DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        l.seal_block(&wr, &day).unwrap();
    }
    let p = ok(
        &w,
        "prove",
        json!({"entry_id": w.h1, "out_dir": w._dir.path().join("p").to_string_lossy()}),
    );
    assert_eq!(p["state"], "sealed");
    assert_eq!(p["seq"], seq);
    assert!(std::path::Path::new(p["path"].as_str().unwrap()).exists());
    assert_eq!(
        err(&w, &w.full, "prove", json!({"entry_id": "999999"})).code,
        "NOT_FOUND"
    );
}

#[test]
fn config_installs_are_remembered_for_remove() {
    use cortex_tools::clients::config;
    let w = world();
    let file = w._dir.path().join("home/.cursor/mcp.json");
    let plan = config::plan_add("cursor", &file, "/bin/cortex", &config::Transport::Stdio).unwrap();
    let applied = config::apply(&plan, &w._dir.path().join("backups"), 1).unwrap();
    let db = w.env.rec.db.writer();
    config::record_install(&db, &plan, &applied, 1).unwrap();
    let h = config::installed_hash(&db, "cursor", &file)
        .unwrap()
        .unwrap();
    assert_eq!(h, plan.block_hash);
    let rm = config::plan_remove("cursor", &file, Some(&h), false).unwrap();
    config::apply(&rm, &w._dir.path().join("backups"), 2).unwrap();
    assert_eq!(config::record_removal(&db, "cursor", &file, 2).unwrap(), 1);
    assert!(config::installed_hash(&db, "cursor", &file)
        .unwrap()
        .is_none());
}

#[test]
fn read_window_shows_no_titles_before_the_approval() {
    let w = world();
    cortex_core::db::set_setting(
        &w.env.rec.db.writer(),
        "ui.view",
        &json!({"window": "open", "view": "anatomy", "detail": {"ref": "note_x", "title": "Secret plans"}, "banner": "x", "visible_ids": ["rec_1"]}),
        1,
    )
    .unwrap();
    let mut c = client(&w.env, "claude-desktop", false);
    clients::set_flags(
        &w.env.rec.db.writer(),
        &c.id,
        Some(true),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    c = clients::get(&w.env.rec.db.writer(), &c.id)
        .unwrap()
        .unwrap();
    let v = call(&w, &c, "read_window", json!({"include_visible_ids": true})).unwrap();
    assert_eq!(v["view"], "anatomy");
    assert!(!v.to_string().contains("Secret plans"), "{v}");
    assert!(v.get("visible_ids").is_none());
    let v = ok(&w, "read_window", json!({"include_visible_ids": true}));
    assert_eq!(v["detail"]["title"], "Secret plans");
    assert_eq!(v["visible_ids"][0], "rec_1");
}

#[test]
fn merge_folders_takes_the_two_folders_the_window_shows() {
    let w = world();
    let a = ok(&w, "make_folder", json!({"name": "Thesis"}))["folder"]
        .as_str()
        .unwrap()
        .to_string();
    let b = ok(&w, "make_folder", json!({"name": "Other"}))["folder"]
        .as_str()
        .unwrap()
        .to_string();
    ok(
        &w,
        "file_entries",
        json!({"ids": [w.h1], "folder": "Other", "mode": "add"}),
    );
    // nothing shown: a clear error, nothing merged
    let e = err(
        &w,
        &w.full,
        "merge_folders",
        json!({"a": "window:first", "b": "window:second"}),
    );
    assert_eq!(e.code, "INVALID_ARGUMENT");
    assert!(e.message.contains("two folders"), "{}", e.message);
    cortex_core::db::set_setting(
        &w.env.rec.db.writer(),
        "ui.view",
        &json!({"view": "folders", "selection": [a, {"id": b}, "rec_x"]}),
        SystemClock.now(),
    )
    .unwrap();
    let m = ok(
        &w,
        "merge_folders",
        json!({"a": "window:first", "b": "window:second"}),
    );
    assert_eq!(m["folder"], json!(a), "{m}");
    assert_eq!(m["moved"], 1, "{m}");
    // the page saves its view without a selection: the folders put in front (`ui.focus_folders`,
    // the tutorial's step 5) are taken then
    let c = ok(&w, "make_folder", json!({"name": "Third"}))["folder"]
        .as_str()
        .unwrap()
        .to_string();
    let d = ok(&w, "make_folder", json!({"name": "Fourth"}))["folder"]
        .as_str()
        .unwrap()
        .to_string();
    let db = &w.env.rec.db;
    cortex_core::db::set_setting(
        &db.writer(),
        "ui.view",
        &json!({"view": "folders"}),
        SystemClock.now(),
    )
    .unwrap();
    cortex_core::db::set_setting(
        &db.writer(),
        "ui.focus_folders",
        &json!([c, d]),
        SystemClock.now(),
    )
    .unwrap();
    let m = ok(
        &w,
        "merge_folders",
        json!({"a": "window:first", "b": "window:second"}),
    );
    assert_eq!(m["folder"], json!(c), "{m}");
}

/// Carry over (spec 25 §10 test 10): the contracts of the prompt `continue_from`, the resource
/// `cortex://carry/{conv}` and the recall tool's `carry_over` mode, with `as_str`.
#[test]
fn carry_t10_continue_from_and_carry_resource_contracts() {
    use cortex_core::recall::RecallMode;
    use cortex_tools::resources;
    let w = world();
    assert_eq!(RecallMode::CarryOver.as_str(), "carry_over");
    assert_eq!(RecallMode::Brief.as_str(), "brief");
    // listed as the spec names them
    assert!(resources::templates()
        .iter()
        .any(|t| t["uriTemplate"] == "cortex://carry/{conv}" && t["name"] == "carry"));
    let p = resources::prompts();
    let cf = p.iter().find(|p| p["name"] == "continue_from").unwrap();
    assert_eq!(
        cf["arguments"],
        json!([{"name": "conversation", "description": "The conversation (conv_ id)", "required": true}])
    );
    assert!(resources::prompt_reads("continue_from"));
    assert!(!resources::subscribable(&format!(
        "cortex://carry/{}",
        w.conv
    )));
    let cx = tools::context(&w.env, &w.full, "mcp", None).unwrap();
    // the resource: the block for this client, a reference on every line
    let (mime, text) = resources::read(&cx, &format!("cortex://carry/{}", w.conv)).unwrap();
    assert_eq!(mime, "text/plain");
    assert!(
        text.starts_with("<cortex_memory source=\"carry_over\"")
            && text.ends_with("</cortex_memory>"),
        "{text}"
    );
    assert!(
        text.contains("FROM:") && text.contains("LAST WORDS"),
        "{text}"
    );
    assert!(text.contains("notarization team id"), "{text}");
    assert!(
        text.contains("[O:") && text.contains("[X:"),
        "open direction and dead end: {text}"
    );
    for l in text.lines().filter(|l| l.starts_with("- ")) {
        assert!(l.trim_end().ends_with(']'), "{l}");
    }
    // the prompt wraps the same block
    let pr = resources::prompt(&cx, "continue_from", &json!({"conversation": w.conv})).unwrap();
    let t = pr["messages"][0]["content"]["text"].as_str().unwrap();
    assert_eq!(pr["messages"][0]["role"], "user");
    assert!(t.starts_with("<cortex_memory source=\"carry_over\""), "{t}");
    assert!(t.contains("Continue it from here"));
    assert_eq!(
        resources::prompt(&cx, "continue_from", &json!({}))
            .unwrap_err()
            .code,
        "INVALID_ARGUMENT"
    );
    assert_eq!(
        resources::read(&cx, "cortex://carry/conv_000000000000000000000000zz")
            .unwrap_err()
            .code,
        "NOT_FOUND"
    );
    // a conversation of the local-only Medical space is an empty block for this cloud agent
    let med_conv: String = w
        .env
        .rec
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT conversation_id FROM records WHERE id = ?1",
            [&w.h2],
            |r| r.get(0),
        )
        .unwrap();
    let (_, med) = resources::read(&cx, &format!("cortex://carry/{med_conv}")).unwrap();
    assert!(
        !med.contains("blood pressure") && !med.contains("LAST WORDS"),
        "{med}"
    );
    // the tool: mode and conversation, logged as a carry over
    let v = ok(
        &w,
        "recall",
        json!({"mode": "carry_over", "source_conversation": w.conv}),
    );
    assert_eq!(v["carry"]["conversation"], json!(w.conv));
    let (mode, tool): (String, String) = w
        .env
        .rec
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT mode, tool FROM recall_log WHERE id = ?1",
            [v["recall"].as_str().unwrap()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((mode.as_str(), tool.as_str()), ("carry_over", "carry_over"));
    // without the conversation, or with it outside the mode: refused
    assert_eq!(
        err(&w, &w.full, "recall", json!({"mode": "carry_over"})).code,
        "INVALID_ARGUMENT"
    );
    assert_eq!(
        err(
            &w,
            &w.full,
            "recall",
            json!({"query": "x", "source_conversation": w.conv})
        )
        .code,
        "INVALID_ARGUMENT"
    );
    assert_eq!(
        err(&w, &w.full, "recall", json!({})).code,
        "INVALID_ARGUMENT"
    );
    // completion offers the person's conversations by id, behind the approval: a conversation is a
    // thread an AI answered in (a memory file or project instructions are not, critic round 1)
    assert!(!resources::complete(&cx, "conversation", "conv_")
        .unwrap()
        .contains(&w.conv));
    let mut tx = w.env.rec.db.writer();
    let t = tx
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&t, &SystemClock).unwrap();
    let src = cortex_core::record::ensure_source(
        &t,
        "quick_capture",
        "Quick capture",
        None,
        SystemClock.now(),
    )
    .unwrap();
    store_batch(
        &t,
        &l,
        &src,
        "quick_capture",
        "capture",
        &NormConversation {
            external_id: "chat-1".into(),
            ..NormConversation::default()
        },
        &[NormMessage {
            external_id: "a1".into(),
            speaker: "assistant".into(),
            author: "machine".into(),
            text: "Tauri it is.".into(),
            ..NormMessage::default()
        }],
        Capture::Live,
    )
    .unwrap();
    t.commit().unwrap();
    drop(tx);
    assert!(resources::complete(&cx, "conversation", "conv_")
        .unwrap()
        .contains(&w.conv));
}

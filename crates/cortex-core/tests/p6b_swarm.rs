//! Phase 6, items 16–17: Code Swarm (14 §1; tests 1–3, 5–7, 19, 20) and Agent Ops (14 §2; tests 8–11)
//! on an invented Claude Code session written through the import pipeline.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    clippy::similar_names,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::codeswarm::{self, ops, swarm};
use lessons_common::*;
use rusqlite::params;
use serde_json::Value;

const CWD: &str = "/Users/test/code/app";

fn session(env: &Env) -> String {
    env.talk(
        "swarm",
        Some(CWD),
        T0,
        &[
            ("user", "please fix the app start"),
            ("tool:Read", "/Users/test/code/app/src/app.ts"),
            (
                "out",
                "     1→import { a } from './lib/a';\n     2→import B from './b';\n     3→import './c';\n     4→import React from 'react';\n",
            ),
            ("tool:Read", "/Users/test/code/app/src/lib/a.ts"),
            ("out", "export const a = 1;\nexport const z = 2;"),
            ("assistant", "I will rewrite b so the start screen loads"),
            (
                "tool:Write",
                "/Users/test/code/app/src/b.tsx\nexport default function B() {\n  return null;\n}",
            ),
            ("out", "File created"),
            ("tool:Edit", "/Users/test/code/app/src/c/index.ts\nexport const c = 2;"),
            ("out", "ok"),
            ("tool:Read", "/Users/test/code/app/secrets/key.ts"),
            ("out", "const key = 'x';"),
            ("tool:Bash", "cargo test"),
            ("err", "test result: FAILED. 1 failed"),
            ("tool:Bash", "cargo test"),
            ("out", "test result: ok. 12 passed"),
            ("tool:Bash", "git commit -m 'fix start'"),
            ("out", "[main 1a2b3c] fix start"),
            ("tool:Bash", "npx eslint ."),
            ("out", "no problems"),
            ("tool:TodoWrite", "{\"todos\":[{\"content\":\"a\",\"status\":\"completed\"},{\"content\":\"b\",\"status\":\"pending\"}]}"),
            ("tool:Bash", "rm /Users/test/code/app/src/lib/a.ts"),
            ("out", "removed"),
        ],
        false,
    )
}

fn file<'a>(v: &'a Value, path: &str) -> &'a Value {
    v["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == path)
        .unwrap_or_else(|| panic!("{path} missing in {}", v["files"]))
}

#[test]
fn swarm_files_edges_exclusion_scrub_and_marks() {
    let env = bare();
    let conv = session(&env);
    // an exclusion rule on a folder: the file under it never appears (test 3)
    env.exec(
        "INSERT INTO exclusion_rules(id, kind, pattern, action, created_by, created_at)
         VALUES ('exc_0000000000000000000000SECR', 'rule', 'path:**/secrets/**', 'keep_out', 'test', ?1)",
        params![T0],
    );
    // a lesson about one file (test 7)
    env.exec(
        "INSERT INTO lessons(id, title, rule, severity, confidence, created_at, updated_at, created_by, scope)
         VALUES ('les_00000000000000000000000BTS', 'Keep b small', 'Never put data loading into b.tsx.', 'med', 0.8, ?1, ?1, 'test', 'global')",
        params![T0],
    );
    let r = env.db.reader().unwrap();
    let v = swarm::view(&r, &conv, None).unwrap();
    let paths: Vec<&str> = v["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        ["src/app.ts", "src/b.tsx", "src/c/index.ts", "src/lib/a.ts"]
    );
    // test 1: every access counted, the size is the number of accesses
    let a = file(&v, "src/lib/a.ts");
    assert_eq!(
        (
            a["reads"].as_i64(),
            a["deletes"].as_i64(),
            a["accesses"].as_i64()
        ),
        (Some(1), Some(1), Some(2))
    );
    assert_eq!(a["lines_read"], 2);
    let b = file(&v, "src/b.tsx");
    assert_eq!(
        (b["creates"].as_i64(), b["lines_changed"].as_i64()),
        (Some(1), Some(3))
    );
    assert_eq!(file(&v, "src/c/index.ts")["edits"], 1);
    // test 2: a TS file with three imports → three import edges
    let imports: Vec<(&str, &str)> = v["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "import")
        .map(|e| (e["from"].as_str().unwrap(), e["to"].as_str().unwrap()))
        .collect();
    assert_eq!(
        imports,
        [
            ("src/app.ts", "src/b.tsx"),
            ("src/app.ts", "src/c/index.ts"),
            ("src/app.ts", "src/lib/a.ts")
        ]
    );
    assert!(v["edges"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "sequence"
            && e["from"] == "src/app.ts"
            && e["to"] == "src/lib/a.ts"));
    // test 7: the card of the lesson's file carries its rule
    assert_eq!(b["marks"][0]["rule"], "Never put data loading into b.tsx.");
    assert!(file(&v, "src/app.ts")["marks"]
        .as_array()
        .unwrap()
        .is_empty());
    // test 6: the passage before the change
    let acc = &v["accesses"]["src/b.tsx"][0];
    assert_eq!(acc["op"], "create");
    assert_eq!(
        acc["before"]["text"],
        "I will rewrite b so the start screen loads"
    );
    assert!(acc["excerpt"]
        .as_str()
        .unwrap()
        .starts_with("export default function B()"));
    // test 5: scrubbing to the moment of the write shows exactly the files touched until then
    let at = v["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["path"] == "src/b.tsx")
        .unwrap()["at"]
        .as_i64()
        .unwrap();
    let early = swarm::view(&r, &conv, Some(at)).unwrap();
    let early_paths: Vec<&str> = early["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(early_paths, ["src/app.ts", "src/b.tsx", "src/lib/a.ts"]);
    // header
    let h = v["header"].as_str().unwrap();
    assert!(
        h.starts_with("CLAUDE CODE / FILE SWARM · APP · 4 FILES ·"),
        "{h}"
    );
    // test 20: no code in the swarm that the transcript did not hold
    let all = v.to_string();
    assert!(!all.contains("const key"));
    // test 19: the tables (and MCP) hold the same files
    drop(r);
    let (n, _) = swarm::refresh(&env.db.writer(), &conv).unwrap();
    assert_eq!(n, 4);
    let stored: Vec<String> = env
        .rows(&format!(
            "SELECT path FROM session_files WHERE session_id = '{conv}' ORDER BY path"
        ))
        .iter()
        .map(|r| r[0].as_str().unwrap().to_string())
        .collect();
    assert_eq!(stored, paths);
    assert_eq!(
        env.num(
            "SELECT count(*) FROM session_file_edges WHERE session_id = ?1 AND kind = 'import'",
            &[&conv]
        ),
        3
    );
    assert_eq!(
        codeswarm::latest(&env.db.reader().unwrap()).unwrap(),
        Some(conv)
    );
}

#[test]
fn agent_ops_roles_rules_matrix_and_status() {
    let env = bare();
    let conv = session(&env);
    let last: i64 = env.num(
        "SELECT max(created_at) FROM records WHERE conversation_id = ?1",
        &[&conv],
    );
    let r = env.db.reader().unwrap();
    env.exec("INSERT INTO exclusion_rules(id, kind, pattern, action, created_by, created_at) VALUES ('exc_0000000000000000000000SECR', 'rule', 'path:**/secrets/**', 'keep_out', 'test', ?1)", params![T0]);
    let v = ops::view(&r, &conv, last + 1_000).unwrap();
    let role_of = |v: &Value, arg: &str| -> Option<String> {
        v["calls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["arg"].as_str().unwrap().starts_with(arg))
            .and_then(|c| c["role"].as_str().map(str::to_string))
    };
    // test 8
    assert_eq!(role_of(&v, "cargo test").as_deref(), Some("test_runner"));
    assert_eq!(
        role_of(&v, "git commit").as_deref(),
        Some("version_control")
    );
    assert_eq!(
        role_of(&v, "/Users/test/code/app/src/app.ts").as_deref(),
        Some("code_review")
    );
    let tiles = v["roles"].as_array().unwrap();
    assert_eq!(tiles[1]["detail"]["passed"], 1);
    assert_eq!(tiles[1]["detail"]["failed"], 1);
    assert_eq!(tiles[2]["detail"]["commits"], 1);
    assert_eq!(tiles[0]["detail"]["subtasks"], 2);
    assert_eq!(tiles[0]["detail"]["done"], 1);
    // test 11: the matrix follows the results
    let tests: Vec<bool> = v["verification"]["tests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["passed"].as_bool().unwrap())
        .collect();
    assert_eq!(tests, [false, true]);
    assert_eq!(v["verification"]["lint"][0]["passed"], true);
    assert_eq!(
        v["terminal"]["command"],
        "rm /Users/test/code/app/src/lib/a.ts"
    );
    assert_eq!(v["metrics"]["tool_calls"], 11);
    // D-089 "LATENCY 0.0 S": a measured wait is never 0 ms (no wait measured is null, shown as —)
    assert!(
        v["metrics"]["latency_ms"].as_i64().is_none_or(|ms| ms > 0),
        "{}",
        v["metrics"]["latency_ms"]
    );
    // one token number everywhere: the swarm's header and totals say what Agent Ops says
    let sw = swarm::view(&r, &conv, None).unwrap();
    assert_eq!(sw["totals"]["tokens"], v["metrics"]["tokens"]);
    let t = v["metrics"]["tokens"].as_i64().unwrap();
    assert!(
        sw["header"]
            .as_str()
            .unwrap()
            .ends_with(&format!("{} TOKENS", swarm::thousands(t))),
        "{}",
        sw["header"]
    );
    // a file under an exclusion rule is not named here either
    assert!(
        !v.to_string().contains("secrets/key.ts")
            || env.num("SELECT count(*) FROM exclusion_rules", &[]) == 0
    );
    // test 10: the status follows the last event
    assert_eq!(v["metrics"]["status"], "THINKING");
    assert_eq!(
        ops::view(&r, &conv, last + 10 * 60_000).unwrap()["metrics"]["status"],
        "IDLE"
    );
    drop(r);
    // test 9: an own rule with a higher priority wins over the built-in one
    ops::add_rule(
        &env.db.writer(),
        "deploy",
        Some("Bash"),
        Some(r"^git\s"),
        150,
        T0,
    )
    .unwrap();
    let v = ops::view(&env.db.reader().unwrap(), &conv, last).unwrap();
    assert_eq!(role_of(&v, "git commit").as_deref(), Some("deploy"));
    assert_eq!(role_of(&v, "cargo test").as_deref(), Some("test_runner"));
}

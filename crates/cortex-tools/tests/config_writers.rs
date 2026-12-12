//! One-click set-up and Copy Config (07 §2.12, tests 24 and 25) on invented homes under
//! `target/mc-tests/`: other servers stay, comments in TOML and JSONC stay, a backup is taken
//! first, `remove` takes out only `cortex`, a hand-changed block is not removed silently. Golden
//! files: `tests/golden/<client>.after` (`UPDATE_GOLDEN=1` rewrites them).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::items_after_statements,
    missing_docs,
    reason = "test code"
)]

use cortex_tools::clients::config::{self, ConfigError, Format, Transport};
use serde_json::Value;
use std::path::{Path, PathBuf};

const BIN: &str = "/Users/test/Library/Application Support/CORTEX/bin/cortex";

fn home() -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/mc-tests");
    std::fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix("home")
        .tempdir_in(std::fs::canonicalize(base).unwrap())
        .unwrap()
}

/// What each client's file looks like before CORTEX touches it.
fn existing(slug: &str) -> &'static str {
    match slug {
        "codex" => "# my codex settings\nmodel = \"o4\"\n\n[mcp_servers.github]\ncommand = \"gh-mcp\" # the GitHub server\nargs = []\n",
        "vscode" => "// VS Code MCP servers\n{\n  \"servers\": {\n    // GitHub\n    \"github\": { \"type\": \"http\", \"url\": \"https://api.example/mcp\" }\n  },\n  \"inputs\": []\n}\n",
        "claude-code" => "{\n  \"numStartups\": 12,\n  \"mcpServers\": {\n    \"github\": { \"command\": \"gh-mcp\", \"args\": [] }\n  },\n  \"projects\": { \"/Users/test/app\": { \"allowedTools\": [] } }\n}\n",
        _ => "{\n  \"mcpServers\": {\n    \"github\": { \"command\": \"gh-mcp\", \"args\": [] }\n  },\n  \"theme\": \"dark\"\n}\n",
    }
}

fn golden(slug: &str, text: &str) {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{slug}.after"));
    if std::env::var("UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&p)
        .unwrap_or_else(|_| panic!("golden file {} missing (UPDATE_GOLDEN=1)", p.display()));
    assert_eq!(text, want, "golden file of {slug} differs");
}

fn parse(f: Format, s: &str) -> Value {
    config::parse(f, s).unwrap()
}

#[test]
fn every_client_is_merged_backed_up_and_removed_cleanly() {
    for t in config::targets() {
        let h = home();
        let file = h.path().join(t.rel_path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let before = existing(t.slug);
        std::fs::write(&file, before).unwrap();
        let backups = h.path().join("cortex-backups");
        // plan: a diff, nothing written yet
        let plan = config::plan_add(t.slug, &file, BIN, &Transport::Stdio).unwrap();
        assert!(
            plan.diff.contains('+') && plan.diff.contains("cortex"),
            "{}",
            t.slug
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        let applied = config::apply(&plan, &backups, 1_700_000_000_000).unwrap();
        let bak = applied.backup.unwrap();
        assert!(bak.starts_with(backups.join(t.slug)));
        assert_eq!(
            std::fs::read_to_string(&bak).unwrap(),
            before,
            "{}: backup first",
            t.slug
        );
        let after = std::fs::read_to_string(&file).unwrap();
        golden(t.slug, &after);
        let v = parse(t.format, &after);
        assert!(
            v[t.key]["github"].is_object(),
            "{}: other servers stay",
            t.slug
        );
        let block = &v[t.key]["cortex"];
        let args: Vec<&str> = block["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        assert_eq!(args, ["mcp", "--client", t.slug], "{}", t.slug);
        assert_eq!(block["command"], BIN);
        match t.format {
            Format::Toml => assert!(
                after.contains("# my codex settings") && after.contains("# the GitHub server")
            ),
            Format::Jsonc => {
                assert!(after.contains("// VS Code MCP servers") && after.contains("// GitHub"));
            }
            Format::Json => {
                assert!(v["theme"].is_string() || v["numStartups"].is_number());
            }
        }
        // the same again changes nothing
        let again = config::plan_add(t.slug, &file, BIN, &Transport::Stdio).unwrap();
        assert!(
            again.diff.is_empty(),
            "{}: idempotent\n{}",
            t.slug,
            again.diff
        );
        // remove: exactly the block CORTEX wrote, the rest as before
        let rm = config::plan_remove(t.slug, &file, Some(&plan.block_hash), false).unwrap();
        config::apply(&rm, &backups, 1_700_000_000_001).unwrap();
        let now = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            parse(t.format, &now),
            parse(t.format, before),
            "{}: semantically the start",
            t.slug
        );
        if t.format != Format::Json {
            for line in before
                .lines()
                .filter(|l| l.contains("//") || l.contains('#'))
            {
                assert!(
                    now.contains(line.trim()),
                    "{}: comment kept: {line}",
                    t.slug
                );
            }
        }
        assert_eq!(
            config::plan_remove(t.slug, &file, None, false).unwrap_err(),
            ConfigError::Absent
        );
    }
}

#[test]
fn a_hand_changed_block_is_not_removed_silently_and_missing_files_are_made() {
    let h = home();
    let file = h.path().join(".cursor/mcp.json");
    let plan = config::plan_add("cursor", &file, BIN, &Transport::Stdio).unwrap();
    assert!(!plan.existed);
    let applied = config::apply(&plan, &h.path().join("b"), 1).unwrap();
    assert!(applied.backup.is_none());
    assert_eq!(cortex_sys::rights::mode(&file).unwrap() & 0o077, 0);
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("--client", "--client-changed");
    std::fs::write(&file, text).unwrap();
    assert_eq!(
        config::plan_remove("cursor", &file, Some(&plan.block_hash), false).unwrap_err(),
        ConfigError::Changed
    );
    assert!(config::plan_remove("cursor", &file, Some(&plan.block_hash), true).is_ok());
    // a broken file is never overwritten
    std::fs::write(&file, "{ not json").unwrap();
    assert!(matches!(
        config::plan_add("cursor", &file, BIN, &Transport::Stdio),
        Err(ConfigError::Unreadable(_))
    ));
    // the original's mode is kept
    let f2 = h.path().join(".gemini/settings.json");
    std::fs::create_dir_all(f2.parent().unwrap()).unwrap();
    std::fs::write(&f2, "{}").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&f2, std::fs::Permissions::from_mode(0o640)).unwrap();
    }
    let before = cortex_sys::rights::mode(&f2).unwrap();
    let p = config::plan_add("gemini-cli", &f2, BIN, &Transport::Stdio).unwrap();
    config::apply(&p, &h.path().join("b"), 2).unwrap();
    assert_eq!(cortex_sys::rights::mode(&f2).unwrap(), before);
    #[cfg(unix)]
    assert_eq!(before, 0o640);
    assert_eq!(
        config::parse(Format::Json, &std::fs::read_to_string(&f2).unwrap()).unwrap()["mcpServers"]
            ["cortex"]["timeout"],
        60000
    );
}

#[test]
fn http_entries_carry_the_client_token() {
    let h = home();
    let http = Transport::Http {
        port: 7793,
        token: "ctx_abc".into(),
    };
    for slug in [
        "cursor",
        "vscode",
        "windsurf",
        "gemini-cli",
        "codex",
        "claude-code",
    ] {
        let t = config::target(slug).unwrap();
        let file = h.path().join(slug).join("cfg");
        let p = config::plan_add(slug, &file, BIN, &http).unwrap();
        let v = config::parse(t.format, &p.after).unwrap();
        let s = v[t.key]["cortex"].to_string();
        assert!(
            s.contains("http://127.0.0.1:7793/mcp") && s.contains("Bearer ctx_abc"),
            "{slug}: {s}"
        );
    }
    assert_eq!(
        config::plan_add(
            "claude-desktop",
            Path::new("/nonexistent/x.json"),
            BIN,
            &http
        )
        .unwrap_err(),
        ConfigError::NoHttp("claude-desktop".into())
    );
    let snip = config::snippet("claude-code", BIN, &http).unwrap();
    assert!(snip.contains("--transport http cortex http://127.0.0.1:7793/mcp --header \"Authorization: Bearer ctx_abc\""));
}

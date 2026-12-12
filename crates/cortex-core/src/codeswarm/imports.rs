//! The simple import analysis of 14 §1: which other files of the session a file imports, for
//! TypeScript/JavaScript, Rust, Python, Swift and Go. Only text the transcript holds is read (the
//! content of a Write, the text of a Read result, the new text of an Edit). What does not resolve to
//! a file of the session is ignored.
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::needless_range_loop,
    clippy::if_not_else,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::map_unwrap_or,
    reason = "SQL rows read into tuples, answers built up from parts, paths compared as the transcript writes them"
)]

use regex::Regex;
use std::collections::BTreeSet;
use std::sync::OnceLock;

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| {
        #[allow(clippy::unwrap_used, reason = "constant patterns")]
        Regex::new(pat).unwrap()
    })
}

/// Strip the line numbers a Read result carries (`    12→text` or `12\ttext`).
#[must_use]
pub fn strip_numbers(text: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r"(?m)^\s*\d+(?:→|\t)");
    r.replace_all(text, "").into_owned()
}

/// The language of a path, by its extension.
#[must_use]
pub fn language(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.').map(|(_, e)| e)?;
    Some(match ext {
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" => "ts",
        "rs" => "rust",
        "py" => "python",
        "swift" => "swift",
        "go" => "go",
        _ => return None,
    })
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

/// `a/b/../c/./d` → `a/c/d`.
#[must_use]
pub fn normalize(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            p => out.push(p),
        }
    }
    let lead = if path.starts_with('/') { "/" } else { "" };
    format!("{lead}{}", out.join("/"))
}

fn join(dir: &str, rel: &str) -> String {
    if dir.is_empty() {
        normalize(rel)
    } else {
        normalize(&format!("{dir}/{rel}"))
    }
}

/// The raw import targets in a text of a language.
#[must_use]
pub fn targets(lang: &str, text: &str) -> Vec<String> {
    static TS: OnceLock<Regex> = OnceLock::new();
    static RS_MOD: OnceLock<Regex> = OnceLock::new();
    static RS_USE: OnceLock<Regex> = OnceLock::new();
    static PY: OnceLock<Regex> = OnceLock::new();
    static SW: OnceLock<Regex> = OnceLock::new();
    static GO1: OnceLock<Regex> = OnceLock::new();
    static GO_BLOCK: OnceLock<Regex> = OnceLock::new();
    static GO_LINE: OnceLock<Regex> = OnceLock::new();
    let mut out = Vec::new();
    match lang {
        "ts" => {
            let r = re(
                &TS,
                r#"(?m)(?:^\s*import\s[^;'"]*?from\s*|^\s*import\s*|^\s*export\s[^;'"]*?from\s*|require\(\s*|import\(\s*)['"]([^'"]+)['"]"#,
            );
            out.extend(r.captures_iter(text).map(|c| c[1].to_string()));
        }
        "rust" => {
            let m = re(
                &RS_MOD,
                r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([a-z_][a-z0-9_]*)\s*;",
            );
            out.extend(m.captures_iter(text).map(|c| format!("mod:{}", &c[1])));
            let u = re(
                &RS_USE,
                r"(?m)^\s*(?:pub\s+)?use\s+((?:crate|super|self)(?:::[A-Za-z_][A-Za-z0-9_]*)+)",
            );
            out.extend(u.captures_iter(text).map(|c| format!("use:{}", &c[1])));
        }
        "python" => {
            let r = re(
                &PY,
                r"(?m)^\s*(?:from\s+(\.*[A-Za-z_][\w.]*|\.+)\s+import\s+([\w, ]+)|import\s+([\w.]+))",
            );
            for c in r.captures_iter(text) {
                if let Some(m) = c.get(1) {
                    out.push(m.as_str().to_string());
                    if m.as_str().chars().all(|ch| ch == '.') {
                        if let Some(names) = c.get(2) {
                            for n in names.as_str().split(',') {
                                out.push(format!("{}{}", m.as_str(), n.trim()));
                            }
                        }
                    }
                } else if let Some(m) = c.get(3) {
                    out.push(m.as_str().to_string());
                }
            }
        }
        "swift" => {
            let r = re(
                &SW,
                r"(?m)^\s*(?:@testable\s+)?import\s+([A-Za-z_][A-Za-z0-9_]*)",
            );
            out.extend(r.captures_iter(text).map(|c| format!("module:{}", &c[1])));
        }
        "go" => {
            let one = re(&GO1, r#"(?m)^\s*import\s+(?:\w+\s+)?"([^"]+)""#);
            out.extend(one.captures_iter(text).map(|c| c[1].to_string()));
            let block = re(&GO_BLOCK, r"(?s)import\s*\((.*?)\)");
            let line = re(&GO_LINE, r#""([^"]+)""#);
            for b in block.captures_iter(text) {
                out.extend(line.captures_iter(&b[1]).map(|c| c[1].to_string()));
            }
        }
        _ => {}
    }
    out
}

/// Resolve the imports of `from` (its text `text`) against the files of the session.
#[must_use]
pub fn resolve(from: &str, text: &str, files: &BTreeSet<String>) -> Vec<String> {
    let Some(lang) = language(from) else {
        return Vec::new();
    };
    let text = strip_numbers(text);
    let dir = dir_of(from);
    let mut out = BTreeSet::new();
    let pick = |cands: Vec<String>| cands.into_iter().find(|c| files.contains(c) && c != from);
    for t in targets(lang, &text) {
        match lang {
            "ts" => {
                if !t.starts_with('.') {
                    continue; // a package, not a file
                }
                let base = join(dir, &t);
                let stem = base
                    .strip_suffix(".js")
                    .or_else(|| base.strip_suffix(".mjs"))
                    .unwrap_or(&base)
                    .to_string();
                let mut c = vec![base.clone()];
                for ext in ["ts", "tsx", "js", "jsx", "mjs", "mts", "d.ts"] {
                    c.push(format!("{stem}.{ext}"));
                }
                for ext in ["ts", "tsx", "js", "jsx"] {
                    c.push(format!("{base}/index.{ext}"));
                }
                if let Some(p) = pick(c) {
                    out.insert(p);
                }
            }
            "rust" => {
                if let Some(m) = t.strip_prefix("mod:") {
                    let file = from.rsplit('/').next().unwrap_or("");
                    let here = if ["mod.rs", "lib.rs", "main.rs"].contains(&file) {
                        dir.to_string()
                    } else {
                        join(dir, file.trim_end_matches(".rs"))
                    };
                    if let Some(p) = pick(vec![
                        join(&here, &format!("{m}.rs")),
                        join(&here, &format!("{m}/mod.rs")),
                        join(dir, &format!("{m}.rs")),
                    ]) {
                        out.insert(p);
                    }
                } else if let Some(u) = t.strip_prefix("use:") {
                    let parts: Vec<&str> = u.split("::").collect();
                    // the crate root: the src/ folder above `from`
                    let root = from
                        .find("src/")
                        .map_or(String::new(), |i| from[..i + 3].to_string());
                    let (base, rest): (String, &[&str]) = match parts[0] {
                        "crate" => (root, &parts[1..]),
                        "super" => (dir_of(dir).to_string(), &parts[1..]),
                        _ => (dir.to_string(), &parts[1..]),
                    };
                    // the longest prefix of the path that is a file
                    for n in (1..=rest.len()).rev() {
                        let p = rest[..n].join("/");
                        let c = vec![
                            join(&base, &format!("{p}.rs")),
                            join(&base, &format!("{p}/mod.rs")),
                        ];
                        if c.iter().any(|x| files.contains(x)) {
                            if let Some(p) = pick(c) {
                                out.insert(p);
                            }
                            break;
                        }
                    }
                }
            }
            "python" => {
                let dots = t.chars().take_while(|c| *c == '.').count();
                let name = &t[dots..];
                let rel = name.replace('.', "/");
                let base = if dots > 0 {
                    let mut d = dir.to_string();
                    for _ in 1..dots {
                        d = dir_of(&d).to_string();
                    }
                    d
                } else {
                    String::new()
                };
                if rel.is_empty() {
                    continue;
                }
                let mut c = vec![
                    join(&base, &format!("{rel}.py")),
                    join(&base, &format!("{rel}/__init__.py")),
                ];
                if dots == 0 {
                    // absolute import: anywhere in the session whose path ends with it
                    for f in files {
                        if f.ends_with(&format!("{rel}.py"))
                            || f.ends_with(&format!("{rel}/__init__.py"))
                        {
                            c.push(f.clone());
                        }
                    }
                }
                if let Some(p) = pick(c) {
                    out.insert(p);
                }
            }
            "swift" => {
                let m = t.trim_start_matches("module:");
                for f in files {
                    if f.ends_with(".swift") && f.split('/').any(|p| p == m) && f != from {
                        out.insert(f.clone());
                    }
                }
            }
            "go" => {
                let imported = format!("/{}", t.trim_matches('/'));
                for f in files {
                    let d = dir_of(f);
                    if f.ends_with(".go")
                        && !f.ends_with("_test.go")
                        && !d.is_empty()
                        && imported.ends_with(&format!("/{d}"))
                        && f != from
                    {
                        out.insert(f.clone());
                    }
                }
            }
            _ => {}
        }
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn ts_file_with_three_imports() {
        let files = set(&[
            "src/app.ts",
            "src/lib/a.ts",
            "src/b.tsx",
            "src/c/index.ts",
            "src/x.ts",
        ]);
        let text = "import { a } from './lib/a';\nimport B from \"./b\";\nimport './c';\nimport React from 'react';\n";
        assert_eq!(
            resolve("src/app.ts", text, &files),
            ["src/b.tsx", "src/c/index.ts", "src/lib/a.ts"]
        );
    }

    #[test]
    fn rust_python_swift_go() {
        let files = set(&[
            "crates/x/src/lib.rs",
            "crates/x/src/db.rs",
            "crates/x/src/recall/mod.rs",
            "crates/x/src/recall/pack.rs",
        ]);
        let t = "pub mod db;\nmod recall;\nuse crate::recall::pack::Input;\n";
        assert_eq!(
            resolve("crates/x/src/lib.rs", t, &files),
            [
                "crates/x/src/db.rs",
                "crates/x/src/recall/mod.rs",
                "crates/x/src/recall/pack.rs"
            ]
        );
        let py = set(&["app/main.py", "app/util/io.py", "app/models.py"]);
        assert_eq!(
            resolve(
                "app/main.py",
                "from .models import User\nimport app.util.io\n",
                &py
            ),
            ["app/models.py", "app/util/io.py"]
        );
        let sw = set(&["App/Main.swift", "Core/Store.swift"]);
        assert_eq!(
            resolve("App/Main.swift", "import Foundation\nimport Core\n", &sw),
            ["Core/Store.swift"]
        );
        let go = set(&["cmd/main.go", "internal/store/db.go"]);
        assert_eq!(
            resolve(
                "cmd/main.go",
                "import (\n  \"fmt\"\n  \"example.com/app/internal/store\"\n)\n",
                &go
            ),
            ["internal/store/db.go"]
        );
    }

    #[test]
    fn read_results_lose_their_numbers() {
        assert_eq!(
            strip_numbers("     1→import x from './a'\n     2→"),
            "import x from './a'\n"
        );
    }
}

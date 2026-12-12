//! Paths a tool may touch (07 §2.7.4): absolute or `~/…`, below the home folder, never
//! `~/Library/Keychains`, `~/.ssh`, `~/.gnupg` or the CORTEX folder itself. Symlinks are resolved
//! and checked again.

use crate::error::{ToolError, ToolResult};
use std::path::{Component, Path, PathBuf};

fn home() -> Option<PathBuf> {
    // Windows: USERPROFILE (D-104)
    cortex_sys::user_home()
}

fn real(p: &Path) -> PathBuf {
    // the deepest part that exists is resolved, the rest is appended as written
    let mut existing = p.to_path_buf();
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        match (
            existing.file_name().map(std::ffi::OsStr::to_os_string),
            existing.parent(),
        ) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                existing = parent.to_path_buf();
            }
            _ => break,
        }
    }
    let mut out = std::fs::canonicalize(&existing).unwrap_or(existing);
    for r in rest.into_iter().rev() {
        out.push(r);
    }
    out
}

fn not_allowed(p: &str) -> ToolError {
    ToolError::new(
        "PATH_NOT_ALLOWED",
        "this path is outside the places CORTEX may read or write",
    )
    .details(serde_json::json!({ "path": p }))
}

/// Check a path given by an agent; returns the resolved path.
pub fn allowed(p: &str, cortex_home: &Path) -> ToolResult<PathBuf> {
    let home = home().ok_or_else(|| not_allowed(p))?;
    let raw = if let Some(rest) = p.strip_prefix("~/") {
        home.join(rest)
    } else if p == "~" {
        home.clone()
    } else {
        PathBuf::from(p)
    };
    if !raw.is_absolute() || raw.components().any(|c| c == Component::ParentDir) {
        return Err(not_allowed(p));
    }
    let resolved = real(&raw);
    let home_real = real(&home);
    if !resolved.starts_with(&home_real) {
        return Err(not_allowed(p));
    }
    let forbidden = [
        home_real.join("Library/Keychains"),
        home_real.join(".ssh"),
        home_real.join(".gnupg"),
        // Windows: the stores of Credential Manager and DPAPI's keys (D-104)
        home_real.join("AppData/Roaming/Microsoft/Credentials"),
        home_real.join("AppData/Local/Microsoft/Credentials"),
        home_real.join("AppData/Roaming/Microsoft/Protect"),
        home_real.join("AppData/Local/Microsoft/Vault"),
        real(cortex_home),
    ];
    if forbidden.iter().any(|f| resolved.starts_with(f)) {
        return Err(not_allowed(p));
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_the_record_are_refused() {
        let cortex = PathBuf::from("/nonexistent/cortex-home");
        assert_eq!(
            allowed("~/.ssh/id_rsa", &cortex).unwrap_err().code,
            "PATH_NOT_ALLOWED"
        );
        assert_eq!(
            allowed("/etc/passwd", &cortex).unwrap_err().code,
            "PATH_NOT_ALLOWED"
        );
        assert_eq!(
            allowed("relative/x", &cortex).unwrap_err().code,
            "PATH_NOT_ALLOWED"
        );
        assert_eq!(
            allowed("~/a/../../x", &cortex).unwrap_err().code,
            "PATH_NOT_ALLOWED"
        );
        assert!(allowed("~/Documents/notes.md", &cortex).is_ok());
        // the Windows key stores, refused like the keychains (D-104)
        for p in [
            "~/AppData/Roaming/Microsoft/Credentials/x",
            "~/AppData/Roaming/Microsoft/Protect/x",
            "~/AppData/Local/Microsoft/Credentials/x",
            "~/AppData/Local/Microsoft/Vault/x",
        ] {
            assert_eq!(
                allowed(p, &cortex).unwrap_err().code,
                "PATH_NOT_ALLOWED",
                "{p}"
            );
        }
    }
}

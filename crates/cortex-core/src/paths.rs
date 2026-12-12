//! The record folder (06 §6, 07 §1.2): `~/Library/Application Support/CORTEX` or `CORTEX_HOME`.
//! Mode 700, owner check, no symlink, Spotlight marker, `FileVault` and cloud-folder checks, and the
//! guard that keeps a v1 prototype record untouched (D-014).

use crate::error::{Error, Result};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Default folder name under Application Support.
pub const APP_DIR: &str = "CORTEX";

/// What the start-up checks found (shown in Settings and by `cortex doctor`).
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct HomeReport {
    /// The folder.
    pub path: PathBuf,
    /// Mode was wider than 700 and has been corrected.
    pub mode_fixed: bool,
    /// `FileVault` on (`None` = could not tell).
    pub filevault: Option<bool>,
    /// The folder is inside a cloud-synced location.
    pub in_cloud_folder: bool,
    /// Spotlight marker present.
    pub spotlight_excluded: bool,
}

/// The record folder and its files.
#[derive(Debug, Clone)]
pub struct Home {
    root: PathBuf,
}

impl Home {
    /// `CORTEX_HOME` if set, else `~/Library/Application Support/CORTEX`.
    pub fn resolve(explicit: Option<&Path>) -> Result<Self> {
        if let Some(p) = explicit {
            return Ok(Self {
                root: p.to_path_buf(),
            });
        }
        if let Some(p) = std::env::var_os("CORTEX_HOME") {
            return Ok(Self {
                root: PathBuf::from(p),
            });
        }
        let home = std::env::var_os("HOME").ok_or_else(|| Error::Home("HOME is not set".into()))?;
        Ok(Self {
            root: PathBuf::from(home)
                .join("Library/Application Support")
                .join(APP_DIR),
        })
    }

    /// The folder.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }
    /// `models/`: the built-in AI's model files (spec 22 §3). They hold nothing of the person, are
    /// not encrypted and are excluded from Time Machine. Development records keep them in
    /// `.dev-home/models/` like everything else of the record.
    #[must_use]
    pub fn models(&self) -> PathBuf {
        self.root.join("models")
    }
    /// `cortex.db`
    #[must_use]
    pub fn db(&self) -> PathBuf {
        self.root.join("cortex.db")
    }
    /// `run/`
    #[must_use]
    pub fn run_dir(&self) -> PathBuf {
        self.root.join("run")
    }
    /// `run/cortexd.sock`
    #[must_use]
    pub fn socket(&self) -> PathBuf {
        self.run_dir().join("cortexd.sock")
    }
    /// `run/cortexd.pid`
    #[must_use]
    pub fn pid_file(&self) -> PathBuf {
        self.run_dir().join("cortexd.pid")
    }
    /// `api.token`
    #[must_use]
    pub fn api_token(&self) -> PathBuf {
        self.root.join("api.token")
    }
    /// `api.port`
    #[must_use]
    pub fn api_port(&self) -> PathBuf {
        self.root.join("api.port")
    }
    /// `exports/`
    #[must_use]
    pub fn exports(&self) -> PathBuf {
        self.root.join("exports")
    }
    /// `imports/<job>/`
    #[must_use]
    pub fn imports(&self) -> PathBuf {
        self.root.join("imports")
    }

    /// True if this folder holds a record of the v1 prototype (key file `db.key` next to
    /// `cortex.db`). v2 never writes `db.key`.
    #[must_use]
    pub fn holds_v1_record(&self) -> bool {
        self.root.join("db.key").exists() && self.db().exists()
    }

    /// Create or check the folder; never touches a v1 record.
    pub fn prepare(&self) -> Result<HomeReport> {
        if self.holds_v1_record() {
            return Err(Error::Home(format!(
                "A record from the first CORTEX prototype is in {}. It stays untouched. \
                 Bridging it into this version needs your yes (cortex bridge-v1). \
                 Until then use another folder with CORTEX_HOME.",
                self.root.display()
            )));
        }
        let mut report = HomeReport {
            path: self.root.clone(),
            ..HomeReport::default()
        };
        match std::fs::symlink_metadata(&self.root) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(Error::Home(format!(
                    "{} is a symbolic link; CORTEX refuses to use it",
                    self.root.display()
                )));
            }
            Ok(m) => {
                // SAFETY-free: getuid via the folder of $HOME is not needed; compare with our own files.
                let me = own_uid()?;
                if m.uid() != me {
                    return Err(Error::Home(format!(
                        "{} belongs to another user",
                        self.root.display()
                    )));
                }
                if m.mode() & 0o077 != 0 {
                    std::fs::set_permissions(&self.root, std::fs::Permissions::from_mode(0o700))?;
                    report.mode_fixed = true;
                    tracing::warn!(
                        event = "home.mode_fixed",
                        "record folder was readable by others; set to 700"
                    );
                }
            }
            Err(_) => {
                std::fs::create_dir_all(&self.root)?;
                std::fs::set_permissions(&self.root, std::fs::Permissions::from_mode(0o700))?;
            }
        }
        for d in [self.run_dir(), self.exports(), self.imports()] {
            std::fs::create_dir_all(&d)?;
            std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700))?;
        }
        let marker = self.root.join(".metadata_never_index");
        if !marker.exists() {
            std::fs::write(&marker, b"")?;
            std::fs::set_permissions(&marker, std::fs::Permissions::from_mode(0o600))?;
        }
        report.spotlight_excluded = marker.exists();
        report.in_cloud_folder = in_cloud_folder(&self.root);
        report.filevault = filevault_on();
        Ok(report)
    }
}

fn own_uid() -> Result<u32> {
    // The uid of a file we just created is our own uid; avoids unsafe libc calls. One probe per
    // call: two threads that open records at once must not remove each other's probe.
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let probe = std::env::temp_dir().join(format!("cortex-uid-{}-{n}", std::process::id()));
    std::fs::write(&probe, b"")?;
    let uid = std::fs::metadata(&probe)?.uid();
    let _ = std::fs::remove_file(&probe);
    Ok(uid)
}

/// True if `p` (after resolving links) lies in iCloud Drive, a File Provider location or a
/// well-known sync folder (06 §6 "Setup-Checks").
#[must_use]
pub fn in_cloud_folder(p: &Path) -> bool {
    let real = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = real.to_string_lossy();
    [
        "/Library/Mobile Documents/",
        "/Library/CloudStorage/",
        "/Dropbox/",
        "/Google Drive/",
        "/OneDrive",
    ]
    .iter()
    .any(|needle| s.contains(needle))
}

/// `fdesetup status`: `Some(true)` if `FileVault` is on.
#[must_use]
pub fn filevault_on() -> Option<bool> {
    let out = std::process::Command::new("/usr/bin/fdesetup")
        .arg("status")
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    if s.contains("FileVault is On") {
        Some(true)
    } else if s.contains("FileVault is Off") {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_755_is_corrected_and_marker_written() {
        let t = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let root = t.path().join("home");
        std::fs::create_dir(&root).ok();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).ok();
        let h = Home::resolve(Some(&root)).ok();
        let r = h.as_ref().and_then(|h| h.prepare().ok());
        assert!(r
            .as_ref()
            .is_some_and(|r| r.mode_fixed && r.spotlight_excluded));
        let mode = std::fs::metadata(&root).map_or(0, |m| m.mode() & 0o777);
        assert_eq!(mode, 0o700);
    }

    #[test]
    fn v1_record_is_refused_and_untouched() {
        let t = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let root = t.path().to_path_buf();
        std::fs::write(root.join("db.key"), b"k").ok();
        std::fs::write(root.join("cortex.db"), b"v1").ok();
        let h = Home::resolve(Some(&root)).ok();
        assert!(h.as_ref().is_some_and(|h| h.prepare().is_err()));
        assert_eq!(
            std::fs::read(root.join("cortex.db")).ok().as_deref(),
            Some(b"v1".as_slice())
        );
        assert!(!root.join(".metadata_never_index").exists());
    }

    #[test]
    fn cloud_paths_detected() {
        assert!(in_cloud_folder(Path::new(
            "/Users/x/Library/Mobile Documents/com~apple~CloudDocs/CORTEX"
        )));
        assert!(in_cloud_folder(Path::new(
            "/Users/x/Library/CloudStorage/Dropbox/CORTEX"
        )));
        assert!(!in_cloud_folder(Path::new(
            "/Users/x/Library/Application Support/CORTEX"
        )));
    }
}

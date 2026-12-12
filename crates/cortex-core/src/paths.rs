//! The record folder (06 §6, 07 §1.2): `~/Library/Application Support/CORTEX` on the Mac,
//! `%APPDATA%\CORTEX` on Windows (D-104), or `CORTEX_HOME`. Only this user (mode 700, on Windows a
//! protected access list), owner check, no symlink, Spotlight marker, `FileVault` and cloud-folder
//! checks, and the guard that keeps a v1 prototype record untouched (D-014).

use crate::error::{Error, Result};
use cortex_sys::rights;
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
    /// `CORTEX_HOME` if set, else `~/Library/Application Support/CORTEX` (Mac) or
    /// `%APPDATA%\CORTEX` (Windows).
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
        Ok(Self {
            root: default_root()?,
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
            Ok(_) => {
                if !rights::mine(&self.root)? {
                    return Err(Error::Home(format!(
                        "{} belongs to another user",
                        self.root.display()
                    )));
                }
                if !rights::is_private(&self.root)? {
                    rights::private_dir(&self.root)?;
                    report.mode_fixed = true;
                    tracing::warn!(
                        event = "home.mode_fixed",
                        "record folder was readable by others; set to this user only"
                    );
                }
            }
            Err(_) => {
                std::fs::create_dir_all(&self.root)?;
                rights::private_dir(&self.root)?;
            }
        }
        for d in [self.run_dir(), self.exports(), self.imports()] {
            std::fs::create_dir_all(&d)?;
            rights::private_dir(&d)?;
        }
        let marker = self.root.join(".metadata_never_index");
        if !marker.exists() {
            std::fs::write(&marker, b"")?;
            rights::private_file(&marker)?;
        }
        report.spotlight_excluded = marker.exists();
        report.in_cloud_folder = in_cloud_folder(&self.root);
        report.filevault = filevault_on();
        Ok(report)
    }
}

/// The default record folder of this system.
fn default_root() -> Result<PathBuf> {
    #[cfg(windows)]
    {
        let appdata =
            std::env::var_os("APPDATA").ok_or_else(|| Error::Home("APPDATA is not set".into()))?;
        Ok(PathBuf::from(appdata).join(APP_DIR))
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var_os("HOME").ok_or_else(|| Error::Home("HOME is not set".into()))?;
        Ok(PathBuf::from(home)
            .join("Library/Application Support")
            .join(APP_DIR))
    }
}

/// True if `p` (after resolving links) lies in iCloud Drive, a File Provider location or a
/// well-known sync folder (06 §6 "Setup-Checks").
#[must_use]
pub fn in_cloud_folder(p: &Path) -> bool {
    let real = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = real.to_string_lossy().replace('\\', "/");
    [
        "/Library/Mobile Documents/",
        "/Library/CloudStorage/",
        "/Dropbox/",
        "/Google Drive/",
        "/OneDrive",
        "/iCloudDrive/",
    ]
    .iter()
    .any(|needle| s.contains(needle))
}

/// `fdesetup status`: `Some(true)` if `FileVault` is on (`None` on Windows: `BitLocker` is not
/// asked, D-104).
#[must_use]
pub fn filevault_on() -> Option<bool> {
    if cfg!(windows) {
        return None;
    }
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
        // a folder others can read: mode 755, on Windows the inherited access list of the temp folder
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).ok();
        }
        assert_eq!(rights::is_private(&root).ok(), Some(false));
        let h = Home::resolve(Some(&root)).ok();
        let r = h.as_ref().and_then(|h| h.prepare().ok());
        assert!(r
            .as_ref()
            .is_some_and(|r| r.mode_fixed && r.spotlight_excluded));
        assert_eq!(rights::is_private(&root).ok(), Some(true));
        assert_eq!(rights::is_private(&root.join("run")).ok(), Some(true));
        assert_eq!(rights::mode(&root).ok(), Some(0o700));
    }

    #[cfg(windows)]
    #[test]
    fn windows_default_folder_is_appdata() {
        if std::env::var_os("CORTEX_HOME").is_some() {
            return;
        }
        let h = Home::resolve(None).ok();
        let want = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("CORTEX"));
        assert_eq!(h.map(|h| h.root().to_path_buf()), want);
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
        assert!(in_cloud_folder(Path::new(r"C:\Users\x\OneDrive\CORTEX")));
        assert!(!in_cloud_folder(Path::new(
            r"C:\Users\x\AppData\Roaming\CORTEX"
        )));
    }
}

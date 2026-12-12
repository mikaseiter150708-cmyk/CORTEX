//! Keys (06 §6): a 32-byte master key MK in the macOS keychain — on Windows a generic credential
//! of Windows Credential Manager, kept by the system for this user (D-104); the database key is
//! derived with HKDF-SHA256 (`info = cortex/db/<epoch>`). Development and tests can use a key file
//! instead (`CORTEX_KEY_SOURCE=file`, D-018), never the default.

use crate::error::{Error, Result};
use crate::paths::Home;
use cortex_sys::rights;
use sha2::Sha256;

/// Keychain service of the master key.
pub const KEYCHAIN_SERVICE: &str = "app.cortex.master-key";
/// Current database key epoch.
pub const DB_EPOCH: u32 = 1;

/// Where the master key lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySource {
    /// macOS keychain (account = the record folder path); on Windows Credential Manager
    /// (target `app.cortex.master-key:<record folder>`).
    Keychain,
    /// `<home>/dev.key`, mode 600 (development and tests only).
    File,
}

impl KeySource {
    /// From `CORTEX_KEY_SOURCE` (`file`), default keychain.
    #[must_use]
    pub fn from_env() -> Self {
        match std::env::var("CORTEX_KEY_SOURCE").as_deref() {
            Ok("file") => Self::File,
            _ => Self::Keychain,
        }
    }
}

fn random32() -> [u8; 32] {
    use rand::RngCore;
    let mut k = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut k);
    k
}

/// Load the master key, creating it on first use. A record in strict mode (06 §6) has no plain
/// master key: this answers [`Error::Locked`] and never creates a new one.
pub fn master_key(home: &Home, source: &KeySource) -> Result<[u8; 32]> {
    if crate::lock::is_strict(home.root()) {
        return Err(Error::Locked);
    }
    match source {
        KeySource::File => file_key(home),
        KeySource::Keychain => keychain_key(&home.root().to_string_lossy()),
    }
}

/// Load the master key without ever creating one (read-only tools, spec 23 §4).
pub fn existing_master_key(home: &Home, source: &KeySource) -> Result<[u8; 32]> {
    if crate::lock::is_strict(home.root()) {
        return Err(Error::Locked);
    }
    match source {
        KeySource::File => {
            let s = std::fs::read_to_string(home.root().join("dev.key"))?;
            let v =
                hex::decode(s.trim()).map_err(|_| Error::Keychain("dev.key is not hex".into()))?;
            v.try_into()
                .map_err(|_| Error::Keychain("dev.key has the wrong length".into()))
        }
        KeySource::Keychain => existing_keychain_key(&home.root().to_string_lossy()),
    }
}

#[cfg(target_os = "macos")]
fn existing_keychain_key(account: &str) -> Result<[u8; 32]> {
    security_framework::passwords::get_generic_password(KEYCHAIN_SERVICE, account)
        .map_err(|e| Error::Keychain(e.to_string()))?
        .try_into()
        .map_err(|_| Error::Keychain("stored master key has the wrong length".into()))
}

#[cfg(windows)]
fn existing_keychain_key(account: &str) -> Result<[u8; 32]> {
    cortex_sys::win::cred_read(&cred_target(account))
        .map_err(|e| Error::Keychain(e.to_string()))?
        .ok_or_else(|| Error::Keychain("no master key in Credential Manager".into()))?
        .try_into()
        .map_err(|_| Error::Keychain("stored master key has the wrong length".into()))
}

/// The Credential Manager target of a record's master key (Windows).
#[cfg(windows)]
fn cred_target(account: &str) -> String {
    format!("{KEYCHAIN_SERVICE}:{account}")
}

#[cfg(not(any(target_os = "macos", windows)))]
fn existing_keychain_key(_account: &str) -> Result<[u8; 32]> {
    Err(Error::Keychain("no keychain on this system".into()))
}

fn file_key(home: &Home) -> Result<[u8; 32]> {
    let p = home.root().join("dev.key");
    if let Ok(s) = std::fs::read_to_string(&p) {
        let v = hex::decode(s.trim()).map_err(|_| Error::Keychain("dev.key is not hex".into()))?;
        return v
            .try_into()
            .map_err(|_| Error::Keychain("dev.key has the wrong length".into()));
    }
    let k = random32();
    std::fs::write(&p, hex::encode(k))?;
    rights::private_file(&p)?;
    Ok(k)
}

#[cfg(target_os = "macos")]
fn keychain_key(account: &str) -> Result<[u8; 32]> {
    use security_framework::passwords::{get_generic_password, set_generic_password};
    match get_generic_password(KEYCHAIN_SERVICE, account) {
        Ok(v) => v
            .try_into()
            .map_err(|_| Error::Keychain("stored master key has the wrong length".into())),
        Err(e) if e.code() == -25300 => {
            // errSecItemNotFound: first start
            let k = random32();
            set_generic_password(KEYCHAIN_SERVICE, account, &k)
                .map_err(|e| Error::Keychain(e.to_string()))?;
            Ok(k)
        }
        Err(e) => Err(Error::Keychain(e.to_string())),
    }
}

#[cfg(windows)]
fn keychain_key(account: &str) -> Result<[u8; 32]> {
    match cortex_sys::win::cred_read(&cred_target(account)) {
        Ok(Some(v)) => v
            .try_into()
            .map_err(|_| Error::Keychain("stored master key has the wrong length".into())),
        Ok(None) => {
            // first start
            let k = random32();
            keychain_store(account, &k)?;
            Ok(k)
        }
        Err(e) => Err(Error::Keychain(e.to_string())),
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn keychain_key(_account: &str) -> Result<[u8; 32]> {
    Err(Error::Keychain(
        "no keychain on this platform; set CORTEX_KEY_SOURCE=file".into(),
    ))
}

/// Stores the plain master key again (strict mode turned off, 06 §6).
pub fn store_plain(home: &Home, source: &KeySource, mk: &[u8; 32]) -> Result<()> {
    match source {
        KeySource::File => {
            let p = home.root().join("dev.key");
            std::fs::write(&p, hex::encode(mk))?;
            rights::private_file(&p)?;
            Ok(())
        }
        KeySource::Keychain => keychain_store(&home.root().to_string_lossy(), mk),
    }
}

/// Removes the plain master key (strict mode turned on, 06 §6): from then on only the wrappings
/// of the lock give it back.
pub fn remove_plain(home: &Home, source: &KeySource) -> Result<()> {
    match source {
        KeySource::File => match std::fs::remove_file(home.root().join("dev.key")) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        },
        KeySource::Keychain => keychain_remove(&home.root().to_string_lossy()),
    }
}

#[cfg(target_os = "macos")]
fn keychain_store(account: &str, mk: &[u8; 32]) -> Result<()> {
    use security_framework::passwords::set_generic_password;
    set_generic_password(KEYCHAIN_SERVICE, account, mk).map_err(|e| Error::Keychain(e.to_string()))
}

#[cfg(windows)]
fn keychain_store(account: &str, mk: &[u8; 32]) -> Result<()> {
    cortex_sys::win::cred_write(&cred_target(account), cortex_sys::win::CRED_USER, mk)
        .map_err(|e| Error::Keychain(e.to_string()))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn keychain_store(_account: &str, _mk: &[u8; 32]) -> Result<()> {
    Err(Error::Keychain("no keychain on this platform".into()))
}

#[cfg(target_os = "macos")]
fn keychain_remove(account: &str) -> Result<()> {
    match security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, account) {
        Ok(()) => Ok(()),
        Err(e) if e.code() == -25300 => Ok(()),
        Err(e) => Err(Error::Keychain(e.to_string())),
    }
}

#[cfg(windows)]
fn keychain_remove(account: &str) -> Result<()> {
    cortex_sys::win::cred_delete(&cred_target(account)).map_err(|e| Error::Keychain(e.to_string()))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn keychain_remove(_account: &str) -> Result<()> {
    Ok(())
}

/// Remove a keychain item (tests and `cortex reset` only).
#[cfg(target_os = "macos")]
pub fn delete_keychain_key(account: &str) -> Result<()> {
    security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, account)
        .map_err(|e| Error::Keychain(e.to_string()))
}

/// `K_db = HKDF-SHA256(MK, info = "cortex/db/<epoch>")`.
#[must_use]
pub fn db_key(master: &[u8; 32], epoch: u32) -> [u8; 32] {
    let hk = hkdf::Hkdf::<Sha256>::new(None, master);
    let mut out = [0u8; 32];
    // 32 bytes are always a valid HKDF-SHA256 output length.
    let _ = hk.expand(format!("cortex/db/{epoch}").as_bytes(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derivation_is_stable_and_epoch_bound() {
        let mk = [7u8; 32];
        assert_eq!(db_key(&mk, 1), db_key(&mk, 1));
        assert_ne!(db_key(&mk, 1), db_key(&mk, 2));
        assert_ne!(db_key(&mk, 1), mk);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keychain_round_trip() {
        let account = format!("cortex-test-{}", crate::ids::new_id("tst"));
        let a = keychain_key(&account);
        let b = keychain_key(&account);
        let _ = delete_keychain_key(&account);
        match (a, b) {
            (Ok(a), Ok(b)) => assert_eq!(a, b, "second read returns the stored key"),
            // A locked or unavailable keychain (CI without login session) is not a failure of the code.
            (Err(e), _) | (_, Err(e)) => assert!(e.to_string().contains("keychain"), "{e}"),
        }
    }

    #[cfg(windows)]
    #[test]
    fn credential_manager_round_trip() {
        let account = format!("cortex-test-{}", crate::ids::new_id("tst"));
        let a = keychain_key(&account);
        let b = existing_keychain_key(&account);
        let _ = keychain_remove(&account);
        let gone = existing_keychain_key(&account);
        match (a, b) {
            (Ok(a), Ok(b)) => {
                assert_eq!(a, b, "second read returns the stored key");
                assert!(gone.is_err(), "removed");
            }
            // a runner without a logon session has no credential store (ERROR_NO_SUCH_LOGON_SESSION)
            (Err(e), _) | (_, Err(e)) => assert!(e.to_string().contains("1312"), "{e}"),
        }
    }
}

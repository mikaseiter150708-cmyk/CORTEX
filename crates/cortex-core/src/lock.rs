//! The local lock (06 §6 "Touch-ID-Sperre", 21 §5): the profile, the password and recovery-key
//! wrappings of the master key, the Touch-ID wrapping, failures with a cool-down, and the two modes.
//!
//! Files in the record folder, both mode 600:
//!
//! * `profile.json` — `username`, `display_name`, `touch_id`, `created_at`. Nothing secret: it is
//!   read before the record is unlocked, to fill in the name. Its existence switches the lock on.
//! * `lock.json` — the wrappings (XChaCha20-Poly1305 over the 32-byte master key), the KDF
//!   parameters, the mode, `login_at_start`, the failure count and the cool-down. The wrapping keys
//!   are never stored: the password key comes from Argon2id (t = 3, p = 4, m = 64 MiB, 16-byte salt),
//!   the recovery key is 256 bits of randomness shown once as 24 words, the Touch-ID key lives in the
//!   keychain of the app shell behind the finger.
//!
//! A record without `profile.json` opens as before (development, tests, the demo record) and is
//! never locked. In **standard** mode the master key also stays in the keychain (or `dev.key`), so
//! the service keeps capturing while the window is locked; the lock guards what leaves the service.
//! In **strict** mode the plain master key is removed: only the wrappings can give it back, so the
//! service cannot open the record before an unlock.

use crate::error::{Error, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// `profile.json`
pub const PROFILE_FILE: &str = "profile.json";
/// `lock.json`
pub const LOCK_FILE: &str = "lock.json";
/// Failures before the cool-down starts (06 §6).
pub const FREE_TRIES: u32 = 5;
/// First cool-down, doubled with every further failure …
pub const COOLDOWN_FIRST_MS: i64 = 30_000;
/// … up to 15 minutes.
pub const COOLDOWN_MAX_MS: i64 = 15 * 60_000;
/// Shortest password (21 §5).
pub const MIN_PASSWORD: usize = 8;
/// Longest password and username accepted (bytes).
pub const MAX_INPUT: usize = 1024;

/// A secret key of 32 bytes that is wiped when dropped.
pub type Key = Zeroizing<[u8; 32]>;

/// The profile: what may be read before the record is unlocked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Sign-in name (compared without case).
    pub username: String,
    /// Shown in `Welcome, {display_name}`.
    pub display_name: String,
    /// Touch ID is wanted for this record.
    pub touch_id: bool,
    /// ms since the epoch.
    pub created_at: i64,
}

/// Standard or strict (06 §6, `security.lock_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The master key stays in the keychain; the lock guards the doors of the service.
    #[default]
    Standard,
    /// Only the wrappings hold the master key.
    Strict,
}

impl Mode {
    /// `standard` / `strict`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Strict => "strict",
        }
    }
}

/// Argon2id parameters, stored with the wrapping so that they can be raised later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kdf {
    /// Passes.
    pub t: u32,
    /// Lanes.
    pub p: u32,
    /// Memory in KiB.
    pub m_kib: u32,
}

/// 06 §6: t = 3, p = 4, m = 64 MiB.
pub const KDF: Kdf = Kdf {
    t: 3,
    p: 4,
    m_kib: 64 * 1024,
};

/// One wrapping of the master key.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Wrapped {
    /// hex, 16 bytes (password only)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    salt: Option<String>,
    /// hex, 24 bytes
    nonce: String,
    /// hex, 32 + 16 bytes
    ct: String,
}

/// `lock.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct LockFile {
    v: u32,
    mode: Mode,
    kdf: Kdf,
    password: Wrapped,
    recovery: Wrapped,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    touch_id: Option<Wrapped>,
    #[serde(default = "yes")]
    login_at_start: bool,
    #[serde(default = "yes")]
    touch_id_auto_prompt: bool,
    #[serde(default = "full")]
    start_film: String,
    #[serde(default)]
    failures: u32,
    #[serde(default)]
    cooldown_until: Option<i64>,
}

fn yes() -> bool {
    true
}

fn full() -> String {
    "full".into()
}

/// The values of `start.film` (21 §1).
pub const START_FILMS: [&str; 3] = ["full", "short", "off"];

/// Why an unlock was refused. The text is the same for a wrong name and a wrong password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Name, password, recovery key or Touch-ID key do not match.
    BadCredentials,
    /// Too many failures: no try before this time (ms).
    Cooldown(i64),
    /// No profile on this record.
    NoProfile,
}

/// What [`create`] gives back: the profile and the recovery key, shown once.
#[derive(Debug)]
pub struct Created {
    /// The new profile.
    pub profile: Profile,
    /// 24 words; never stored.
    pub recovery_key: Zeroizing<String>,
}

/// Public view of the lock for `GET /api/lock`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// `None` before the first start.
    pub profile: Option<Profile>,
    /// Standard or strict.
    pub mode: Mode,
    /// `security.login_at_start`.
    pub login_at_start: bool,
    /// A Touch-ID wrapping exists.
    pub touch_id_enrolled: bool,
    /// `security.touch_id_auto_prompt`
    pub touch_id_auto_prompt: bool,
    /// `start.film`: `full`, `short` or `off`
    pub start_film: String,
    /// Failures since the last success.
    pub failures: u32,
    /// No try before this time.
    pub cooldown_until: Option<i64>,
}

fn profile_path(home: &Path) -> PathBuf {
    home.join(PROFILE_FILE)
}

fn lock_path(home: &Path) -> PathBuf {
    home.join(LOCK_FILE)
}

/// Writes a file of mode 600 in one step (temporary file, then rename).
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    {
        use std::io::Write as _;
        let mut o = std::fs::OpenOptions::new();
        o.create(true).truncate(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    cortex_sys::rights::private_file(&tmp)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn read_lock(home: &Path) -> Result<Option<LockFile>> {
    match std::fs::read(lock_path(home)) {
        Ok(b) => Ok(Some(serde_json::from_slice(&b)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn write_lock(home: &Path, l: &LockFile) -> Result<()> {
    write_private(&lock_path(home), &serde_json::to_vec_pretty(l)?)
}

/// The profile, if the lock is set up on this record. A `profile.json` without its `lock.json`
/// (a create that stopped half-way) does not count.
pub fn profile(home: &Path) -> Result<Option<Profile>> {
    if !lock_path(home).exists() {
        return Ok(None);
    }
    match std::fs::read(profile_path(home)) {
        Ok(b) => Ok(Some(serde_json::from_slice(&b)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// True when the lock is set up on this record.
#[must_use]
pub fn active(home: &Path) -> bool {
    matches!(profile(home), Ok(Some(_)))
}

/// True when the record is in strict mode: the plain master key is gone.
#[must_use]
pub fn is_strict(home: &Path) -> bool {
    active(home) && matches!(read_lock(home), Ok(Some(l)) if l.mode == Mode::Strict)
}

/// What the lock looks like from outside.
pub fn info(home: &Path) -> Result<Info> {
    let profile = profile(home)?;
    let l = if profile.is_some() {
        read_lock(home)?
    } else {
        None
    };
    Ok(match l {
        Some(l) => Info {
            profile,
            mode: l.mode,
            login_at_start: l.mode == Mode::Strict || l.login_at_start,
            touch_id_enrolled: l.touch_id.is_some(),
            touch_id_auto_prompt: l.touch_id_auto_prompt,
            start_film: l.start_film,
            failures: l.failures,
            cooldown_until: l.cooldown_until,
        },
        None => Info {
            profile: None,
            mode: Mode::Standard,
            login_at_start: true,
            touch_id_enrolled: false,
            touch_id_auto_prompt: true,
            start_film: full(),
            failures: 0,
            cooldown_until: None,
        },
    })
}

fn random<const N: usize>() -> [u8; N] {
    use rand::RngCore;
    let mut b = [0u8; N];
    rand::rngs::OsRng.fill_bytes(&mut b);
    b
}

fn name_key(username: &str) -> String {
    username.trim().to_lowercase()
}

/// Checks a sign-in name: 1–64 characters, no control characters, not only spaces.
fn check_username(username: &str) -> Result<()> {
    let t = username.trim();
    if t.is_empty() || t.chars().count() > 64 || t.chars().any(char::is_control) {
        return Err(Error::Invalid(
            "the name needs 1 to 64 characters and no control characters".into(),
        ));
    }
    Ok(())
}

fn check_password(password: &str) -> Result<()> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(Error::Invalid(format!(
            "the password needs at least {MIN_PASSWORD} characters"
        )));
    }
    if password.len() > MAX_INPUT {
        return Err(Error::Invalid("the password is too long".into()));
    }
    Ok(())
}

/// The display name a new profile starts with: the name with a capital first letter.
#[must_use]
pub fn default_display_name(username: &str) -> String {
    let t = username.trim();
    let mut c = t.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_uppercase().chain(c).collect::<String>()
    })
}

/// Argon2id over the password (06 §6). The 64 MiB are given back (and wiped) at once.
fn password_key(password: &[u8], salt: &[u8], kdf: Kdf) -> Result<Key> {
    let params = Params::new(kdf.m_kib, kdf.t, kdf.p, Some(32))
        .map_err(|e| Error::Invalid(format!("kdf: {e}")))?;
    let a = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    a.hash_password_into(password, salt, out.as_mut())
        .map_err(|e| Error::Invalid(format!("kdf: {e}")))?;
    Ok(out)
}

/// Key of the recovery wrapping: HKDF-SHA256 over the 256 random bits (no slow KDF is needed).
fn recovery_wrap_key(entropy: &[u8]) -> Key {
    let hk = hkdf::Hkdf::<Sha256>::new(None, entropy);
    let mut out = Zeroizing::new([0u8; 32]);
    // 32 bytes are always a valid HKDF-SHA256 output length.
    let _ = hk.expand(b"cortex/wrap/recovery/v1", out.as_mut());
    out
}

fn aad(kind: &str, username: &str) -> Vec<u8> {
    let mut a = format!("cortex:wrap:{kind}:v1").into_bytes();
    a.push(0);
    a.extend_from_slice(name_key(username).as_bytes());
    a
}

fn seal(kek: &[u8; 32], mk: &[u8; 32], aad: &[u8], salt: Option<[u8; 16]>) -> Result<Wrapped> {
    let nonce: [u8; 24] = random();
    let ct = XChaCha20Poly1305::new(kek.into())
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: mk, aad })
        .map_err(|_| Error::Invalid("wrap failed".into()))?;
    Ok(Wrapped {
        salt: salt.map(hex::encode),
        nonce: hex::encode(nonce),
        ct: hex::encode(ct),
    })
}

/// `None` when the key does not open the wrapping.
fn open(kek: &[u8; 32], w: &Wrapped, aad: &[u8]) -> Option<Key> {
    let nonce = hex::decode(&w.nonce).ok().filter(|n| n.len() == 24)?;
    let ct = hex::decode(&w.ct).ok()?;
    let pt = Zeroizing::new(
        XChaCha20Poly1305::new(kek.into())
            .decrypt(XNonce::from_slice(&nonce), Payload { msg: &ct, aad })
            .ok()?,
    );
    let mut mk = Zeroizing::new([0u8; 32]);
    if pt.len() != 32 {
        return None;
    }
    mk.copy_from_slice(&pt);
    Some(mk)
}

fn wrap_password(mk: &[u8; 32], username: &str, password: &str, kdf: Kdf) -> Result<Wrapped> {
    let salt: [u8; 16] = random();
    let kek = password_key(password.as_bytes(), &salt, kdf)?;
    seal(&kek, mk, &aad("password", username), Some(salt))
}

/// The recovery key as text: 24 English words (BIP-39 word list, 256 bits plus a checksum).
fn recovery_words(entropy: &[u8; 32]) -> Result<Zeroizing<String>> {
    let m = bip39::Mnemonic::from_entropy(entropy)
        .map_err(|e| Error::Invalid(format!("recovery key: {e}")))?;
    Ok(Zeroizing::new(m.to_string()))
}

/// The 256 bits of a recovery key typed back (case, spaces, dashes and line breaks are ignored).
fn recovery_entropy(text: &str) -> Option<Zeroizing<Vec<u8>>> {
    let norm = Zeroizing::new(
        text.split(|c: char| c.is_whitespace() || c == '-' || c == ',')
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join(" "),
    );
    let m = bip39::Mnemonic::parse_in_normalized(bip39::Language::English, &norm).ok()?;
    let e = Zeroizing::new(m.to_entropy());
    (e.len() == 32).then_some(e)
}

/// Sets the lock up on a record (21 §5 "Create your cortex"): the password and recovery
/// wrappings of `mk`, then the profile. Refused when a profile exists.
pub fn create(
    home: &Path,
    mk: &[u8; 32],
    username: &str,
    password: &str,
    touch_id: bool,
    now: i64,
) -> Result<Created> {
    if profile(home)?.is_some() {
        return Err(Error::Invalid("profile_exists".into()));
    }
    check_username(username)?;
    check_password(password)?;
    let entropy = Zeroizing::new(random::<32>());
    let words = recovery_words(&entropy)?;
    let l = LockFile {
        v: 1,
        mode: Mode::Standard,
        kdf: KDF,
        password: wrap_password(mk, username, password, KDF)?,
        recovery: seal(
            &recovery_wrap_key(entropy.as_ref()),
            mk,
            &aad("recovery", ""),
            None,
        )?,
        touch_id: None,
        login_at_start: true,
        touch_id_auto_prompt: true,
        start_film: full(),
        failures: 0,
        cooldown_until: None,
    };
    write_lock(home, &l)?;
    let p = Profile {
        username: username.trim().to_string(),
        display_name: default_display_name(username),
        touch_id,
        created_at: now,
    };
    write_private(&profile_path(home), &serde_json::to_vec_pretty(&p)?)?;
    Ok(Created {
        profile: p,
        recovery_key: words,
    })
}

fn need(home: &Path) -> Result<(Profile, LockFile)> {
    match (profile(home)?, read_lock(home)?) {
        (Some(p), Some(l)) => Ok((p, l)),
        _ => Err(Error::NotFound("profile".into())),
    }
}

/// The cool-down after `failures` failures: none before the fifth, then 30 s doubling up to 15 min.
#[must_use]
pub fn cooldown_ms(failures: u32) -> Option<i64> {
    if failures < FREE_TRIES {
        return None;
    }
    let steps = (failures - FREE_TRIES).min(10);
    Some((COOLDOWN_FIRST_MS << steps).min(COOLDOWN_MAX_MS))
}

/// Refuses while a cool-down runs (checked before any key is derived).
fn check_cooldown(l: &LockFile, now: i64) -> std::result::Result<(), Refused> {
    match l.cooldown_until {
        Some(until) if until > now => Err(Refused::Cooldown(until)),
        _ => Ok(()),
    }
}

fn record_failure(home: &Path, l: &mut LockFile, now: i64) -> Refused {
    l.failures = l.failures.saturating_add(1);
    l.cooldown_until = cooldown_ms(l.failures).map(|ms| now + ms);
    // a failure that cannot be written still answers as a failure
    if write_lock(home, l).is_err() {
        tracing::warn!(event = "lock.failure_not_saved");
    }
    match l.cooldown_until {
        Some(until) => Refused::Cooldown(until),
        None => Refused::BadCredentials,
    }
}

fn record_success(home: &Path, l: &mut LockFile) -> Result<()> {
    if l.failures != 0 || l.cooldown_until.is_some() {
        l.failures = 0;
        l.cooldown_until = None;
        write_lock(home, l)?;
    }
    Ok(())
}

/// Outcome of an unlock: the master key, or why not.
pub type Unlock = std::result::Result<Key, Refused>;

/// Unlock with name and password. The name is compared without case and in constant time; a wrong
/// name and a wrong password take the same time and give the same answer.
pub fn unlock_password(home: &Path, username: &str, password: &str, now: i64) -> Result<Unlock> {
    let Ok((p, mut l)) = need(home) else {
        return Ok(Err(Refused::NoProfile));
    };
    if let Err(r) = check_cooldown(&l, now) {
        return Ok(Err(r));
    }
    if username.len() > MAX_INPUT || password.len() > MAX_INPUT {
        return Ok(Err(record_failure(home, &mut l, now)));
    }
    let given = Sha256::digest(name_key(username).as_bytes());
    let known = Sha256::digest(name_key(&p.username).as_bytes());
    let name_ok: bool = given.ct_eq(&known).into();
    let salt = l
        .password
        .salt
        .as_deref()
        .and_then(|s| hex::decode(s).ok())
        .unwrap_or_default();
    // always derived, also for a wrong name: the time does not tell which part was wrong
    let kek = password_key(password.as_bytes(), &salt, l.kdf)?;
    let mk = open(&kek, &l.password, &aad("password", &p.username));
    match mk {
        Some(mk) if name_ok => {
            record_success(home, &mut l)?;
            Ok(Ok(mk))
        }
        _ => Ok(Err(record_failure(home, &mut l, now))),
    }
}

/// Unlock with the recovery key (21 §5 "Forgot password?", the only way in strict mode). Counts
/// towards the cool-down like a password.
pub fn unlock_recovery(home: &Path, recovery_key: &str, now: i64) -> Result<Unlock> {
    let Ok((_, mut l)) = need(home) else {
        return Ok(Err(Refused::NoProfile));
    };
    if let Err(r) = check_cooldown(&l, now) {
        return Ok(Err(r));
    }
    let mk = recovery_entropy(recovery_key)
        .and_then(|e| open(&recovery_wrap_key(&e), &l.recovery, &aad("recovery", "")));
    match mk {
        Some(mk) => {
            record_success(home, &mut l)?;
            Ok(Ok(mk))
        }
        None => Ok(Err(record_failure(home, &mut l, now))),
    }
}

/// Checks a password against the profile without unlocking anything (a fresh confirmation for a
/// setting). Counts towards the cool-down.
pub fn check(home: &Path, password: &str, now: i64) -> Result<Unlock> {
    let Some(p) = profile(home)? else {
        return Ok(Err(Refused::NoProfile));
    };
    unlock_password(home, &p.username, password, now)
}

/// A new password for the profile (after the recovery key or the owner check). `mk` must be the
/// record's master key: it is checked against the recovery wrapping's partner, the password
/// wrapping is replaced, failures are cleared.
pub fn set_password(home: &Path, mk: &[u8; 32], new_password: &str) -> Result<()> {
    check_password(new_password)?;
    let (p, mut l) = need(home)?;
    l.password = wrap_password(mk, &p.username, new_password, l.kdf)?;
    l.failures = 0;
    l.cooldown_until = None;
    write_lock(home, &l)
}

/// A new Touch-ID key: 32 random bytes that wrap `mk`. The shell keeps the key in the keychain
/// behind the finger; the service keeps only the wrapping.
pub fn enroll_touch_id(home: &Path, mk: &[u8; 32]) -> Result<Key> {
    let (p, mut l) = need(home)?;
    let t = Zeroizing::new(random::<32>());
    l.touch_id = Some(seal(&t, mk, &aad("touch_id", &p.username), None)?);
    write_lock(home, &l)?;
    Ok(t)
}

/// Unlock with the Touch-ID key the shell read from the keychain after the finger.
pub fn unlock_touch_id(home: &Path, key: &[u8], now: i64) -> Result<Unlock> {
    let Ok((p, mut l)) = need(home) else {
        return Ok(Err(Refused::NoProfile));
    };
    if let Err(r) = check_cooldown(&l, now) {
        return Ok(Err(r));
    }
    let Some(w) = l.touch_id.clone() else {
        return Ok(Err(Refused::BadCredentials));
    };
    let Ok(k) = <[u8; 32]>::try_from(key) else {
        return Ok(Err(Refused::BadCredentials));
    };
    let k = Zeroizing::new(k);
    match open(&k, &w, &aad("touch_id", &p.username)) {
        Some(mk) => {
            record_success(home, &mut l)?;
            Ok(Ok(mk))
        }
        // a stale key (the wrapping was replaced) is not a guess: no failure is counted
        None => Ok(Err(Refused::BadCredentials)),
    }
}

/// Touch ID off: the wrapping goes, the profile flag goes.
pub fn disable_touch_id(home: &Path) -> Result<()> {
    let (mut p, mut l) = need(home)?;
    l.touch_id = None;
    write_lock(home, &l)?;
    p.touch_id = false;
    write_private(&profile_path(home), &serde_json::to_vec_pretty(&p)?)
}

/// Changes of the profile and the lock settings (21 §9). The caller checks who may change what.
#[derive(Debug, Default, Clone)]
pub struct Change {
    /// `security.login_at_start`
    pub login_at_start: Option<bool>,
    /// `security.touch_id`
    pub touch_id: Option<bool>,
    /// `security.touch_id_auto_prompt`
    pub touch_id_auto_prompt: Option<bool>,
    /// `start.film`
    pub start_film: Option<String>,
    /// `profile.display_name`
    pub display_name: Option<String>,
    /// `security.lock_mode`
    pub mode: Option<Mode>,
}

/// Writes a [`Change`]. Strict mode keeps the sign-in at start on.
pub fn apply(home: &Path, c: &Change) -> Result<()> {
    let (mut p, mut l) = need(home)?;
    if let Some(m) = c.mode {
        l.mode = m;
    }
    if let Some(on) = c.login_at_start {
        if !on && l.mode == Mode::Strict {
            return Err(Error::Invalid(
                "strict mode keeps the sign-in at start".into(),
            ));
        }
        l.login_at_start = on;
    }
    if l.mode == Mode::Strict {
        l.login_at_start = true;
    }
    if let Some(on) = c.touch_id {
        p.touch_id = on;
        if !on {
            l.touch_id = None;
        }
    }
    if let Some(on) = c.touch_id_auto_prompt {
        l.touch_id_auto_prompt = on;
    }
    if let Some(f) = &c.start_film {
        if !START_FILMS.contains(&f.as_str()) {
            return Err(Error::Invalid(
                "start_film must be full, short or off".into(),
            ));
        }
        l.start_film.clone_from(f);
    }
    if let Some(d) = &c.display_name {
        let d = d.trim();
        if d.is_empty() || d.chars().count() > 64 || d.chars().any(char::is_control) {
            return Err(Error::Invalid(
                "the display name needs 1 to 64 characters".into(),
            ));
        }
        p.display_name = d.to_string();
    }
    write_lock(home, &l)?;
    write_private(&profile_path(home), &serde_json::to_vec_pretty(&p)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_796_115_600_000;

    fn setup() -> (tempfile::TempDir, [u8; 32], Created) {
        let dir = tempfile::tempdir().unwrap();
        let mk = [9u8; 32];
        let c = create(dir.path(), &mk, "Lena", "correct horse", true, NOW).unwrap();
        (dir, mk, c)
    }

    fn mode_of(p: &Path) -> u32 {
        cortex_sys::rights::mode(p).unwrap()
    }

    #[test]
    fn create_writes_a_profile_without_secrets_and_a_private_lock_file() {
        let (dir, mk, c) = setup();
        assert_eq!(c.profile.username, "Lena");
        assert_eq!(c.profile.display_name, "Lena");
        assert!(c.profile.touch_id);
        // only this user (mode 600; on Windows a protected access list, D-104)
        assert_eq!(mode_of(&dir.path().join(PROFILE_FILE)) & 0o077, 0);
        assert_eq!(mode_of(&dir.path().join(LOCK_FILE)) & 0o077, 0);
        #[cfg(unix)]
        assert_eq!(mode_of(&dir.path().join(LOCK_FILE)), 0o600);
        let text = std::fs::read_to_string(dir.path().join(PROFILE_FILE)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["username", "display_name", "touch_id", "created_at"]);
        // neither the password, nor the key, nor the recovery words are written anywhere
        for f in [PROFILE_FILE, LOCK_FILE] {
            let b = std::fs::read(dir.path().join(f)).unwrap();
            let s = String::from_utf8_lossy(&b);
            assert!(!s.contains("correct horse"));
            assert!(!s.contains(&hex::encode(mk)));
            let first = c.recovery_key.split(' ').next().unwrap();
            assert!(!s.contains(&format!("\"{first}")));
        }
        assert_eq!(c.recovery_key.split(' ').count(), 24);
        // a second create is refused
        assert!(create(dir.path(), &mk, "x", "another password", false, NOW).is_err());
    }

    #[test]
    fn the_kdf_is_argon2id_with_the_parameters_of_spec_06() {
        let (dir, _, _) = setup();
        let l = read_lock(dir.path()).unwrap().unwrap();
        assert_eq!(
            l.kdf,
            Kdf {
                t: 3,
                p: 4,
                m_kib: 65_536
            }
        );
        assert_eq!(hex::decode(l.password.salt.unwrap()).unwrap().len(), 16);
        assert_eq!(hex::decode(l.password.nonce).unwrap().len(), 24);
    }

    #[test]
    fn the_right_password_gives_the_master_key_back_and_the_name_ignores_case() {
        let (dir, mk, _) = setup();
        let k = unlock_password(dir.path(), "lena", "correct horse", NOW)
            .unwrap()
            .unwrap();
        assert_eq!(*k, mk);
        let k = unlock_password(dir.path(), " LENA ", "correct horse", NOW)
            .unwrap()
            .unwrap();
        assert_eq!(*k, mk);
    }

    #[test]
    fn a_wrong_name_and_a_wrong_password_give_the_same_answer() {
        let (dir, _, _) = setup();
        let a = unlock_password(dir.path(), "lena", "wrong horse", NOW).unwrap();
        let b = unlock_password(dir.path(), "mika", "correct horse", NOW).unwrap();
        assert_eq!(a, Err(Refused::BadCredentials));
        assert_eq!(b, Err(Refused::BadCredentials));
        assert_eq!(info(dir.path()).unwrap().failures, 2);
    }

    #[test]
    fn five_failures_start_a_cooldown_that_grows_to_fifteen_minutes_and_survives_a_restart() {
        assert_eq!(cooldown_ms(4), None);
        assert_eq!(cooldown_ms(5), Some(30_000));
        assert_eq!(cooldown_ms(6), Some(60_000));
        assert_eq!(cooldown_ms(9), Some(480_000));
        assert_eq!(cooldown_ms(10), Some(900_000));
        assert_eq!(cooldown_ms(40), Some(900_000));
        let (dir, mk, _) = setup();
        for _ in 0..4 {
            assert_eq!(
                unlock_password(dir.path(), "lena", "nope nope", NOW).unwrap(),
                Err(Refused::BadCredentials)
            );
        }
        assert_eq!(
            unlock_password(dir.path(), "lena", "nope nope", NOW).unwrap(),
            Err(Refused::Cooldown(NOW + 30_000))
        );
        // the cool-down is in the file: a new process sees it, even the right password waits
        assert_eq!(info(dir.path()).unwrap().cooldown_until, Some(NOW + 30_000));
        assert_eq!(
            unlock_password(dir.path(), "lena", "correct horse", NOW + 1_000).unwrap(),
            Err(Refused::Cooldown(NOW + 30_000))
        );
        // after it: one more failure doubles it, a success clears everything
        assert_eq!(
            unlock_password(dir.path(), "lena", "nope nope", NOW + 31_000).unwrap(),
            Err(Refused::Cooldown(NOW + 31_000 + 60_000))
        );
        let k = unlock_password(dir.path(), "lena", "correct horse", NOW + 100_000)
            .unwrap()
            .unwrap();
        assert_eq!(*k, mk);
        let i = info(dir.path()).unwrap();
        assert_eq!((i.failures, i.cooldown_until), (0, None));
    }

    #[test]
    fn the_recovery_key_opens_the_record_and_a_new_password_can_be_set() {
        let (dir, mk, c) = setup();
        let typed = c.recovery_key.to_uppercase().replace(' ', "\n");
        let k = unlock_recovery(dir.path(), &typed, NOW).unwrap().unwrap();
        assert_eq!(*k, mk);
        set_password(dir.path(), &k, "a new password").unwrap();
        assert!(unlock_password(dir.path(), "lena", "correct horse", NOW)
            .unwrap()
            .is_err());
        assert!(unlock_password(dir.path(), "lena", "a new password", NOW)
            .unwrap()
            .is_ok());
        // a wrong recovery key is a failure
        let mut words: Vec<String> = c.recovery_key.split(' ').map(str::to_string).collect();
        words.swap(0, 1);
        assert_eq!(
            unlock_recovery(dir.path(), &words.join(" "), NOW).unwrap(),
            Err(Refused::BadCredentials)
        );
        assert_eq!(
            unlock_recovery(dir.path(), "not words", NOW).unwrap(),
            Err(Refused::BadCredentials)
        );
        assert!(set_password(dir.path(), &k, "short").is_err());
    }

    #[test]
    fn the_touch_id_key_unwraps_and_a_stale_key_does_not() {
        let (dir, mk, _) = setup();
        assert_eq!(
            unlock_touch_id(dir.path(), &[1u8; 32], NOW).unwrap(),
            Err(Refused::BadCredentials)
        );
        let t = enroll_touch_id(dir.path(), &mk).unwrap();
        assert!(info(dir.path()).unwrap().touch_id_enrolled);
        assert_eq!(
            *unlock_touch_id(dir.path(), t.as_ref(), NOW)
                .unwrap()
                .unwrap(),
            mk
        );
        let t2 = enroll_touch_id(dir.path(), &mk).unwrap();
        assert!(unlock_touch_id(dir.path(), t.as_ref(), NOW)
            .unwrap()
            .is_err());
        assert!(unlock_touch_id(dir.path(), t2.as_ref(), NOW)
            .unwrap()
            .is_ok());
        assert!(unlock_touch_id(dir.path(), &[1u8; 5], NOW)
            .unwrap()
            .is_err());
        disable_touch_id(dir.path()).unwrap();
        assert!(unlock_touch_id(dir.path(), t2.as_ref(), NOW)
            .unwrap()
            .is_err());
        assert!(!profile(dir.path()).unwrap().unwrap().touch_id);
    }

    #[test]
    fn no_profile_means_no_lock() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!active(dir.path()));
        assert_eq!(info(dir.path()).unwrap().profile, None);
        assert_eq!(
            unlock_password(dir.path(), "a", "b", NOW).unwrap(),
            Err(Refused::NoProfile)
        );
        // a profile without its lock file (a create that stopped half-way) does not count
        std::fs::write(dir.path().join(PROFILE_FILE), b"{}").unwrap();
        assert!(!active(dir.path()));
    }

    #[test]
    fn strict_mode_keeps_the_sign_in_at_start() {
        let (dir, _, _) = setup();
        apply(
            dir.path(),
            &Change {
                login_at_start: Some(false),
                display_name: Some("  Lena B. ".into()),
                ..Change::default()
            },
        )
        .unwrap();
        let i = info(dir.path()).unwrap();
        assert!(!i.login_at_start);
        assert_eq!(i.profile.unwrap().display_name, "Lena B.");
        apply(
            dir.path(),
            &Change {
                mode: Some(Mode::Strict),
                ..Change::default()
            },
        )
        .unwrap();
        assert!(is_strict(dir.path()));
        assert!(info(dir.path()).unwrap().login_at_start);
        assert!(apply(
            dir.path(),
            &Change {
                login_at_start: Some(false),
                ..Change::default()
            }
        )
        .is_err());
    }

    #[test]
    fn display_names_start_with_a_capital() {
        assert_eq!(default_display_name("mika"), "Mika");
        assert_eq!(default_display_name(" élise"), "Élise");
        assert_eq!(default_display_name(""), "");
    }
}

//! The lock in the service (06 §6 "Touch-ID-Sperre", 21 §1, §5, §9; contract `docs/api/lock.md`).
//!
//! * [`Gate`] holds the state: locked or not, the fresh confirmation a setting needs, the owner
//!   check of the shell, whether the shell saw a Touch-ID sensor, and — in strict mode while
//!   unlocked — the master key.
//! * [`guard`] denies by default: while locked every route answers `423 CORTEX_LOCKED` except the
//!   few in [`open_while_locked`], which return nothing of the record.
//! * The routes of `/api/lock` work for the full service and for [`Sealed`], the small service of
//!   strict mode that runs before the first unlock, when the record cannot be opened yet.
//!
//! Passwords arrive only in the body of these routes, are never logged or echoed, and are wiped
//! after Argon2id. The Touch-ID key and the owner check come only from the app shell over the Unix
//! socket ([`crate::api::Via::Uds`]); the page (TCP, token) cannot reach those routes.

use crate::api::{Door, Via};
use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Request, State as AxState};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Extension, Json, Router};
use cortex_core::db::Db;
use cortex_core::keys::{self, KeySource};
use cortex_core::lock::{self as core_lock, Change, Key, Mode, Refused};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::Notify;
use zeroize::Zeroizing;

/// How long a sign-in, a Touch-ID unlock or the shell's owner check counts as "fresh" for a
/// setting that needs one (21 §5: turning the sign-in off, the lock mode).
pub const FRESH_MS: i64 = 60_000;
/// `security.idle_lock_minutes` when it is not set (06 §6: 15 minutes).
pub const IDLE_MINUTES: i64 = 15;

/// The lock state of one service.
pub struct Gate {
    home: PathBuf,
    keys: KeySource,
    locked: AtomicBool,
    touch_id_available: AtomicBool,
    last_activity: AtomicI64,
    fresh_until: AtomicI64,
    owner_until: AtomicI64,
    /// Strict mode while unlocked: the only copy of the master key outside the wrappings.
    mk: Mutex<Option<Key>>,
    /// One lock operation at a time (the files are rewritten whole).
    ops: Mutex<()>,
    /// Strict mode was locked: the daemon starts again sealed, so no key stays in memory.
    pub relock: Notify,
    /// The sealed service of strict mode was unlocked: the daemon opens the record now.
    pub unsealed: Notify,
    /// `POST /api/service/restart`: the daemon ends with [`crate::daemon::RESTART_EXIT`] so that
    /// launchd starts it again (07 §1.5, §8.7).
    pub restart: Notify,
}

impl Gate {
    /// The gate of a record: locked when a profile exists and the sign-in at start is on (always in
    /// strict mode). A record without a profile is never locked.
    pub fn new(home: &Path, keys: KeySource, now: i64) -> Self {
        let locked = core_lock::info(home)
            .map(|i| i.profile.is_some() && i.login_at_start)
            .unwrap_or(true);
        Self {
            home: home.to_path_buf(),
            keys,
            locked: AtomicBool::new(locked),
            touch_id_available: AtomicBool::new(false),
            last_activity: AtomicI64::new(now),
            fresh_until: AtomicI64::new(0),
            owner_until: AtomicI64::new(0),
            mk: Mutex::new(None),
            ops: Mutex::new(()),
            relock: Notify::new(),
            unsealed: Notify::new(),
            restart: Notify::new(),
        }
    }
    /// Locked right now.
    pub fn is_locked(&self) -> bool {
        self.locked.load(Ordering::SeqCst)
    }
    /// The record folder.
    pub fn home(&self) -> &Path {
        &self.home
    }
    /// The master key held in strict mode after an unlock.
    pub fn held_key(&self) -> Option<Key> {
        self.mk
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    /// The record's master key for wrapping: the held one (strict) or the plain one (standard).
    fn master(&self) -> cortex_core::Result<Key> {
        if let Some(k) = self.held_key() {
            return Ok(k);
        }
        let home = cortex_core::paths::Home::resolve(Some(&self.home))?;
        Ok(Zeroizing::new(keys::master_key(&home, &self.keys)?))
    }
    /// A request of the person: the idle timer starts again.
    pub fn active_now(&self, now: i64) {
        self.last_activity.store(now, Ordering::Relaxed);
    }
    fn opened(&self, mk: Key, now: i64) {
        let strict = core_lock::is_strict(&self.home);
        *self.mk.lock().unwrap_or_else(PoisonError::into_inner) = strict.then_some(mk);
        self.fresh_until.store(now + FRESH_MS, Ordering::SeqCst);
        self.last_activity.store(now, Ordering::Relaxed);
        self.locked.store(false, Ordering::SeqCst);
        self.unsealed.notify_one();
    }
    fn close(&self) {
        self.locked.store(true, Ordering::SeqCst);
        *self.mk.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.fresh_until.store(0, Ordering::SeqCst);
        self.owner_until.store(0, Ordering::SeqCst);
    }
    fn fresh(&self, now: i64) -> bool {
        self.fresh_until.load(Ordering::SeqCst) > now
    }
    fn take_owner_grant(&self, now: i64) -> bool {
        self.owner_until.swap(0, Ordering::SeqCst) > now
    }
    fn op(&self) -> std::sync::MutexGuard<'_, ()> {
        self.ops.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// `GET /api/lock`. The settings the page needs before a sign-in come from `lock.json`; a
    /// record without a profile keeps them in its settings table.
    pub fn view(&self, now: i64, db: Option<&Db>) -> Value {
        let i = core_lock::info(&self.home).ok();
        let profile = i.as_ref().and_then(|i| i.profile.clone());
        let strict = i.as_ref().is_some_and(|i| i.mode == Mode::Strict);
        let (auto_prompt, film) = match (&i, &profile) {
            (Some(i), Some(_)) => (i.touch_id_auto_prompt, i.start_film.clone()),
            _ => loose_settings(db),
        };
        json!({
            "locked": self.is_locked(),
            "profile": profile,
            "strict": strict,
            "touch_id_available": self.touch_id_available.load(Ordering::Relaxed),
            "touch_id_enrolled": i.as_ref().is_some_and(|i| i.touch_id_enrolled),
            "touch_id_auto_prompt": auto_prompt,
            "start_film": film,
            "login_at_start": i.as_ref().is_none_or(|i| i.login_at_start),
            "cooldown_until": i.as_ref().and_then(|i| i.cooldown_until).filter(|u| *u > now),
            "failures": i.as_ref().map_or(0, |i| i.failures),
        })
    }
}

/// `security.touch_id_auto_prompt` and `start.film` of a record without a profile.
fn loose_settings(db: Option<&Db>) -> (bool, String) {
    let read = |k: &str| {
        db.and_then(|d| d.reader().ok())
            .and_then(|r| cortex_core::db::get_setting(&r, k).ok().flatten())
    };
    (
        read("security.touch_id_auto_prompt")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        read("start.film")
            .and_then(|v| v.as_str().map(str::to_string))
            .filter(|f| core_lock::START_FILMS.contains(&f.as_str()))
            .unwrap_or_else(|| "full".into()),
    )
}

/// What the lock routes need from the service they run in.
pub trait LockHost: Door {
    /// The lock.
    fn lock_gate(&self) -> &Gate;
    /// The record's database, when it is open (not in the sealed service).
    fn record_db(&self) -> Option<&Db>;
    /// Publish an event.
    fn publish(&self, kind: &'static str, data: Value);
    /// Now, ms.
    fn clock_ms(&self) -> i64;
    /// The person trusted the app (D-109): the built-in AI's helper pin is read again.
    fn app_pinned(&self) {}
}

impl LockHost for State {
    fn lock_gate(&self) -> &Gate {
        self.gate()
    }
    fn record_db(&self) -> Option<&Db> {
        Some(self.db())
    }
    fn publish(&self, kind: &'static str, data: Value) {
        self.emit(kind, data);
    }
    fn app_pinned(&self) {
        let pin = self.db().reader().ok().and_then(|r| {
            cortex_core::db::get_setting(&r, crate::app_trust::HELPER_SETTING)
                .ok()
                .flatten()
                .and_then(|v| v.as_str().map(str::to_string))
        });
        self.builtin().set_helper_pin(pin);
    }
    fn clock_ms(&self) -> i64 {
        self.now()
    }
}

/// The routes that answer while locked. They return nothing of the record:
///
/// * `GET /api/health` — version only;
/// * `/api/lock…` — the lock itself;
/// * `POST /api/session`, `GET /api/events` — the event stream, filtered by [`event_open`];
/// * `GET /api/memory`, `POST /api/memory/pressure` — bytes the processes hold (ramcheck, 20);
/// * `GET /api/live` — whether Record Live is on, for the line in the menu-bar item.
#[must_use]
pub fn open_while_locked(method: &Method, path: &str) -> bool {
    matches!(
        path,
        "/api/health"
            | "/api/lock"
            | "/api/session"
            | "/api/events"
            | "/api/memory"
            | "/api/app/token"
            | "/api/app/nonce"
            | "/api/app/trust"
            | "/api/la/key"
            | "/api/la/challenge"
    ) || path.starts_with("/api/lock/")
        || (path == "/api/memory/pressure" && method == Method::POST)
        || (path == "/api/live" && method == Method::GET)
}

/// Events that go out while locked: the lock's own and the service state.
#[must_use]
pub fn event_open(kind: &str) -> bool {
    matches!(kind, "lock.state" | "service.state" | "memory.pressure")
}

/// Requests that are not the person's activity (the idle timer does not restart on them).
fn background(method: &Method, path: &str) -> bool {
    matches!(
        path,
        "/api/health" | "/api/events" | "/api/memory" | "/api/session"
    ) || (method == Method::GET && matches!(path, "/api/lock" | "/api/live"))
}

fn locked_error() -> ApiError {
    ApiError::new("CORTEX_LOCKED", "cortex is locked").hint("Sign in in the app.")
}

/// The lock guard of the full service: deny by default while locked. In standard mode the agents
/// on the Unix socket may still read when `security.agents_read_while_locked` is on (06 §6).
pub async fn guard(AxState(s): AxState<Arc<State>>, req: Request, next: Next) -> Response {
    let now = s.now();
    let gate = s.gate();
    if !gate.is_locked() {
        if !background(req.method(), req.uri().path()) {
            gate.active_now(now);
        }
        return next.run(req).await;
    }
    if open_while_locked(req.method(), req.uri().path()) {
        return next.run(req).await;
    }
    if req.extensions().get::<Via>() == Some(&Via::Uds) && !core_lock::is_strict(gate.home()) {
        let s2 = s.clone();
        let agents = tokio::task::spawn_blocking(move || {
            s2.db()
                .reader()
                .ok()
                .and_then(|r| {
                    cortex_core::db::get_setting(&r, "security.agents_read_while_locked")
                        .ok()
                        .flatten()
                })
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
        .await
        .unwrap_or(false);
        if agents {
            return next.run(req).await;
        }
    }
    locked_error().into_response()
}

/// Every route of `/api/lock`, for the full service and the sealed one.
pub fn routes<H: LockHost>() -> Router<Arc<H>> {
    let r = Router::new()
        .route("/api/lock", get(lock_get::<H>))
        .route("/api/lock/create", post(create::<H>))
        .route("/api/lock/unlock", post(unlock::<H>))
        .route("/api/lock/lock", post(lock_now::<H>))
        .route("/api/lock/forgot", post(forgot::<H>))
        .route("/api/lock/settings", patch(settings::<H>))
        .route("/api/lock/touch-id", post(touch_id_unlock::<H>))
        .route("/api/lock/touch-id/enroll", post(touch_id_enroll::<H>))
        .route("/api/lock/device", post(device::<H>))
        .route("/api/lock/owner-confirmed", post(owner_confirmed::<H>))
        // D-109: the app proves itself per request; the person trusts it with the password
        .route("/api/app/nonce", post(app_nonce::<H>))
        .route("/api/app/trust", post(app_trust::<H>));
    #[cfg(all(feature = "test-unlock", debug_assertions))]
    let r = r.route("/api/lock/test-unlock", post(test_unlock::<H>));
    r
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

fn refused(r: &Refused) -> ApiError {
    match r {
        Refused::BadCredentials => {
            ApiError::new("BAD_CREDENTIALS", "That name and password don't match.")
        }
        Refused::Cooldown(until) => {
            ApiError::new("COOLDOWN", "Too many tries.").details(json!({"until": until}))
        }
        Refused::NoProfile => ApiError::new("CONFLICT", "there is no profile on this record yet"),
    }
}

/// Only the app shell and the CLI on the Unix socket.
fn socket_only(via: Option<Extension<Via>>) -> ApiResult<()> {
    if via.is_some_and(|Extension(v)| v == Via::Uds) {
        Ok(())
    } else {
        Err(ApiError::new("NOT_FOUND", "no such route"))
    }
}

fn lock_json<H: LockHost>(h: &H) -> Value {
    json!({"lock": h.lock_gate().view(h.clock_ms(), h.record_db())})
}

/// Mirrors the lock's settings into the settings table (21 §9), when the record is open.
fn mirror(db: Option<&Db>, home: &Path, now: i64) -> cortex_core::Result<()> {
    let Some(db) = db else { return Ok(()) };
    let i = core_lock::info(home)?;
    let w = db.writer();
    let set = |k: &str, v: Value| cortex_core::db::set_setting(&w, k, &v, now);
    set("security.login_at_start", json!(i.login_at_start))?;
    set("security.lock_mode", json!(i.mode.name()))?;
    set(
        "security.touch_id_auto_prompt",
        json!(i.touch_id_auto_prompt),
    )?;
    if let Some(p) = &i.profile {
        set("security.touch_id", json!(p.touch_id))?;
        set("profile.display_name", json!(p.display_name))?;
    }
    Ok(())
}

fn announce<H: LockHost>(h: &H) {
    let locked = h.lock_gate().is_locked();
    h.publish("lock.state", json!({"locked": locked}));
    h.publish(
        "service.state",
        json!({"state": if locked { "locked" } else { "ready" }}),
    );
}

async fn lock_get<H: LockHost>(AxState(h): AxState<Arc<H>>) -> Json<Value> {
    Json(h.lock_gate().view(h.clock_ms(), h.record_db()))
}

#[derive(Deserialize)]
struct CreateBody {
    username: String,
    password: String,
    #[serde(default)]
    touch_id: bool,
}

/// `POST /api/lock/create` (21 §5 "Create your cortex"): the record's master key gets its password
/// and recovery wrappings, the profile is written, the record is unlocked. The recovery key is in
/// this answer and nowhere else.
async fn create<H: LockHost>(
    AxState(h): AxState<Arc<H>>,
    Json(b): Json<CreateBody>,
) -> ApiResult<Json<Value>> {
    let password = Zeroizing::new(b.password);
    if password.chars().count() < core_lock::MIN_PASSWORD {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "the password needs at least 8 characters",
        ));
    }
    let h2 = h.clone();
    let words = blocking(move || {
        let gate = h2.lock_gate();
        let _op = gate.op();
        if core_lock::profile(gate.home())?.is_some() {
            return Ok(None);
        }
        let mk = gate.master()?;
        let now = h2.clock_ms();
        let c = core_lock::create(gate.home(), &mk, &b.username, &password, b.touch_id, now)?;
        gate.opened(mk, now);
        mirror(h2.record_db(), gate.home(), now)?;
        Ok(Some(c.recovery_key))
    })
    .await?;
    let Some(words) = words else {
        return Err(ApiError::new("CONFLICT", "a profile exists on this record"));
    };
    tracing::info!(event = "lock.created");
    announce(&*h);
    let mut out = lock_json(&*h);
    out["recovery_key"] = json!(words.as_str());
    Ok(Json(out))
}

#[derive(Deserialize)]
struct UnlockBody {
    username: String,
    password: String,
}

/// `POST /api/lock/unlock`: name and password.
async fn unlock<H: LockHost>(
    AxState(h): AxState<Arc<H>>,
    Json(b): Json<UnlockBody>,
) -> ApiResult<Json<Value>> {
    let password = Zeroizing::new(b.password);
    let username = Zeroizing::new(b.username);
    let h2 = h.clone();
    let r = blocking(move || {
        let gate = h2.lock_gate();
        let _op = gate.op();
        let now = h2.clock_ms();
        let r = core_lock::unlock_password(gate.home(), &username, &password, now)?;
        Ok(r.map(|mk| gate.opened(mk, now)))
    })
    .await?;
    if let Err(e) = r {
        tracing::info!(event = "lock.unlock_refused");
        return Err(refused(&e));
    }
    tracing::info!(event = "lock.unlocked", via = "password");
    announce(&*h);
    Ok(Json(lock_json(&*h)))
}

/// `POST /api/app/nonce` (socket, an image of the app, D-109): a one-time value for the app's proof
/// and whether this image is the one the person trusted. The sealed service of strict mode has no
/// pin to check against: the app signs in with the password through `/api/app/trust` there.
///
/// With `{"hello": <the app's fresh X25519 key, hex>}` the answer also carries this service's
/// signed offer of its own key (D-117): the app checks it against the key it pinned and seals the
/// request that follows to that exchange.
async fn app_nonce<H: LockHost>(
    AxState(h): AxState<Arc<H>>,
    caller: Option<Extension<crate::caller::Caller>>,
    via: Option<Extension<Via>>,
    end: Option<Extension<crate::app_trust::PeerEnd>>,
    body: axum::body::Bytes,
) -> ApiResult<Json<Value>> {
    socket_only(via)?;
    let c = caller
        .map(|Extension(c)| c)
        .unwrap_or_else(|| crate::caller::Caller::of(crate::caller::Class::Unknown));
    if c.app_image.is_none() {
        return Err(ApiError::new(
            "UNAUTHENTICATED",
            "only the CORTEX app can ask for this",
        ));
    }
    let sealed = h.record_db().is_none();
    let pin = h.app_pin();
    let eph = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v["hello"].as_str().and_then(|x| hex::decode(x).ok()));
    // read from the keychain once per process, off the async threads
    let key = match &eph {
        Some(_) => {
            let home = h.lock_gate().home().to_path_buf();
            blocking(move || Ok(crate::app_trust::service_key::get(&home))).await?
        }
        None => None,
    };
    let me = crate::app_trust::service_id();
    let hello = match (&eph, &key, &me, &end) {
        (Some(eph), Some(key), Some(me), Some(Extension(end))) => Some(crate::app_trust::Hello {
            key,
            me,
            peer: &end.0,
            eph,
        }),
        _ => None,
    };
    crate::app_trust::nonce_answer(
        &c,
        pin.as_ref(),
        h.app_nonces(),
        sealed,
        h.clock_ms(),
        h.lock_gate().home(),
        hello,
    )
    .map(Json)
    .ok_or_else(|| ApiError::new("UNAUTHENTICATED", "only the CORTEX app can ask for this"))
}

#[derive(Deserialize)]
struct TrustBody {
    public_key: String,
    password: String,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    create: bool,
    #[serde(default)]
    touch_id: bool,
}

/// What the person finds in the Inbox when another copy of the app was trusted.
fn trust_card(db: &Db, short: &str, now: i64) -> cortex_core::Result<()> {
    let payload = json!({
        "title": "CORTEX trusts a new copy of its app",
        "message": format!("You typed your password into a new copy of the CORTEX app (new key {short}…), so it may open your record. This happens after an update or a reinstall. If you did neither, look at Settings → Security."),
    });
    let item = cortex_core::inbox::NewItem {
        kind: "security_app_trust",
        object_type: Some("setting"),
        object_id: Some(crate::app_trust::KEY_SETTING),
        key: Some(short),
        payload: &payload,
        priority: 100,
        dedupe: cortex_core::inbox::Dedupe::Open,
    };
    cortex_core::inbox::add(&db.writer(), &item, now)?;
    Ok(())
}

/// `POST /api/app/trust {public_key, password, username?, create?, touch_id?}` (socket, an image of
/// the app, D-109): the person's password — typed into the app's own window — trusts this app and
/// its key. On a record without a password yet it is "Create your cortex" (`create`, `username`).
/// The password also signs the person in. Unsigned builds pin the app's code hash and the helper
/// file of the built-in AI with it. The sealed service of strict mode only unlocks (the record is
/// not open yet): the app asks again once it is (`again`).
async fn app_trust<H: LockHost>(
    AxState(h): AxState<Arc<H>>,
    caller: Option<Extension<crate::caller::Caller>>,
    via: Option<Extension<Via>>,
    Json(b): Json<TrustBody>,
) -> ApiResult<Json<Value>> {
    socket_only(via)?;
    let Some(img) = caller.and_then(|Extension(c)| c.app_image) else {
        return Err(ApiError::new(
            "UNAUTHENTICATED",
            "only the CORTEX app can ask for this",
        ));
    };
    let key = b.public_key.to_ascii_lowercase();
    if !hex::decode(&key).is_ok_and(|k| k.len() == 65 && k[0] == 4) {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "public_key is an uncompressed P-256 point (65 bytes, hex)",
        ));
    }
    let password = Zeroizing::new(b.password);
    let sealed = h.record_db().is_none();
    let h2 = h.clone();
    let create = b.create;
    let touch_id = b.touch_id;
    let username = b.username.map(Zeroizing::new);
    let r = blocking(
        move || -> cortex_core::Result<Result<Option<Zeroizing<String>>, ApiError>> {
            let gate = h2.lock_gate();
            let _op = gate.op();
            let now = h2.clock_ms();
            match core_lock::profile(gate.home())? {
                None => {
                    if !create || sealed {
                        return Ok(Err(ApiError::new(
                            "CONFLICT",
                            "this record has no password yet",
                        )
                        .details(json!({"no_profile": true}))));
                    }
                    let Some(name) = username.as_deref() else {
                        return Ok(Err(ApiError::new("INVALID_ARGUMENT", "a name is needed")));
                    };
                    if password.chars().count() < core_lock::MIN_PASSWORD {
                        return Ok(Err(ApiError::new(
                            "INVALID_ARGUMENT",
                            "the password needs at least 8 characters",
                        )));
                    }
                    let mk = gate.master()?;
                    let c = core_lock::create(gate.home(), &mk, name, &password, touch_id, now)?;
                    gate.opened(mk, now);
                    mirror(h2.record_db(), gate.home(), now)?;
                    Ok(Ok(Some(c.recovery_key)))
                }
                Some(p) => {
                    let name = username
                        .as_deref()
                        .map_or(p.username.as_str(), |u| u.as_str());
                    match core_lock::unlock_password(gate.home(), name, &password, now)? {
                        Ok(mk) => {
                            gate.opened(mk, now);
                            Ok(Ok(None))
                        }
                        Err(e) => Ok(Err(refused(&e))),
                    }
                }
            }
        },
    )
    .await?;
    let words = match r {
        Ok(w) => w,
        Err(e) => {
            tracing::info!(event = "app.trust_refused");
            return Err(e);
        }
    };
    announce(&*h);
    if sealed {
        // the record opens now; the pin needs it open
        return Ok(Json(json!({"ok": true, "again": true})));
    }
    let h2 = h.clone();
    let changed = blocking(move || {
        let Some(db) = h2.record_db() else {
            return Ok(false);
        };
        let now = h2.clock_ms();
        let w = db.writer();
        let old = cortex_core::db::get_setting(&w, crate::app_trust::KEY_SETTING)?
            .and_then(|v| v.as_str().map(str::to_string));
        let set = |k: &str, v: Value| cortex_core::db::set_setting(&w, k, &v, now);
        set(crate::app_trust::KEY_SETTING, json!(key))?;
        match img.kind {
            crate::caller::AppKind::AdHoc => {
                set(crate::app_trust::CODE_SETTING, json!(img.cdhash))?;
                set(
                    crate::app_trust::HELPER_SETTING,
                    json!(crate::app_trust::helper_to_pin()),
                )?;
            }
            crate::caller::AppKind::Team => {
                set(crate::app_trust::CODE_SETTING, Value::Null)?;
            }
        }
        drop(w);
        let changed = old.as_deref().is_some_and(|o| o != key);
        if changed {
            trust_card(db, key.get(2..18).unwrap_or(&key), now)?;
        }
        Ok(changed)
    })
    .await?;
    h.app_pinned();
    tracing::info!(event = "app.trusted", replaced = changed);
    let mut out = lock_json(&*h);
    out["ok"] = json!(true);
    if let Some(w) = words {
        out["recovery_key"] = json!(w.as_str());
    }
    Ok(Json(out))
}

/// Locks now (`⌘⇧L`, the menu-bar item, screen lock and sleep from the shell, the idle timer).
/// In strict mode the daemon then starts again sealed: no key stays in memory. False when the
/// record has no profile (nothing to lock).
pub fn close_now<S: LockHost>(h: &S) -> bool {
    let gate = h.lock_gate();
    if !core_lock::active(gate.home()) {
        return false;
    }
    let was = gate.is_locked();
    gate.close();
    if !was {
        tracing::info!(event = "lock.locked");
        announce(h);
    }
    if core_lock::is_strict(gate.home()) {
        gate.relock.notify_one();
    }
    true
}

/// `POST /api/lock/lock`.
async fn lock_now<H: LockHost>(AxState(h): AxState<Arc<H>>) -> ApiResult<Json<Value>> {
    if !close_now(&*h) {
        return Err(ApiError::new(
            "CONFLICT",
            "there is no profile on this record yet",
        ));
    }
    Ok(Json(lock_json(&*h)))
}

#[derive(Deserialize)]
struct ForgotBody {
    recovery_key: Option<String>,
    new_password: String,
}

/// `POST /api/lock/forgot` (21 §5): with the recovery key in both modes; in standard mode also
/// after the owner check of the shell (`lock_owner_check` → `POST /api/lock/owner-confirmed` on the
/// socket, valid once for 60 s). Strict mode has no other way in.
async fn forgot<H: LockHost>(
    AxState(h): AxState<Arc<H>>,
    Json(b): Json<ForgotBody>,
) -> ApiResult<Json<Value>> {
    let new_password = Zeroizing::new(b.new_password);
    let recovery = b.recovery_key.map(Zeroizing::new);
    if new_password.chars().count() < core_lock::MIN_PASSWORD {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "the password needs at least 8 characters",
        ));
    }
    let h2 = h.clone();
    let r = blocking(move || {
        let gate = h2.lock_gate();
        let _op = gate.op();
        let now = h2.clock_ms();
        if !core_lock::active(gate.home()) {
            return Ok(Err(refused(&Refused::NoProfile)));
        }
        let mk = if let Some(words) = &recovery {
            match core_lock::unlock_recovery(gate.home(), words, now)? {
                Ok(mk) => mk,
                Err(r) => return Ok(Err(refused(&r))),
            }
        } else if core_lock::is_strict(gate.home()) {
            return Ok(Err(ApiError::new(
                "CONFLICT",
                "strict mode needs the recovery key",
            )));
        } else if gate.take_owner_grant(now) {
            gate.master()?
        } else {
            return Ok(Err(ApiError::new(
                "UNAUTHENTICATED",
                "confirm that you own this Mac first",
            )));
        };
        core_lock::set_password(gate.home(), &mk, &new_password)?;
        gate.opened(mk, now);
        Ok(Ok(()))
    })
    .await?;
    r?;
    tracing::info!(event = "lock.password_reset");
    announce(&*h);
    Ok(Json(lock_json(&*h)))
}

#[derive(Deserialize)]
struct SettingsBody {
    login_at_start: Option<bool>,
    touch_id: Option<bool>,
    touch_id_auto_prompt: Option<bool>,
    /// `start.film`: `full`, `short` or `off`
    start_film: Option<String>,
    display_name: Option<String>,
    /// `standard` or `strict` (`security.lock_mode`, 06 §6)
    mode: Option<Mode>,
    /// `security.idle_lock_minutes`, 0 = never
    idle_lock_minutes: Option<i64>,
    /// a fresh confirmation for the changes that need one
    password: Option<String>,
}

/// `PATCH /api/lock/settings` (21 §9): only while unlocked. Turning the sign-in at start off and
/// changing the mode need a fresh confirmation (a sign-in or Touch ID in the last minute, the
/// shell's owner check, or the password in this body); strict mode keeps the sign-in on.
#[allow(
    clippy::too_many_lines,
    reason = "one rule after the other, in the order of 21 §5"
)]
async fn settings<H: LockHost>(
    AxState(h): AxState<Arc<H>>,
    Json(b): Json<SettingsBody>,
) -> ApiResult<Json<Value>> {
    let gate = h.lock_gate();
    if gate.is_locked() {
        return Err(locked_error());
    }
    if let Some(m) = b.idle_lock_minutes {
        if !(0..=1440).contains(&m) {
            return Err(ApiError::new(
                "INVALID_ARGUMENT",
                "idle_lock_minutes must be 0 to 1440",
            ));
        }
    }
    let password = b.password.map(Zeroizing::new);
    let h2 = h.clone();
    let r = blocking(move || {
        let gate = h2.lock_gate();
        let _op = gate.op();
        let now = h2.clock_ms();
        let Some(info) = core_lock::info(gate.home())
            .ok()
            .filter(|i| i.profile.is_some())
        else {
            // a record without a profile: only the settings of the start live in its table
            let only_start = b.login_at_start.is_none()
                && b.touch_id.is_none()
                && b.display_name.is_none()
                && b.mode.is_none();
            let Some(db) = h2.record_db().filter(|_| only_start) else {
                return Ok(Err(refused(&Refused::NoProfile)));
            };
            let w = db.writer();
            if let Some(f) = &b.start_film {
                if !core_lock::START_FILMS.contains(&f.as_str()) {
                    return Ok(Err(ApiError::new(
                        "INVALID_ARGUMENT",
                        "start_film must be full, short or off",
                    )));
                }
                cortex_core::db::set_setting(&w, "start.film", &json!(f), now)?;
            }
            if let Some(on) = b.touch_id_auto_prompt {
                cortex_core::db::set_setting(&w, "security.touch_id_auto_prompt", &json!(on), now)?;
            }
            if let Some(m) = b.idle_lock_minutes {
                cortex_core::db::set_setting(&w, "security.idle_lock_minutes", &json!(m), now)?;
            }
            return Ok(Ok(()));
        };
        let strict = info.mode == Mode::Strict;
        let mode_change = b.mode.filter(|m| *m != info.mode);
        if b.login_at_start == Some(false) && (strict || mode_change == Some(Mode::Strict)) {
            return Ok(Err(ApiError::new(
                "CONFLICT",
                "strict mode keeps the sign-in at start",
            )));
        }
        let sensitive =
            (b.login_at_start == Some(false) && info.login_at_start) || mode_change.is_some();
        if sensitive && !gate.fresh(now) {
            match &password {
                Some(p) => {
                    if let Err(r) = core_lock::check(gate.home(), p, now)? {
                        return Ok(Err(refused(&r)));
                    }
                }
                None => {
                    return Ok(Err(ApiError::new(
                        "UNAUTHENTICATED",
                        "confirm with Touch ID or your password first",
                    )))
                }
            }
        }
        let home = cortex_core::paths::Home::resolve(Some(gate.home()))?;
        match mode_change {
            Some(Mode::Strict) => {
                // the key is held first, then the plain copy goes: only the wrappings keep it
                let mk = gate.master()?;
                core_lock::apply(
                    gate.home(),
                    &Change {
                        mode: Some(Mode::Strict),
                        ..Change::default()
                    },
                )?;
                *gate.mk.lock().unwrap_or_else(PoisonError::into_inner) = Some(mk);
                keys::remove_plain(&home, &gate.keys)?;
            }
            Some(Mode::Standard) => {
                let mk = gate.master()?;
                keys::store_plain(&home, &gate.keys, &mk)?;
                core_lock::apply(
                    gate.home(),
                    &Change {
                        mode: Some(Mode::Standard),
                        ..Change::default()
                    },
                )?;
                *gate.mk.lock().unwrap_or_else(PoisonError::into_inner) = None;
            }
            None => {}
        }
        core_lock::apply(
            gate.home(),
            &Change {
                login_at_start: b.login_at_start,
                touch_id: b.touch_id,
                touch_id_auto_prompt: b.touch_id_auto_prompt,
                start_film: b.start_film,
                display_name: b.display_name,
                mode: None,
            },
        )?;
        mirror(h2.record_db(), gate.home(), now)?;
        if let (Some(m), Some(db)) = (b.idle_lock_minutes, h2.record_db()) {
            cortex_core::db::set_setting(
                &db.writer(),
                "security.idle_lock_minutes",
                &json!(m),
                now,
            )?;
        }
        Ok(Ok(()))
    })
    .await?;
    r?;
    h.publish(
        "settings.changed",
        json!({"keys": ["security.login_at_start", "security.touch_id", "security.touch_id_auto_prompt", "start.film", "profile.display_name", "security.lock_mode", "security.idle_lock_minutes"]}),
    );
    Ok(Json(lock_json(&*h)))
}

#[derive(Deserialize)]
struct TouchIdBody {
    /// hex, 32 bytes, read by the shell from its keychain item after the finger
    key: String,
}

/// `POST /api/lock/touch-id` — socket only: the shell hands over the key it read from the keychain
/// after a successful Touch ID. `401` tells the shell its key is stale (it then deletes it and the
/// page asks for the password once).
async fn touch_id_unlock<H: LockHost>(
    AxState(h): AxState<Arc<H>>,
    via: Option<Extension<Via>>,
    Json(b): Json<TouchIdBody>,
) -> ApiResult<Json<Value>> {
    socket_only(via)?;
    let key = Zeroizing::new(hex::decode(b.key.trim()).unwrap_or_default());
    let h2 = h.clone();
    let r = blocking(move || {
        let gate = h2.lock_gate();
        let _op = gate.op();
        let now = h2.clock_ms();
        let r = core_lock::unlock_touch_id(gate.home(), &key, now)?;
        Ok(r.map(|mk| gate.opened(mk, now)))
    })
    .await?;
    r.map_err(|e| refused(&e))?;
    tracing::info!(event = "lock.unlocked", via = "touch_id");
    announce(&*h);
    Ok(Json(lock_json(&*h)))
}

/// `POST /api/lock/touch-id/enroll` — socket only, while unlocked and Touch ID is wanted: a new
/// Touch-ID key for the shell to keep in the keychain behind the finger.
async fn touch_id_enroll<H: LockHost>(
    AxState(h): AxState<Arc<H>>,
    via: Option<Extension<Via>>,
) -> ApiResult<Json<Value>> {
    socket_only(via)?;
    if h.lock_gate().is_locked() {
        return Err(locked_error());
    }
    let h2 = h.clone();
    let key = blocking(move || {
        let gate = h2.lock_gate();
        let _op = gate.op();
        match core_lock::profile(gate.home())? {
            Some(p) if p.touch_id => {
                let mk = gate.master()?;
                Ok(Some(core_lock::enroll_touch_id(gate.home(), &mk)?))
            }
            _ => Ok(None),
        }
    })
    .await?;
    let Some(key) = key else {
        return Err(ApiError::new("CONFLICT", "Touch ID is off for this record"));
    };
    tracing::info!(event = "lock.touch_id_enrolled");
    Ok(Json(json!({"key": hex::encode(key.as_ref())})))
}

#[derive(Deserialize)]
struct DeviceBody {
    touch_id_available: bool,
}

/// `POST /api/lock/device` — socket only: the shell says whether this Mac has a Touch-ID sensor
/// it can use right now (none, lid closed → false). Without a shell (the page in a browser) it
/// stays false and the page hides the Touch-ID button.
async fn device<H: LockHost>(
    AxState(h): AxState<Arc<H>>,
    via: Option<Extension<Via>>,
    Json(b): Json<DeviceBody>,
) -> ApiResult<Json<Value>> {
    socket_only(via)?;
    h.lock_gate()
        .touch_id_available
        .store(b.touch_id_available, Ordering::Relaxed);
    Ok(Json(lock_json(&*h)))
}

/// `POST /api/lock/owner-confirmed` — socket only: the shell confirmed the Mac's owner
/// (`.deviceOwnerAuthentication`). Valid once for 60 s: a new password in standard mode, or a
/// setting that needs a fresh confirmation.
async fn owner_confirmed<H: LockHost>(
    AxState(h): AxState<Arc<H>>,
    via: Option<Extension<Via>>,
) -> ApiResult<Json<Value>> {
    socket_only(via)?;
    let gate = h.lock_gate();
    let until = h.clock_ms() + FRESH_MS;
    gate.owner_until.store(until, Ordering::SeqCst);
    if !gate.is_locked() {
        gate.fresh_until.store(until, Ordering::SeqCst);
    }
    Ok(Json(json!({"ok": true})))
}

/// Marker of the development unlock; `scripts/check_no_test_unlock.sh` proves a release binary
/// does not contain it (21 §5, §10 test 16).
#[cfg(all(feature = "test-unlock", debug_assertions))]
pub const TEST_UNLOCK_MARKER: &str = "CORTEX_TEST_UNLOCK_V1";

#[cfg(all(feature = "test-unlock", not(debug_assertions)))]
compile_error!("the test-unlock feature exists only in debug builds (spec 21 §5)");

/// `POST /api/lock/test-unlock` — only in debug builds with the feature `test-unlock`: signs in
/// with the test password of `crates/cortex-core/tests/fixtures/lock/test-password.txt` (for
/// `demo.mjs`, the tests and the gate). The profile must have been created with that password.
#[cfg(all(feature = "test-unlock", debug_assertions))]
async fn test_unlock<H: LockHost>(AxState(h): AxState<Arc<H>>) -> ApiResult<Json<Value>> {
    const FILE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cortex-core/tests/fixtures/lock/test-password.txt"
    );
    let h2 = h.clone();
    let r = blocking(move || {
        let password = Zeroizing::new(std::fs::read_to_string(FILE)?.trim().to_string());
        let gate = h2.lock_gate();
        let _op = gate.op();
        let now = h2.clock_ms();
        let Some(p) = core_lock::profile(gate.home())? else {
            return Ok(Err(Refused::NoProfile));
        };
        let r = core_lock::unlock_password(gate.home(), &p.username, &password, now)?;
        Ok(r.map(|mk| gate.opened(mk, now)))
    })
    .await?;
    r.map_err(|e| refused(&e))?;
    tracing::warn!(event = "lock.unlocked", via = TEST_UNLOCK_MARKER);
    announce(&*h);
    Ok(Json(lock_json(&*h)))
}

/// The idle lock (06 §6: 15 minutes, `security.idle_lock_minutes`, 0 = never): no request of the
/// person for that long locks the record. Looks twice a minute.
pub async fn idle_lock(s: Arc<State>) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        let gate = s.gate();
        if gate.is_locked() || !core_lock::active(gate.home()) {
            continue;
        }
        let s2 = s.clone();
        let minutes = tokio::task::spawn_blocking(move || {
            s2.db()
                .reader()
                .ok()
                .and_then(|r| {
                    cortex_core::db::get_setting(&r, "security.idle_lock_minutes")
                        .ok()
                        .flatten()
                })
                .and_then(|v| v.as_i64())
                .unwrap_or(IDLE_MINUTES)
        })
        .await
        .unwrap_or(IDLE_MINUTES);
        let idle = s.now() - gate.last_activity.load(Ordering::Relaxed);
        if minutes > 0 && idle > minutes * 60_000 {
            tracing::info!(event = "lock.idle", minutes);
            close_now(&*s);
        }
    }
}

/// The service of strict mode before the first unlock (06 §6): the record cannot be opened, the
/// master key exists only in the wrappings. It answers the lock's routes and `GET /api/health`;
/// everything else is `423 CORTEX_LOCKED` (or `503`, retryable, while the record is being opened
/// after the unlock).
pub struct Sealed {
    gate: Arc<Gate>,
    token: String,
    uid: u32,
    port: std::sync::atomic::AtomicU16,
    callers: crate::caller::Callers,
    app_nonces: crate::app_trust::Nonces,
}

impl Sealed {
    /// A sealed service around the gate of a strict record.
    pub fn new(gate: Arc<Gate>, token: String, uid: u32) -> Self {
        let callers = crate::caller::Callers::for_record(&gate.home);
        Self {
            gate,
            token,
            uid,
            port: std::sync::atomic::AtomicU16::new(0),
            callers,
            app_nonces: crate::app_trust::Nonces::default(),
        }
    }
    /// Remember the bound port.
    pub fn set_api_port(&self, p: u16) {
        self.port.store(p, Ordering::Relaxed);
    }
    /// The router of the sealed service.
    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route("/api/health", get(crate::api::health))
            .route("/api/app/token", get(crate::api::app_token::<Self>))
            .merge(routes::<Self>())
            .fallback(sealed_fallback)
            .layer(axum::middleware::from_fn_with_state(
                self.clone(),
                sealed_confirm,
            ))
            .with_state(self.clone())
    }
}

/// The sealed service cannot check a Touch-ID proof (the app's key lives in the record, which is
/// not open yet): the owner check and the enrolment, which need one (D-069), are refused here.
async fn sealed_confirm(AxState(s): AxState<Arc<Sealed>>, req: Request, next: Next) -> Response {
    let p = req.uri().path();
    let guarded = req.method() == Method::POST
        && matches!(p, "/api/lock/owner-confirmed" | "/api/lock/touch-id/enroll");
    if guarded && !s.callers.proofs_waived() {
        return ApiError::new(
            "NEEDS_CONFIRMATION",
            "This needs your Touch ID in the CORTEX app (sign in first).",
        )
        .hint("Sign in in the app.")
        .into_response();
    }
    next.run(req).await
}

async fn sealed_fallback(AxState(s): AxState<Arc<Sealed>>) -> ApiError {
    if s.gate.is_locked() {
        locked_error()
    } else {
        ApiError::new("CORTEX_UNAVAILABLE", "the record is being opened")
    }
}

impl Door for Sealed {
    fn touch(&self) {}
    fn api_port(&self) -> u16 {
        self.port.load(Ordering::Relaxed)
    }
    fn token(&self) -> &str {
        &self.token
    }
    fn uid(&self) -> u32 {
        self.uid
    }
    fn take_ticket(&self, _t: &str) -> bool {
        false
    }
    fn callers(&self) -> &crate::caller::Callers {
        &self.callers
    }
    fn app_nonces(&self) -> &crate::app_trust::Nonces {
        &self.app_nonces
    }
}

impl LockHost for Sealed {
    fn lock_gate(&self) -> &Gate {
        &self.gate
    }
    fn record_db(&self) -> Option<&Db> {
        None
    }
    fn publish(&self, _kind: &'static str, _data: Value) {}
    fn clock_ms(&self) -> i64 {
        use cortex_core::clock::Clock as _;
        cortex_core::clock::SystemClock.now_ms()
    }
}

#[cfg(test)]
mod tests {
    //! The lock over a real Unix socket (the shell, the CLI) and over 127.0.0.1 (the page), as the
    //! other route tests do. Records and keys live in temporary folders (`dev.key`, never the
    //! keychain).
    use super::*;
    use crate::{api, client};
    use cortex_core::clock::SystemClock;
    use cortex_core::discover::Roots;
    use std::io::{Read as _, Write as _};
    use std::time::Duration;

    const PASSWORD: &str = "correct horse battery";

    struct Service {
        dir: tempfile::TempDir,
        _rt: tokio::runtime::Runtime,
        sock: PathBuf,
        port: u16,
        token: String,
        state: Arc<State>,
    }

    fn start(dir: tempfile::TempDir) -> Service {
        let folder = dir.path().join("rec");
        let record =
            cortex_core::Record::open(Some(&folder), &KeySource::File, &SystemClock).unwrap();
        let uid = cortex_sys::uid();
        let token = "t".repeat(64);
        let state = Arc::new(State::new(record, token.clone(), uid, Roots::none()));
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let sock = dir.path().join("s.sock");
        let inner = api::router(state.clone());
        let uds_app = inner.clone().layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api::uds_guard::<State>,
        ));
        let tcp_app = inner.layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api::tcp_guard::<State>,
        ));
        let port = {
            let _g = rt.enter();
            let uds = crate::local::bind(&sock).unwrap();
            let std_tcp = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            std_tcp.set_nonblocking(true).unwrap();
            let port = std_tcp.local_addr().unwrap().port();
            let tcp = tokio::net::TcpListener::from_std(std_tcp).unwrap();
            rt.spawn(async move {
                let _ = axum::serve(
                    uds,
                    uds_app.into_make_service_with_connect_info::<api::Peer>(),
                )
                .await;
            });
            rt.spawn(async move {
                let _ = axum::serve(tcp, tcp_app).await;
            });
            port
        };
        state.set_api_port(port);
        Service {
            dir,
            _rt: rt,
            sock,
            port,
            token,
            state,
        }
    }

    impl Service {
        fn new() -> Self {
            start(tempfile::tempdir().unwrap())
        }
        /// The same record folder in a new service (a restart).
        fn restart(self) -> Self {
            let Self { dir, _rt: rt, .. } = self;
            drop(rt);
            let _ = std::fs::remove_file(dir.path().join("s.sock"));
            start(dir)
        }
        fn home(&self) -> PathBuf {
            self.dir.path().join("rec")
        }
        /// Over the socket (the shell, the CLI).
        #[allow(clippy::needless_pass_by_value, reason = "the same shape as `tcp`")]
        fn uds(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
            let r = client::request(
                &self.sock,
                method,
                path,
                body.as_ref(),
                false,
                Duration::from_secs(30),
            )
            .unwrap();
            (r.status, r.json())
        }
        /// Over 127.0.0.1 with the token (the page).
        fn tcp(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
            let mut s = std::net::TcpStream::connect(("127.0.0.1", self.port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            let payload = body.map(|b| b.to_string()).unwrap_or_default();
            write!(
                s,
                "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nx-cortex-token: {}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
                self.port,
                self.token,
                payload.len()
            )
            .unwrap();
            let mut raw = Vec::new();
            let _ = s.read_to_end(&mut raw);
            let text = String::from_utf8_lossy(&raw).into_owned();
            let status = text
                .split_whitespace()
                .nth(1)
                .and_then(|c| c.parse().ok())
                .unwrap_or(0);
            let body = text.split_once("\r\n\r\n").map_or("", |(_, b)| b);
            (
                status,
                serde_json::from_str(body.trim()).unwrap_or(Value::Null),
            )
        }
        fn page_ok(&self, method: &str, path: &str, body: Option<Value>) -> Value {
            let (st, v) = self.tcp(method, path, body);
            assert_eq!(st, 200, "{method} {path}: {v}");
            v
        }
        fn create(&self, touch_id: bool) -> Value {
            self.page_ok(
                "POST",
                "/api/lock/create",
                Some(json!({"username": "Lena", "password": PASSWORD, "touch_id": touch_id})),
            )
        }
        fn lock(&self) {
            let v = self.page_ok("POST", "/api/lock/lock", Some(json!({})));
            assert_eq!(v["lock"]["locked"], true);
        }
        fn unlock(&self, name: &str, password: &str) -> (u16, Value) {
            self.tcp(
                "POST",
                "/api/lock/unlock",
                Some(json!({"username": name, "password": password})),
            )
        }
    }

    /// Every route that returns record data, as the page would ask for it.
    const DATA: &[(&str, &str)] = &[
        ("GET", "/api/status"),
        ("GET", "/api/records"),
        ("GET", "/api/records/rec_x"),
        ("GET", "/api/search/nums?q=a"),
        ("GET", "/api/ledger"),
        ("GET", "/api/ledger/days"),
        ("GET", "/api/ledger/days/2026-12-01"),
        ("GET", "/api/blocks"),
        ("GET", "/api/viz/snapshot"),
        ("GET", "/api/viz/layout"),
        ("GET", "/api/answers/days"),
        ("GET", "/api/answers/returns"),
        ("GET", "/api/answers/seals"),
        ("GET", "/api/answers/directions"),
        ("GET", "/api/ui/view"),
        ("GET", "/api/jobs"),
        ("GET", "/api/stamping"),
        ("GET", "/api/anatomy/assignment"),
        ("GET", "/api/camera/bookmarks?view=anatomy"),
        ("GET", "/api/sources"),
        ("GET", "/api/live/gaps"),
        ("GET", "/api/exports"),
        ("GET", "/api/downloads"),
        ("GET", "/api/exclusions"),
        ("GET", "/api/not-mine"),
        ("GET", "/api/proof/1"),
        ("GET", "/api/lessons"),
        ("GET", "/api/lessons/les_x"),
        ("POST", "/api/lessons/les_x/confirm"),
        ("GET", "/api/inbox"),
        ("GET", "/api/inbox/counts"),
        ("POST", "/api/inbox/inb_x/dismiss"),
        ("GET", "/api/pulse"),
        ("GET", "/api/pulse/usage"),
        ("GET", "/api/learn/decks"),
        ("GET", "/api/learn/study/dck_x"),
        ("POST", "/api/learn/answer"),
        ("POST", "/api/learn/ankiconnect"),
        ("POST", "/api/learn/import"),
        ("GET", "/api/learn/stability"),
    ];

    #[test]
    fn a_record_without_a_profile_opens_as_before() {
        let s = Service::new();
        let v = s.page_ok("GET", "/api/lock", None);
        assert_eq!(v["locked"], false);
        assert_eq!(v["profile"], Value::Null);
        assert_eq!(v["touch_id_available"], false);
        for (m, p) in DATA {
            let (st, v) = s.tcp(m, p, None);
            assert_ne!(st, 423, "{m} {p}: {v}");
        }
        assert_eq!(v["start_film"], "full");
        assert_eq!(v["touch_id_auto_prompt"], true);
        // the settings of the start work without a profile too; nothing else does
        let v = s.page_ok(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"start_film": "off", "touch_id_auto_prompt": false})),
        );
        assert_eq!(
            (
                v["lock"]["start_film"].clone(),
                v["lock"]["touch_id_auto_prompt"].clone()
            ),
            (json!("off"), json!(false))
        );
        let (st, _) = s.tcp(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"login_at_start": false})),
        );
        assert_eq!(st, 409);
        // nothing to lock: the record stays open
        assert_eq!(s.tcp("POST", "/api/lock/lock", Some(json!({}))).0, 409);
        assert_eq!(s.tcp("GET", "/api/status", None).0, 200);
    }

    #[test]
    fn create_unlock_and_lock_guard_every_route_of_the_record() {
        let s = Service::new();
        let c = s.create(false);
        assert_eq!(c["lock"]["locked"], false);
        assert_eq!(c["lock"]["profile"]["username"], "Lena");
        assert_eq!(c["lock"]["profile"]["display_name"], "Lena");
        assert_eq!(c["recovery_key"].as_str().unwrap().split(' ').count(), 24);
        assert!(!c.to_string().contains(PASSWORD));
        // a second create is refused, a short password too
        let again = json!({"username": "Lena", "password": PASSWORD});
        assert_eq!(s.tcp("POST", "/api/lock/create", Some(again)).0, 409);
        assert_eq!(
            s.tcp(
                "POST",
                "/api/lock/create",
                Some(json!({"username": "x", "password": "short"}))
            )
            .0,
            400
        );
        assert_eq!(s.tcp("GET", "/api/status", None).0, 200);

        s.lock();
        for (m, p) in DATA {
            let (st, v) = s.tcp(m, p, None);
            assert_eq!(st, 423, "{m} {p}: {v}");
            assert_eq!(v["error"]["code"], "CORTEX_LOCKED");
            let (st, _) = s.uds(m, p, None);
            assert_eq!(st, 423, "socket {m} {p}");
        }
        for (m, p, b) in [
            ("POST", "/api/add", json!({"text": "secret marker"})),
            ("POST", "/api/viz/text", json!({"refs": [[0, 1]]})),
            ("POST", "/api/verify", json!({})),
        ] {
            assert_eq!(s.tcp(m, p, Some(b)).0, 423, "{m} {p}");
        }
        // what stays open says nothing of the record
        for p in ["/api/health", "/api/lock", "/api/memory", "/api/live"] {
            assert_eq!(s.tcp("GET", p, None).0, 200, "{p}");
        }
        assert_eq!(s.tcp("POST", "/api/session", Some(json!({}))).0, 200);

        // same answer for a wrong name and a wrong password
        let (a, va) = s.unlock("lena", "wrong horse battery");
        let (b, vb) = s.unlock("mika", PASSWORD);
        assert_eq!((a, b), (401, 401));
        assert_eq!(va, vb);
        assert_eq!(va["error"]["code"], "BAD_CREDENTIALS");
        assert_eq!(
            va["error"]["message"],
            "That name and password don't match."
        );
        let (st, v) = s.unlock("LENA", PASSWORD);
        assert_eq!(st, 200, "{v}");
        assert_eq!(v["lock"]["locked"], false);
        assert_eq!(v["lock"]["failures"], 0);
        for (m, p) in DATA {
            assert_ne!(s.tcp(m, p, None).0, 423, "{m} {p}");
        }
    }

    #[test]
    fn five_failures_cool_down_and_the_cooldown_survives_a_restart() {
        let s = Service::new();
        s.create(false);
        s.lock();
        for _ in 0..4 {
            assert_eq!(s.unlock("lena", "nope nope nope").0, 401);
        }
        let (st, v) = s.unlock("lena", "nope nope nope");
        assert_eq!(st, 429, "{v}");
        assert_eq!(v["error"]["code"], "COOLDOWN");
        let until = v["error"]["until"].as_i64().unwrap();
        assert!(until > s.state.now() + 25_000);
        // the right password waits too
        assert_eq!(s.unlock("lena", PASSWORD).0, 429);
        let s = s.restart();
        let v = s.page_ok("GET", "/api/lock", None);
        assert_eq!(v["locked"], true, "a restarted service starts locked");
        assert_eq!(v["cooldown_until"], until);
        assert_eq!(v["failures"], 5);
        assert_eq!(s.unlock("lena", PASSWORD).0, 429);
        assert_eq!(s.tcp("GET", "/api/records", None).0, 423);
    }

    #[test]
    fn forgot_password_needs_the_owner_check_of_the_shell_or_the_recovery_key() {
        let s = Service::new();
        let words = s.create(false)["recovery_key"]
            .as_str()
            .unwrap()
            .to_string();
        s.lock();
        let body = json!({"new_password": "a brand new password"});
        // standard mode without the owner check: refused
        assert_eq!(s.tcp("POST", "/api/lock/forgot", Some(body.clone())).0, 401);
        // the page cannot confirm the owner itself: that route is only on the socket
        assert_eq!(
            s.tcp("POST", "/api/lock/owner-confirmed", Some(json!({})))
                .0,
            404
        );
        assert_eq!(
            s.uds("POST", "/api/lock/owner-confirmed", Some(json!({})))
                .0,
            200
        );
        let (st, v) = s.tcp("POST", "/api/lock/forgot", Some(body.clone()));
        assert_eq!(st, 200, "{v}");
        assert_eq!(v["lock"]["locked"], false);
        // the grant was used once
        s.lock();
        assert_eq!(s.tcp("POST", "/api/lock/forgot", Some(body)).0, 401);
        assert_eq!(s.unlock("lena", PASSWORD).0, 401);
        assert_eq!(s.unlock("lena", "a brand new password").0, 200);

        // strict mode: only the recovery key
        let v = s.page_ok(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"mode": "strict"})),
        );
        assert_eq!(v["lock"]["strict"], true);
        assert!(!s.home().join("dev.key").exists(), "the plain key is gone");
        s.lock();
        s.uds("POST", "/api/lock/owner-confirmed", Some(json!({})));
        let (st, v) = s.tcp(
            "POST",
            "/api/lock/forgot",
            Some(json!({"new_password": "third password here"})),
        );
        assert_eq!(st, 409, "{v}");
        let (st, v) = s.tcp(
            "POST",
            "/api/lock/forgot",
            Some(json!({"new_password": "third password here", "recovery_key": "abandon ability able"})),
        );
        assert_eq!(st, 401, "{v}");
        let (st, v) = s.tcp(
            "POST",
            "/api/lock/forgot",
            Some(json!({"new_password": "third password here", "recovery_key": words})),
        );
        assert_eq!(st, 200, "{v}");
        assert_eq!(v["lock"]["locked"], false);
        assert!(s.state.gate().held_key().is_some(), "strict holds the key");
    }

    #[test]
    fn touch_id_goes_only_through_the_socket_and_a_stale_key_needs_the_password() {
        let s = Service::new();
        s.create(true);
        assert_eq!(
            s.page_ok("GET", "/api/lock", None)["touch_id_available"],
            false
        );
        // the shell says the Mac has a sensor; the page cannot say so
        assert_eq!(
            s.tcp(
                "POST",
                "/api/lock/device",
                Some(json!({"touch_id_available": true}))
            )
            .0,
            404
        );
        assert_eq!(
            s.uds(
                "POST",
                "/api/lock/device",
                Some(json!({"touch_id_available": true}))
            )
            .0,
            200
        );
        assert_eq!(
            s.page_ok("GET", "/api/lock", None)["touch_id_available"],
            true
        );
        // enrolment: the key goes to the shell over the socket, never to the page
        assert_eq!(
            s.tcp("POST", "/api/lock/touch-id/enroll", Some(json!({})))
                .0,
            404
        );
        let (st, v) = s.uds("POST", "/api/lock/touch-id/enroll", Some(json!({})));
        assert_eq!(st, 200, "{v}");
        let key = v["key"].as_str().unwrap().to_string();
        assert_eq!(key.len(), 64);
        assert_eq!(
            s.page_ok("GET", "/api/lock", None)["touch_id_enrolled"],
            true
        );
        s.lock();
        assert_eq!(
            s.uds("POST", "/api/lock/touch-id/enroll", Some(json!({})))
                .0,
            423
        );
        assert_eq!(
            s.tcp("POST", "/api/lock/touch-id", Some(json!({"key": key})))
                .0,
            404
        );
        let (st, v) = s.uds(
            "POST",
            "/api/lock/touch-id",
            Some(json!({"key": "00".repeat(32)})),
        );
        assert_eq!(
            (st, v["error"]["code"].as_str()),
            (401, Some("BAD_CREDENTIALS"))
        );
        let (st, v) = s.uds("POST", "/api/lock/touch-id", Some(json!({"key": key})));
        assert_eq!(st, 200, "{v}");
        assert_eq!(v["lock"]["locked"], false);
        // Touch ID turned off: the key no longer opens anything
        s.page_ok(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"touch_id": false})),
        );
        s.lock();
        assert_eq!(
            s.uds("POST", "/api/lock/touch-id", Some(json!({"key": key})))
                .0,
            401
        );
    }

    #[test]
    fn settings_follow_the_rules_of_spec_21() {
        let s = Service::new();
        s.create(false);
        // only while unlocked
        s.lock();
        assert_eq!(
            s.tcp(
                "PATCH",
                "/api/lock/settings",
                Some(json!({"display_name": "L"}))
            )
            .0,
            423
        );
        assert_eq!(s.unlock("lena", PASSWORD).0, 200);
        // right after a sign-in the sign-in at start may be turned off
        let v = s.page_ok(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"login_at_start": false, "display_name": "Lena B.", "touch_id_auto_prompt": false, "start_film": "short", "idle_lock_minutes": 5})),
        );
        assert_eq!(v["lock"]["start_film"], "short");
        let (st, _) = s.tcp(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"start_film": "loud"})),
        );
        assert_eq!(st, 400);
        assert_eq!(v["lock"]["login_at_start"], false);
        assert_eq!(v["lock"]["touch_id_auto_prompt"], false);
        assert_eq!(v["lock"]["profile"]["display_name"], "Lena B.");
        let profile: Value =
            serde_json::from_slice(&std::fs::read(s.home().join("profile.json")).unwrap()).unwrap();
        assert_eq!(profile["display_name"], "Lena B.");
        {
            let r = s.state.db().reader().unwrap();
            let get = |k: &str| cortex_core::db::get_setting(&r, k).unwrap();
            assert_eq!(get("profile.display_name"), Some(json!("Lena B.")));
            assert_eq!(get("security.login_at_start"), Some(json!(false)));
            assert_eq!(get("security.touch_id"), Some(json!(false)));
            assert_eq!(get("security.touch_id_auto_prompt"), Some(json!(false)));
            assert_eq!(get("security.idle_lock_minutes"), Some(json!(5)));
        }
        // without the sign-in at start a restarted service is open
        let s = s.restart();
        assert_eq!(s.page_ok("GET", "/api/lock", None)["locked"], false);
        // turning it on is free; turning it off again needs a fresh confirmation
        s.page_ok(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"login_at_start": true})),
        );
        let (st, v) = s.tcp(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"login_at_start": false})),
        );
        assert_eq!(st, 401, "{v}");
        let (st, _) = s.tcp(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"login_at_start": false, "password": "wrong password!"})),
        );
        assert_eq!(st, 401);
        s.page_ok(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"login_at_start": false, "password": PASSWORD})),
        );
        // strict mode keeps it on, and refuses to turn it off
        s.page_ok(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"mode": "strict", "password": PASSWORD})),
        );
        let v = s.page_ok("GET", "/api/lock", None);
        assert_eq!(
            (v["strict"].clone(), v["login_at_start"].clone()),
            (json!(true), json!(true))
        );
        let (st, _) = s.tcp(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"login_at_start": false, "password": PASSWORD})),
        );
        assert_eq!(st, 409);
        // back to standard: the plain key is written again
        s.page_ok(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"mode": "standard", "password": PASSWORD})),
        );
        assert!(s.home().join("dev.key").exists());
        assert!(s.state.gate().held_key().is_none());
    }

    #[test]
    fn agents_on_the_socket_read_while_locked_only_when_allowed() {
        let s = Service::new();
        s.create(false);
        s.lock();
        assert_eq!(s.uds("GET", "/api/status", None).0, 423);
        cortex_core::db::set_setting(
            &s.state.db().writer(),
            "security.agents_read_while_locked",
            &json!(true),
            s.state.now(),
        )
        .unwrap();
        assert_eq!(s.uds("GET", "/api/status", None).0, 200);
        // the page never does
        assert_eq!(s.tcp("GET", "/api/status", None).0, 423);
    }

    #[test]
    fn only_the_lock_events_go_out_while_locked() {
        for k in ["lock.state", "service.state", "memory.pressure"] {
            assert!(event_open(k));
        }
        for k in [
            "records.added",
            "job.progress",
            "seal.block",
            "source.state",
            "settings.changed",
        ] {
            assert!(!event_open(k), "{k}");
        }
    }

    #[test]
    fn strict_mode_starts_sealed_and_only_an_unlock_gives_the_key() {
        let s = Service::new();
        s.create(false);
        let mk = s.state.gate().master().unwrap();
        s.page_ok(
            "PATCH",
            "/api/lock/settings",
            Some(json!({"mode": "strict", "password": PASSWORD})),
        );
        let home = s.home();
        drop(s.state.clone());
        // the record cannot be opened without the unlock, and no new key is made
        let err =
            cortex_core::Record::open(Some(&home), &KeySource::File, &SystemClock).unwrap_err();
        assert!(matches!(err, cortex_core::Error::Locked), "{err}");
        assert!(!home.join("dev.key").exists());
        let gate = Arc::new(Gate::new(&home, KeySource::File, 0));
        assert!(gate.is_locked());
        let sealed = Arc::new(Sealed::new(gate.clone(), "t".repeat(64), 0));
        let app = sealed.router();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let call = |method: &str, path: &str, body: Value| {
            use tower_service::Service as _;
            let req = axum::http::Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .body(axum::body::Body::from(body.to_string()))
                .unwrap();
            let mut app = app.clone();
            rt.block_on(async move {
                let r = app.call(req).await.unwrap();
                let st = r.status().as_u16();
                let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
                (
                    st,
                    serde_json::from_slice::<Value>(&b).unwrap_or(Value::Null),
                )
            })
        };
        assert_eq!(call("GET", "/api/records", Value::Null).0, 423);
        assert_eq!(call("GET", "/api/health", Value::Null).0, 200);
        assert_eq!(call("GET", "/api/lock", Value::Null).1["strict"], true);
        assert_eq!(
            call(
                "POST",
                "/api/lock/unlock",
                json!({"username": "lena", "password": "nope nope"})
            )
            .0,
            401
        );
        let (st, v) = call(
            "POST",
            "/api/lock/unlock",
            json!({"username": "lena", "password": PASSWORD}),
        );
        assert_eq!(st, 200, "{v}");
        assert_eq!(*gate.held_key().unwrap(), *mk);
        // until the record is open, the rest is "being opened"
        assert_eq!(call("GET", "/api/records", Value::Null).0, 503);
        let r = cortex_core::Record::open_with_key(&home, &mk, &KeySource::File, &SystemClock);
        assert!(r.is_ok());
    }

    #[cfg(feature = "test-unlock")]
    #[test]
    fn test_unlock_signs_in_with_the_fixture_password() {
        let s = Service::new();
        let pw = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cortex-core/tests/fixtures/lock/test-password.txt"
        ))
        .unwrap();
        s.page_ok(
            "POST",
            "/api/lock/create",
            Some(json!({"username": "test", "password": pw.trim()})),
        );
        s.lock();
        let v = s.page_ok("POST", "/api/lock/test-unlock", Some(json!({})));
        assert_eq!(v["lock"]["locked"], false);
        assert_eq!(TEST_UNLOCK_MARKER, "CORTEX_TEST_UNLOCK_V1");
    }
}

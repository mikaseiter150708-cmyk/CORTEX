# Lock API (spec 06 "Touch-ID-Sperre", spec 21 §5) — contract between service, app shell and page

Written before the build so that the three parts can be built at the same time. The `lock` package owns
the service and shell side and may refine this file; the page side (`signin` package) builds against it.
Times in ms since the epoch (UTC). Errors as everywhere: `{"error": {"code", "message", "retryable", "hint"?}}`.

## State

`GET /api/lock` → `Lock`, answered while locked:

```json
{
  "locked": true,
  "profile": {"username": "lena", "display_name": "Lena", "touch_id": true, "created_at": 1796115600000},
  "strict": false,
  "touch_id_available": true,
  "login_at_start": true,
  "cooldown_until": null,
  "failures": 0,
  "touch_id_auto_prompt": true,
  "start_film": "full",
  "touch_id_enrolled": true
}
```

- `touch_id_enrolled` (added by `lock`): the shell holds a Touch-ID key for this record. Without it the
  shell answers `NEEDS_PASSWORD` without a prompt.
- `touch_id_available` is what the shell last told the service (`POST /api/lock/device`, socket only); a
  service without a shell (the page in a browser) says `false`.
- `strict` is `security.lock_mode = strict` (06 §6): the plain master key is gone; before the first unlock
  the service runs sealed (only `/api/health` and `/api/lock…`; every other route `423`, or `503`
  `CORTEX_UNAVAILABLE` retryable for the moment the record is being opened after the unlock), and a lock
  restarts it sealed.

- `touch_id_auto_prompt` (`security.touch_id_auto_prompt`, default true) and `start_film`
  (`start.film`: `full|short|off`, default `full`) are settings the page needs *before* a sign-in
  (21 §2 act C, §1), so the lock carries them (added by the `signin` package; the page reads them with
  these defaults when an older service leaves them out). With a profile they live in `lock.json`
  (readable in the sealed service too) and are mirrored into the settings table; without a profile in
  the settings table, and `PATCH /api/lock/settings` accepts just these two (and `idle_lock_minutes`).

- `profile` is `null` before the first start ("Create your cortex"); it comes from `profile.json` (mode
  600, unencrypted: username, display name, Touch-ID flag, created) and never holds a secret.
- While `locked` is true every route that returns record data (records, search, viz snapshot and
  text, ledger entries, memory views, hub details with content) answers `423 CORTEX_LOCKED`. The page
  shows nothing of the record before a successful sign-in (21 §0.2).

## Actions

| Method | Path | Body | Answer | Errors |
|---|---|---|---|---|
| POST | `/api/lock/create` | `{username, password, touch_id}` | `{lock: Lock, recovery_key}` — shown once | 409 a profile exists · 400 password < 8 |
| POST | `/api/lock/unlock` | `{username, password}` | `{lock: Lock}` | 401 `BAD_CREDENTIALS` (same for a wrong name or a wrong password) · 429 `COOLDOWN` `{until}` |
| POST | `/api/lock/lock` | `{}` | `{lock: Lock}` | – |
| POST | `/api/lock/forgot` | `{recovery_key?, new_password}` (standard mode: after the owner check in the shell) | `{lock: Lock}` | 401 · 409 strict mode needs the recovery key |
| PATCH | `/api/lock/settings` | `{login_at_start?, touch_id?, touch_id_auto_prompt?, start_film?, display_name?, mode?, idle_lock_minutes?, password?}` (only while unlocked; turning the sign-in off and changing `mode` need a fresh confirmation: a sign-in, Touch ID or the owner check in the last 60 s, or `password` in this body) | `{lock: Lock}` | 423 · 409 strict / no profile · 401 not fresh or wrong password · 400 |

Socket-only routes (the shell and the CLI on `run/cortexd.sock`; over TCP they answer 404, so the page can
never reach them):

| Method | Path | Body | Answer |
|---|---|---|---|
| POST | `/api/lock/touch-id` | `{key}` (hex, 32 B, read from the keychain after the finger) | `{lock}` · 401 stale key · 429 |
| POST | `/api/lock/touch-id/enroll` | `{}` (unlocked, profile wants Touch ID) | `{key}` — goes straight into the keychain |
| POST | `/api/lock/device` | `{touch_id_available}` | `{lock}` |
| POST | `/api/lock/owner-confirmed` | `{}` (after `.deviceOwnerAuthentication`) | `{ok}` — one standard-mode `forgot` without the recovery key, valid 60 s |
| POST | `/api/lock/test-unlock` | `{}` — only in debug builds with the feature `test-unlock` | `{lock}` |

- `forgot` without `recovery_key` in standard mode answers 401 `UNAUTHENTICATED` until the shell's owner
  check came in. The recovery key is 24 English words (BIP-39 list, 256 bits); case, line breaks and
  dashes are ignored when it is typed back. Wrong recovery keys count towards the cool-down.
- `idle_lock_minutes` is `security.idle_lock_minutes` (06 §6, default 15, 0 = never): no request of the
  person for that long locks the record.
- While locked the event stream sends only `lock.state`, `service.state` and `memory.pressure`.

- Passwords travel only in the body of these requests over the local socket or loopback, are never
  logged, never echoed, never stored in the page (no `localStorage`, no store field) and are zeroized in
  the service after Argon2id (t = 3, p = 4, m = 64 MiB, salt 16 B; XChaCha20-Poly1305 wraps the master key).
- Cool-down after 5 failures, growing exponentially up to 15 minutes (spec 06). The 429 body carries
  the end as `{"error": {"code": "COOLDOWN", …, "until": <ms>}}` (the page also accepts a top-level `until`).
- Error codes the page relies on: 401 `BAD_CREDENTIALS`, 429 `COOLDOWN`; for the other refusals it reads
  the status (409, 400) and never shows the service's message text.

## A lock while the window is open (21 §1)

The page learns of it in three ways and then clears its record state and returns to the sign-in:
- the service's event stream sends `lock.state` with `{"locked": true}`;
- any record route answers 423 `CORTEX_LOCKED`;
- the shell runs `window.dispatchEvent(new Event('cortex:locked'))` in the page (screen lock, sleep, a
  switch of the macOS user, "Lock CORTEX" `⌘⇧L` in the app menu and in the menu-bar item — `⌘⇧L` as in
  spec 06 and 21 §1; the shell owns the shortcut, the page need not listen for keys).

## Touch ID (app shell)

The page cannot call LocalAuthentication. The shell offers a Tauri command:

- `invoke('lock_touch_id', { reason: 'unlock your cortex' })` → `{ok: true}` once the service is unlocked,
  `{ok: false, code: 'CANCELLED' | 'NO_MATCH' | 'NOT_AVAILABLE' | 'NEEDS_PASSWORD'}` otherwise
  (`NEEDS_PASSWORD`: never set up, a stale key, macOS's biometry lockout, or strict mode after the set of
  fingers changed; the password is needed once and the shell sets Touch ID up again by itself).
  Called while the record is open (right after `create` with `touch_id: true`, or after turning Touch
  ID on) it sets Touch ID up with one finger. Without that call the shell sets it up without a prompt
  the next time a window is built or the shell locks the record.
- How the key travels: the service wraps the master key with a random 32-byte Touch-ID key; the shell
  keeps that key in the keychain (`app.cortex.touch-id`, account = record folder; a signed build in the
  data-protection keychain behind `.biometryCurrentSet` in strict, `.biometryAny` in standard mode) and
  sends it to the service only over the Unix socket. It never goes over HTTP or through the page.
- `invoke('touch_id_available')` → bool (also told to the service).
- `invoke('lock_owner_check', { reason })` → `{ok}` — the Mac owner's confirmation (`.deviceOwnerAuthentication`)
  for "Forgot password?" in standard mode.
- In the browser (development) both are missing; the page then hides the Touch-ID button.

## Development and tests

- Debug builds of the service have a Cargo feature `test-unlock` (21 §5) that unlocks with the test
  password from `crates/cortex-core/tests/fixtures/lock/test-password.txt` (`POST /api/lock/test-unlock`,
  the profile must have been created with that password) — for `demo.mjs`, tests and the gate. A
  release build with the feature does not compile; `scripts/check_no_test_unlock.sh [binary]` proves a
  release binary has no trace of it (`--expect-present` shows on a debug binary with the feature that
  the check sees it).
- A record without `profile.json` is never locked (development, tests, the demo record, ramcheck's
  records) until a profile is created on it.
- Measuring release builds (`ramcheck`) needs no back door: on its own record it creates a profile with
  a known test password through `POST /api/lock/create` and signs in through `POST /api/lock/unlock`.
- The real record (`~/Library/Application Support/CORTEX`) and the v1 record are never touched.

# Releasing CORTEX (spec 07 §8.6, §8.7)

What is built and what only the owner can do.

The Mac app is for an Apple silicon Mac (M1 or newer) with macOS 13 or later: one architecture,
arm64 (owner decision, D-106). The release file is `CORTEX_<version>_aarch64.dmg`.

## Ready without the owner

| Piece | Where | State |
|---|---|---|
| App bundle `CORTEX.app` with the sidecars `cortex`, `cortex-verify` and `cortex-llm` (the built-in AI's helper), the launchd plist in `Contents/Library/LaunchAgents`, usage texts, entitlements | `app/src-tauri/tauri.bundle.conf.json`, `Info.plist`, `entitlements.plist`, `launchd/` | built by `scripts/bundle.sh aarch64` |
| Sidecars for Apple silicon only (owner, D-106); the helper's llama.cpp with Metal, all binaries arm64 for macOS 13 (`scripts/bundle.sh` stops when a binary is not arm64 only) | `scripts/build-sidecars.sh aarch64` | built |
| Ad-hoc signature (hardened runtime) and a plain `.dmg` (hdiutil, with an Applications link and the install note) | `scripts/bundle.sh aarch64` | built: `CORTEX_<version>_aarch64.dmg` |
| Updater: `tauri-plugin-updater`, registered only when the configuration names a key and an address; checks at start and every 6 h only while `updates.check` is on; a download whose signature does not match is never installed | `app/src-tauri/src/updates.rs` | wired, tested with a local fake server (D-102) |
| Product acceptance run (install from the `.dmg` → Set Up → Record Live → … → views) | `scripts/dod_run.mjs` | log in `docs/logs/phase7/dod_run.log` |
| Release script that checks the identity first and stops with a list of what is missing | `scripts/release.sh [--check]` | stops at the identity |
| The team-id build builds clean (the per-request app proof of D-109 replaced the old build guard on `CORTEX_TEAM_ID`); service and app share one rule for "team build" — a team id that is not ten uppercase letters or digits does not compile, and `release.sh` stops on it before building (D-113); the signing adds the app's keychain access group `<TEAMID>.app.cortex.desktop` and signs `cortex` as `app.cortex.service`, the only service the team-built app talks to | `scripts/release.sh --standin-build` (`cargo build --release` of service and app with the stand-in team id `STANDIN001`, stops on any warning; nothing signed) | proven: `docs/logs/phase7/spec07_release_dry_run.log` |
| The app talks only to its own service (D-113): before it sends anything on the socket it checks who answers — in the unsigned build the code hash of the `cortex` that `bundle.sh` signed first and built into the app; every proof names its request and the service | `app/src-tauri/src/peer.rs`, `scripts/bundle.sh` | proven through the bundle: step 9 of `docs/logs/phase7/d109_adhoc_bundle_trust.log` |
| The unsigned test build's own trust path (the person's password pins the app, D-109) and the socket relay refused (D-113) | `scripts/adhoc_trust_test.sh` on the `.dmg` (with `scripts/socket_relay.py`) | proven: `docs/logs/phase7/d109_adhoc_bundle_trust.log` |
| Manual fallback for signing/notarising | `scripts/notarize.sh` | stops at the identity |
| Updater manifest `latest.json` | `scripts/make-latest-json.mjs` | needs the update host |
| CI: rust, rust-x86 (the core crates' tests on an Intel runner; no Intel app is shipped), web, demo, verify-standalone (Linux/Windows/macOS), bundle smoke | `.github/workflows/ci.yml` | written, not run here |
| Release workflow on tag `v*` (temporary keychain, notarisation, draft release) | `.github/workflows/release.yml` | written, needs the secrets |
| Install guide with "Open Anyway" (EN + DE) | `docs/INSTALL.md` | done |

## What the owner must do (once)

Apple Developer Program membership (99 USD a year) is the precondition for all of it.

1. **Developer ID certificate.** developer.apple.com → Certificates → **+** → *Developer ID
   Application* (not "Apple Development", not "Mac App Distribution"). Create the CSR with Keychain
   Access (Certificate Assistant → Request a Certificate…), upload it, download the certificate and
   double-click it. `security find-identity -v -p codesigning` must then list
   `Developer ID Application: <Name> (<TEAMID>)`.
2. **App Store Connect API key** for notarisation: App Store Connect → Users and Access →
   Integrations → App Store Connect API → **+**, role *Developer*. Note the Issuer ID and Key ID,
   download `AuthKey_<KEYID>.p8` (only possible once).
3. **Updater key.** `npx tauri signer generate -w ~/.tauri/cortex-updater.key` (choose a password).
   Keep the private key and password safe: every future update must be signed with it.
4. **Update host.** Choose where `latest.json` and the archives will live (e.g. GitHub releases of
   the repository: `https://github.com/<org>/cortex/releases/latest/download/latest.json`).
5. **Fill in** `app/src-tauri/tauri.release.conf.json`: `bundle.macOS.signingIdentity` (the
   certificate's full name), `plugins.updater.pubkey` (content of `~/.tauri/cortex-updater.key.pub`),
   `plugins.updater.endpoints` (the URL of step 4).
6. **Nothing to add for the updater**: it is in the app (D-102). With the key and the address of
   step 5 filled in, a release build carries it; without them it has none. The page's line
   "Update x.y.z ready · Restart" (`app/src/shell/UpdateLine.tsx`, on the app's
   `cortex:update-ready`) and the service route `POST /api/service/restart?after_update=1` with the
   `pre-update` copy of the database (07 §8.7, `p7_tests.rs`) are built (D-106). The SMAppService
   Swift bridge of 07 §1.6 is not written; the app registers the service with the launchd plist
   (`cortex service install`).
7. **Secrets for CI** (repository settings → Secrets): `APPLE_CERTIFICATE` (base64 of the `.p12`
   exported from Keychain Access with its private key), `APPLE_CERTIFICATE_PASSWORD`,
   `APPLE_SIGNING_IDENTITY`, `APPLE_TEAM_ID`, `APPLE_API_ISSUER`, `APPLE_API_KEY`,
   `APPLE_API_KEY_P8` (content of the `.p8`), `TAURI_SIGNING_PRIVATE_KEY`,
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `KEYCHAIN_PASSWORD` (any new password).
   `APPLE_TEAM_ID` is exactly the ten uppercase letters or digits of the team id — no space, no
   line break: `release.sh` stops on anything else, and the code does not build with it (D-113).

## Per release

Locally: set the variables named at the top of `scripts/release.sh`, run `scripts/release.sh --check`
(nothing is built or sent), then the one command:

```sh
scripts/release.sh
```

It builds the same Apple silicon app as `scripts/bundle.sh aarch64` (with your team id built into the
service and the app: the service then trusts only your team's app, which proves each request with a
key in its own keychain access group — D-109 — and the app talks only to your team's service —
D-113), then signs inside out — `cortex` with the identifier `app.cortex.service`, `cortex-verify`,
the helper `cortex-llm` with its own identifier `app.cortex.llm`, then the app — makes the `.dmg` with hdiutil, notarises it, staples app
and image, and only then packs and signs the updater archive of the stapled app and writes
`latest.json`. Or push a tag `v<version>`: the release
workflow does the same and leaves a **draft** release; publishing it is a click by the owner.

One thing to check by hand on the first signed build: `codesign -d --entitlements - CORTEX.app`
names `<TEAMID>.app.cortex.desktop` (release.sh stops otherwise), and the app opens its window after
the first sign-in without asking again at the next start (its key was stored in the group).

Checks (07 tests 49–51): `lipo -archs` shows `arm64` (only) for app and sidecars; `spctl --assess`
says *Notarized Developer ID*; `stapler validate` ok; an update n → n+1 with the test key installs,
a changed archive is refused, the `pre-update` database copy exists and `cortex verify` is green.

## Windows (D-104, D-105)

What is ready without the owner:

| Piece | Where | State |
|---|---|---|
| NSIS installer `CORTEX_<version>_x64-setup.exe` (per user, WebView2 bootstrapper inside, sidecars `cortex.exe`, `cortex-verify.exe`, `cortex-llm.exe`) | `app/src-tauri/tauri.win-bundle.conf.json`, `scripts/build-sidecars-windows.sh` | built on the Windows runner, unsigned, kept as the artifact `cortex-windows-installer` |
| Windows CI: clippy `-D warnings`, `cargo test --workspace`, installer, smoke run | `.github/workflows/windows.yml`, `scripts/win_smoke.mjs` | runs on every push of `scripts/ci_push.sh`; logs in `docs/logs/phase7/windows_*.log` |

What the owner must do for a signed Windows release:

1. **A code-signing identity.** Either Microsoft's *Trusted Signing* (an Azure account; the
   certificate lives in Azure and is used through `signtool` with the Trusted Signing plug-in) or a
   code-signing certificate from a certificate authority (OV or EV; today's certificates come on a
   hardware token or in a cloud HSM). SmartScreen trusts a new publisher only after downloads build
   a reputation; EV and Trusted Signing get there faster.
2. **Tell the bundle how to sign.** In `app/src-tauri/tauri.win-bundle.conf.json` under
   `bundle.windows`: either `"certificateThumbprint"` (the certificate in the Windows store of the
   build machine) with `"digestAlgorithm": "sha256"` and `"timestampUrl"` (the CA's time-stamp
   server), or `"signCommand"` (the Trusted Signing command line). Tauri then signs the app, the
   sidecars and the installer.
3. **The updater for Windows.** Set `"createUpdaterArtifacts": true` in the same file and give the
   build the updater's private key (`TAURI_SIGNING_PRIVATE_KEY`, the same key as for the Mac). The
   installer's `.sig` goes into `latest.json` under `windows-x86_64` (`scripts/make-latest-json.mjs`
   names the Mac only today).
4. **Recognising the signed app (code, not the owner).** On the Mac the service recognises the app
   by its Developer ID; on Windows the counterpart — the Authenticode publisher of the process at
   the other end of the pipe, checked with `WinVerifyTrust` — is not built yet (open item, D-104).
   Until it is, the release app is not the person on Windows either, exactly as the Mac build waits
   for its team id (docs/SECURITY.md, open item 10).
5. **Build:** Actions → *windows* → *Run workflow* on the release commit (or push it with
   `scripts/ci_push.sh`), download the artifact `cortex-windows-installer`, and check it with
   `signtool verify /pa /v CORTEX_<version>_x64-setup.exe` on a Windows machine.

## Until then

`scripts/bundle.sh` gives an ad-hoc signed app and `.dmg`: the **unsigned test build** (Settings →
About says so). Gatekeeper asks once (docs/INSTALL.md, "Open Anyway"). Its window works after the
person's first sign-in, which pins that copy of the app (D-109); the app in turn talks only to the
`cortex` it was bundled with, whose code hash `bundle.sh` builds into it (D-113); what it protects less is in
docs/SECURITY.md, "The unsigned test build". The updater stays off in this state (07 §8.7: without a stable signature every
update would break the keychain approvals).

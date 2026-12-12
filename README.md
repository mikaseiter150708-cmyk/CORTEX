# CORTEX

*Your private record, sealed as it happens.* — [Deutsch](README.de.md)

CORTEX is a local layer between you and every AI you work with. It takes in what was said and
written (AI conversations, notes, files), **seals** every entry the moment it is written, and gives
it back twice:

- **as memory for your AI** — lessons, facts, preferences, decisions and dead ends reach Claude
  Code and other agents before they answer (MCP server, hooks, recall), so a mistake corrected once
  is not made again;
- **as a dated record for you** — every entry sits in a hash chain, each day is sealed into a block
  and stamped by public time-stamp services, and any entry can be proven to a stranger with a small
  proof file that needs no CORTEX to check.

Everything stays on your Mac. The record is encrypted (SQLCipher, key in the keychain), the service
listens on `127.0.0.1` only, and nothing leaves the Mac unless you switch it on under
**Settings → What can leave this Mac**.

## Install

Download `CORTEX_<version>_aarch64.dmg`, open it, drag CORTEX into Applications, open it. Until the
app is notarised by Apple, macOS asks once: see **[docs/INSTALL.md](docs/INSTALL.md)** ("Open
Anyway").

**The `.dmg` testers get today is the unsigned test build** (Settings → About says so). It works
fully; your password at the first sign-in pins that copy of the app to your record. What it
protects less than the signed build is listed in [docs/INSTALL.md](docs/INSTALL.md) ("What the
unsigned test build protects less") and in [docs/SECURITY.md](docs/SECURITY.md). The first start sets up the background service and an empty record, then shows the
start film, the sign-in and a short onboarding (sources, AI mode, start).

Requirements: an Apple silicon Mac (M1 or newer), macOS 13 Ventura or later.

### Windows

Download `CORTEX_<version>_x64-setup.exe` and run it. It installs for your Windows user only (no
administrator needed) and brings the WebView2 runtime if Windows does not have it yet. Until the
installer is signed, Windows SmartScreen asks once: see **[docs/INSTALL.md](docs/INSTALL.md)**
("More info → Run anyway").

Requirements: Windows 10 or 11, 64-bit (x64). On Windows the record lives in `%APPDATA%\CORTEX`,
only your Windows user can open it, and its key is kept by Windows Credential Manager. Sign-in is
your CORTEX password (no Touch ID; Windows Hello is not in this version). The tray icon takes the
place of the menu bar icon. The built-in AI is not offered on Windows yet. What differs from the Mac
and what is not done is listed in [docs/reviews/phase7_w.md](docs/reviews/phase7_w.md).

## The command line

The app places a `cortex` command (07 §4). A few of its commands:

| Command | Does |
|---|---|
| `cortex status` | service, counts, ledger head, last block |
| `cortex add "text"` | a new entry, sealed now |
| `cortex recall <task>` | the memory your AI gets for a task |
| `cortex verify` | checks the whole chain, day by day |
| `cortex prove <seq>` | a proof file for one entry (`cortex-verify` checks it anywhere) |
| `cortex export --format zip` | the Preservation Package: everything in open formats, checkable without CORTEX |
| `cortex backup --to /Volumes/Disk` | an encrypted backup (passphrase) |
| `cortex restore <file> --home <folder>` | restore a backup into an empty folder |
| `cortex doctor [--fix]` | checks the installation and repairs what needs no question |
| `cortex logs` | log lines (never content) |

## Your data, outside CORTEX

`cortex export --format zip` writes a BagIt package with your records as JSON Lines, notes as
Markdown, the full ledger with every sealed entry and day block, the public time stamps, a README in
English and German, and a checker in plain Python 3:

```sh
python3 data/verify/verify_archive.py      # inside the unpacked package
```

It recomputes every hash and prints OK/FAIL per check. It works in fifty years on a computer that
has never heard of CORTEX.

## Building from source

```sh
scripts/gate.sh                 # the quality gate: fmt, clippy, tests, web checks
scripts/bundle.sh aarch64       # CORTEX.app + an ad-hoc signed .dmg (arm64) in target/aarch64-apple-darwin/release/bundle
scripts/ship_check.sh           # export, backup, restore, doctor on a throw-away record
scripts/release.sh --check      # what a signed, notarised release still needs
```

Windows (x64): `scripts/build-sidecars-windows.sh`, then `npx tauri build --bundles nsis --config
src-tauri/tauri.win-bundle.conf.json` in `app/` on a Windows machine with Visual Studio's C++ tools and
Strawberry Perl; `.github/workflows/windows.yml` does exactly this, tests and smoke-tests the installer.

Toolchain: Rust (stable, see `rust-toolchain.toml`), Node 22. The specification is in `spec/`,
decisions in `docs/DECISIONS.md`, progress in `docs/PROGRESS.md`. Releases: `docs/RELEASE.md`.

## Privacy

No telemetry. No account. Logs never contain what you wrote (fields like `text`, `prompt`, `query`
are replaced by length and hash). Crash reports stay in `~/Library/Logs/CORTEX/` and are never sent.
CORTEX sells nothing and sends nothing for training.

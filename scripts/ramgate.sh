#!/usr/bin/env bash
# The memory step of the gate (spec/20_wenig_ram.md §1): builds what is shipped (release binaries, the
# bundled page) and runs scripts/ramcheck.mjs on the 100,000-entry demo record. Any measured scenario
# over its budget is a failure. The app window opens without taking the focus; it has to be visible
# on the built-in display for the "window open" values to mean anything (ramcheck says whether it was).
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/.local/node/bin:$PATH"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
cargo build --release -q -p cortex -p cortex-demo
( cd app && npm run build >/dev/null && npx tauri build --no-bundle >/dev/null 2>&1 )
node scripts/ramcheck.mjs --check --scenarios background,idle,load,hidden,round,closed,reopen "$@"

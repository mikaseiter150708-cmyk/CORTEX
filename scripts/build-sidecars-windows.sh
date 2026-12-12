#!/usr/bin/env bash
# Windows x64 (D-105): the service binary `cortex`, the standalone checker `cortex-verify` and the
# built-in AI's helper `cortex-llm` (llama.cpp on the CPU, AVX2 class, MSVC; D-104) as Tauri sidecars,
# named <name>-x86_64-pc-windows-msvc.exe in app/src-tauri/binaries/ (git-ignored). Runs on the
# Windows CI runner (Git Bash, MSVC from the runner image). The llama.cpp source must be in
# crates/cortex-llm/vendor (scripts/fetch_llama_cpp.sh).
set -euo pipefail
cd "$(dirname "$0")/.."
T=x86_64-pc-windows-msvc
OUT=app/src-tauri/binaries
mkdir -p "$OUT"
cargo build --release -p cortex -p cortex-verify --target "$T"
# on its own: in the same cargo run the `engine` feature would reach the service's copy of the crate
cargo build --release -p cortex-llm --features engine --target "$T"
for b in cortex cortex-verify cortex-llm; do cp "target/$T/release/$b.exe" "$OUT/$b-$T.exe"; done
# the release binary must not carry the development unlock (spec 21 §5) or identity (spec 23 §2)
if grep -a -q "test-unlock" "$OUT/cortex-$T.exe"; then echo "FAIL: cortex.exe contains test-unlock"; exit 1; fi
if grep -a -q "CORTEX_DEV_IDENTITY_V1" "$OUT/cortex-$T.exe"; then echo "FAIL: cortex.exe contains the dev identity"; exit 1; fi
ls -l "$OUT"

#!/usr/bin/env bash
# 07 §8.5: the service binary `cortex`, the standalone checker `cortex-verify` and the built-in AI's
# helper `cortex-llm` (spec 22 §4, llama.cpp with Metal) as Tauri sidecars, named
# <name>-<target triple> in app/src-tauri/binaries/ (git-ignored).
#   scripts/build-sidecars.sh [aarch64]
# The Mac app ships for Apple silicon only (owner, D-106). x86_64 and universal still build for a
# developer's look (`x86_64`, `universal`), but no shipped bundle uses them.
# The llama.cpp source must be in crates/cortex-llm/vendor (scripts/fetch_llama_cpp.sh).
# CORTEX_TEAM_ID (release.sh sets it from APPLE_TEAM_ID) is built into `cortex`: without it no
# process can be the app in a release build (fail closed, D-066).
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
ARCH="${1:-$(uname -m | sed 's/arm64/aarch64/')}"
JOBS="${CARGO_BUILD_JOBS:-3}"
# every binary says macOS 13 (LC_BUILD_VERSION minos), the bundle's minimum (07 §8.7)
export MACOSX_DEPLOYMENT_TARGET=13.0
BINS="cortex cortex-verify cortex-llm"
OUT=app/src-tauri/binaries
# cargo's output folder (CARGO_TARGET_DIR when set, e.g. a shared folder of several worktrees)
TGT="${CARGO_TARGET_DIR:-target}"
mkdir -p "$OUT"
build() {
  local triple="$1-apple-darwin"
  CARGO_BUILD_JOBS="$JOBS" CARGO_INCREMENTAL=0 nice -n 15 cargo build --release -p cortex -p cortex-verify \
    --target "$triple"
  # on its own: in the same cargo run the `engine` feature would reach the service's copy of the
  # crate too and link llama.cpp (and Metal) into `cortex`
  CARGO_BUILD_JOBS="$JOBS" CARGO_INCREMENTAL=0 nice -n 15 cargo build --release -p cortex-llm \
    --features engine --target "$triple"
  for b in $BINS; do cp "$TGT/$triple/release/$b" "$OUT/$b-$triple"; done
}
case "$ARCH" in
  aarch64|x86_64) build "$ARCH" ;;
  universal)
    build aarch64; build x86_64
    for b in $BINS; do
      lipo -create -output "$OUT/$b-universal-apple-darwin" \
        "$OUT/$b-aarch64-apple-darwin" "$OUT/$b-x86_64-apple-darwin"
      lipo -archs "$OUT/$b-universal-apple-darwin"
    done ;;
  *) echo "use aarch64, x86_64 or universal"; exit 2 ;;
esac
# the release binary must not carry the development unlock (spec 21 §5)
for f in "$OUT"/cortex-*-apple-darwin; do
  case "$f" in *verify*|*llm*) continue ;; esac
  if strings "$f" | grep -q "test-unlock"; then echo "FAIL: $f contains test-unlock"; exit 1; fi
done
ls -l "$OUT"

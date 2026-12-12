#!/usr/bin/env bash
# Spec 21 §5 and §10 test 16: a release build of the service has no development unlock.
#
#   scripts/check_no_test_unlock.sh [binary]          default: target/release/cortex
#   scripts/check_no_test_unlock.sh --expect-present <binary>
#
# The feature `test-unlock` exists only in debug builds (a release build with it does not compile,
# see crates/cortex/src/lock.rs). This looks into the binary itself for every trace of it: the
# marker of the unlock, its route, the name of its password file, and the test-only switch to the
# built-in model (D-081) with its calm-load switch. Exit 0 = none found,
# 1 = found, 2 = no binary. `--expect-present` turns it round, to show on a debug binary built with
# `--features test-unlock` that the check sees the unlock when it is there.
set -euo pipefail
cd "$(dirname "$0")/.."
want_absent=1
if [ "${1:-}" = "--expect-present" ]; then
  want_absent=0
  shift
fi
bin="${1:-target/release/cortex}"
if [ ! -f "$bin" ]; then
  echo "no binary at $bin" >&2
  exit 2
fi
found=0
for needle in CORTEX_TEST_UNLOCK /api/lock/test-unlock test-password.txt /api/builtin/test-local CORTEX_TEST_CALM; do
  if LC_ALL=C grep -a -q -F "$needle" "$bin"; then
    echo "found: $needle in $bin"
    found=1
  fi
done
if [ "$want_absent" = 1 ]; then
  if [ "$found" = 1 ]; then
    echo "FAIL: $bin contains the development unlock" >&2
    exit 1
  fi
  echo "ok: $bin has no development unlock"
else
  if [ "$found" = 0 ]; then
    echo "FAIL: the check did not see the unlock in $bin" >&2
    exit 1
  fi
  echo "ok: the check sees the unlock in $bin"
fi

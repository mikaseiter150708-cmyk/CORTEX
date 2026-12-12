#!/usr/bin/env bash
# Spec 23 §5 test 9: a release build of the service has no development identity.
#
#   scripts/check_no_dev_identity.sh [binary]          default: target/release/cortex
#   scripts/check_no_dev_identity.sh --expect-present <binary>
#
# The feature `dev-identity` exists only in debug builds (a release build with it does not compile,
# see crates/cortex/src/caller.rs). With it a program called `cortex-app` under this workspace's
# `target/` counts as the signed app, and `CORTEX_DEV_CALLER` may pin a caller class. This looks
# into the binary itself for every trace of it. Exit 0 = none found, 1 = found, 2 = no binary.
# `--expect-present` turns it round, to show on a test or debug binary that the check sees it.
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
for needle in CORTEX_DEV_IDENTITY_V1 CORTEX_DEV_CALLER; do
  if LC_ALL=C grep -a -q -F "$needle" "$bin"; then
    echo "found: $needle in $bin"
    found=1
  fi
done
if [ "$want_absent" = 1 ]; then
  if [ "$found" = 1 ]; then
    echo "FAIL: $bin contains the development identity" >&2
    exit 1
  fi
  echo "ok: $bin has no development identity"
else
  if [ "$found" = 0 ]; then
    echo "FAIL: the check did not see the development identity in $bin" >&2
    exit 1
  fi
  echo "ok: the check sees the development identity in $bin"
fi

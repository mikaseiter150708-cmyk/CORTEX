#!/usr/bin/env bash
# The service for the phase-6 anatomy and Pulse hero shots and films (rework, agent A): a debug
# service (features test-unlock + dev-identity) on an invented record with the demo corpus, in a short
# folder under target/. `.dev-home` points there, so the Vite proxy reaches it. Nothing here touches
# the real record, the real home folder or the network.
#
#   scripts/p6a_service.sh            start (foreground) on port ${CORTEX_API_PORT:-7871}
#   node scripts/notebooks_demo.mjs setup   (with CORTEX_DEMO_HOME=target/a-home) installs the corpus
set -euo pipefail
cd "$(dirname "$0")/.."
HOME_DIR="${CORTEX_DEMO_HOME:-target/a-home}"
mkdir -p "$HOME_DIR/fake-home"
[ -e .dev-home ] || ln -s "$HOME_DIR" .dev-home
export CORTEX_HOME="$PWD/$HOME_DIR"
export CORTEX_KEY_SOURCE=file
export CORTEX_DEV=1
export CORTEX_DEMO_CORPUS="$PWD/demo/out/corpus.ndjson"
export CORTEX_DISCOVERY_HOME="$PWD/$HOME_DIR/fake-home"
unset CORTEX_CLAUDE_ROOT
if [ ! -f "$CORTEX_DEMO_CORPUS" ]; then
  CARGO_BUILD_JOBS=3 nice -n 15 cargo run -q -p cortex-demo -- --out "$CORTEX_DEMO_CORPUS"
fi
exec nice -n 10 target/debug/cortex daemon --port "${CORTEX_API_PORT:-7871}"

#!/usr/bin/env bash
# The service for the phase-8 Notebooks shots and films (rework round 1, D-081): a debug service
# (features test-unlock + dev-identity) on an invented record with the demo corpus, in a short folder
# under target/. Optionally the built-in model: the model file of the main checkout's .dev-home is
# only *referenced* (a symlink, never copied), its check mark written after the SHA-256 is checked,
# and the helper is the main checkout's release `cortex-llm`.
#
#   scripts/p8n_service.sh [--model]          start (foreground) on port ${CORTEX_API_PORT:-7861}
#
# Then: `node scripts/notebooks_demo.mjs setup` makes the demo profile, installs the corpus, builds the
# notebook and (with --model) switches the record to the built-in model through the test build's
# route. Nothing here touches the real record, the real home folder or the network.
set -euo pipefail
cd "$(dirname "$0")/.."
HOME_DIR="${CORTEX_DEMO_HOME:-target/p8n-home}"
MAIN="${CORTEX_MAIN_CHECKOUT:-../CORTEX}"
mkdir -p "$HOME_DIR/fake-home"
export CORTEX_HOME="$PWD/$HOME_DIR"
export CORTEX_KEY_SOURCE=file
export CORTEX_DEV=1
export CORTEX_DEMO_CORPUS="$PWD/demo/out/corpus.ndjson"
export CORTEX_DISCOVERY_HOME="$PWD/$HOME_DIR/fake-home"
unset CORTEX_CLAUDE_ROOT
if [ ! -f "$CORTEX_DEMO_CORPUS" ]; then
  CARGO_BUILD_JOBS=3 nice -n 15 cargo run -q -p cortex-demo -- --out "$CORTEX_DEMO_CORPUS"
fi
if [ "${1:-}" = "--model" ]; then
  model="$MAIN/.dev-home/models/Qwen3.5-4B-Q4_K_M.gguf"
  want="$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["models"][0]["sha256"])' \
    crates/cortex-core/assets/models/builtin_catalog.json)"
  mkdir -p "$HOME_DIR/models"
  ln -sf "$(cd "$(dirname "$model")" && pwd)/$(basename "$model")" "$HOME_DIR/models/$(basename "$model")"
  if [ ! -f "$HOME_DIR/models/$(basename "$model").verified" ]; then
    have="$(shasum -a 256 "$model" | cut -c1-64)"
    if [ "$have" != "$want" ]; then
      echo "the model file does not match the catalogue" >&2
      exit 1
    fi
    printf '%s' "$have" >"$HOME_DIR/models/$(basename "$model").verified"
  fi
  export CORTEX_LLM_HELPER="$(cd "$MAIN" && pwd)/target/release/cortex-llm"
  # the shared development Mac is always busy: in a test build only, do not wait for calm
  export CORTEX_TEST_CALM=1
fi
exec target/debug/cortex daemon --port "${CORTEX_API_PORT:-7861}"

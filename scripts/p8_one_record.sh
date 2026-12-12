#!/usr/bin/env bash
# One invented demo record for every phase-8 picture and film (agent S, round 3; critic 8A P7, G14).
# Everything lies in one neutral folder (default /tmp/cortex-demo: no user name, no checkout path, no
# worktree name can show in a picture): the record, an invented home, the demo corpus and the invented
# exports. Nothing touches the real record, the real home folder or the network.
#
#   scripts/p8_one_record.sh seed       the corpus, then three seeds in order on one empty record:
#                                       Studio/Research/Reader (seed_p8_reader), Learn (learn_seed),
#                                       Canvas/Collections/Outliner (superset_seed)
#   scripts/p8_one_record.sh service    the debug service on it (port ${CORTEX_API_PORT:-7876}); the
#                                       built-in model file of the main checkout is only referenced
#   scripts/p8_one_record.sh profile    the demo profile through /api/lock/create (as notebooks_demo
#                                       setup does), then the notebook, the imports and the plugins
#   scripts/p8_one_record.sh ui         Vite on ${CORTEX_DEMO_UI_PORT:-5276}, its /api to the service
#
# Build first (one build, debug, features test-unlock + dev-identity):
#   cargo build -p cortex -p cortex-demo --features cortex/test-unlock,cortex/dev-identity
# Then every shot script runs with CORTEX_UI_URL=http://localhost:5276/ and CORTEX_DEMO_HOME=<record>.
set -euo pipefail
cd "$(dirname "$0")/.."
D="${CORTEX_P8_DIR:-/tmp/cortex-demo}"
REC="$D/rec"
FAKE="$D/home"
CORPUS="$D/corpus.ndjson"
MAIN="${CORTEX_MAIN_CHECKOUT:-../CORTEX}"
TGT="${CARGO_TARGET_DIR:-target}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
case "${1:-}" in
  seed)
    if [ -e "$REC" ]; then echo "$REC exists: delete $D first" >&2; exit 1; fi
    mkdir -p "$REC" "$FAKE"
    # the invented web pages (`.example` domains) of Research and the Reader, read by the service
    rm -rf "$D/web" && cp -R scripts/fixtures/p8web "$D/web"
    "$TGT/debug/cortex-demo" --out "$CORPUS"
    CORTEX_HOME="$REC" CORTEX_KEY_SOURCE=file CORTEX_SEED_NO_PROFILE=1 \
      CORTEX_WEB_FIXTURES=scripts/fixtures/p8web \
      nice -n 15 cargo run -q -p cortex-core --example seed_p8_reader
    CORTEX_LEARN_SEED_HOME="$REC" CORTEX_DEMO_CORPUS="$CORPUS" \
      nice -n 15 cargo test -q -p cortex-core --test learn_seed -- --ignored
    CORTEX_SUPERSET_SEED_HOME="$REC" CORTEX_DEMO_CORPUS="$CORPUS" \
      nice -n 15 cargo test -q -p cortex-core --test superset_seed -- --ignored
    ;;
  service)
    model="$MAIN/.dev-home/models/Qwen3.5-4B-Q4_K_M.gguf"
    want="$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["models"][0]["sha256"])' \
      crates/cortex-core/assets/models/builtin_catalog.json)"
    mkdir -p "$REC/models"
    ln -sf "$(cd "$(dirname "$model")" && pwd)/$(basename "$model")" "$REC/models/$(basename "$model")"
    if [ ! -f "$REC/models/$(basename "$model").verified" ]; then
      have="$(shasum -a 256 "$model" | cut -c1-64)"
      [ "$have" = "$want" ] || { echo "the model file does not match the catalogue" >&2; exit 1; }
      printf '%s' "$have" >"$REC/models/$(basename "$model").verified"
    fi
    exec env -i PATH=/usr/bin:/bin HOME="$FAKE" CORTEX_HOME="$REC" CORTEX_KEY_SOURCE=file CORTEX_DEV=1 \
      CORTEX_DISCOVERY_HOME="$FAKE" CORTEX_DEMO_CORPUS="$CORPUS" CORTEX_SERVICE_LABEL=app.cortex.p8-demo \
      CORTEX_WEB_FIXTURES="$D/web" \
      CORTEX_DEV_CALLER=app MallocSpaceEfficient=1 \
      CORTEX_LLM_HELPER="$(cd "$MAIN" && pwd)/target/release/cortex-llm" CORTEX_TEST_CALM=1 \
      "$TGT/debug/cortex" daemon --port "${CORTEX_API_PORT:-7876}"
    ;;
  profile)
    export PATH="$HOME/.local/node/bin:$PATH"
    CORTEX_DEMO_HOME="$REC" CORTEX_DEMO_CORPUS="$CORPUS" node scripts/notebooks_demo.mjs setup
    CORTEX_P8_DIR="$D" CORTEX_P8_REC="$REC" CORTEX_P8_FAKEHOME="$FAKE" CORTEX_P8_EXPORTS="$D/exports" \
      CORTEX_P8_ATTACH=1 node scripts/p8_launch_demo.mjs setup
    ;;
  ui)
    export PATH="$HOME/.local/node/bin:$PATH"
    cd app
    exec env CORTEX_DEMO_HOME="$REC" CORTEX_DEMO_UI_PORT="${CORTEX_DEMO_UI_PORT:-5276}" \
      node_modules/.bin/vite --config vite.p8demo.config.ts
    ;;
  *)
    echo "usage: p8_one_record.sh seed|service|profile|ui" >&2
    exit 2
    ;;
esac

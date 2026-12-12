#!/usr/bin/env bash
# One invented demo record for the phase-5 pictures of Pulse, Range and the check dates (round 2,
# agent P; agent S retakes the proofs from it). Everything lies in one folder (default
# /tmp/cortex-p5: no user name, no checkout path, no worktree name can show in a picture). Nothing
# touches the real record, the real home folder or the network.
#
#   scripts/p5_record.sh seed      on an empty record, in order: the check-date seed (its own test
#                                  profile, predictions 70 days back), then the demo corpus through
#                                  the service (/api/demo/install), then the Pulse demo AI usage
#                                  (marked demo rows: Pulse shows the "Demo day" caption)
#   scripts/p5_record.sh service   the debug service on it (port ${CORTEX_API_PORT:-7878})
#   scripts/p5_record.sh ui        Vite on ${CORTEX_DEMO_UI_PORT:-5278}, its /api to the service
#
# Build first (one build, debug, features test-unlock + dev-identity):
#   cargo build -p cortex -p cortex-demo --features cortex/test-unlock,cortex/dev-identity
set -euo pipefail
cd "$(dirname "$0")/.."
D="${CORTEX_P5_DIR:-/tmp/cortex-p5}"
REC="$D/rec"
FAKE="$D/home"
CORPUS="$D/corpus.ndjson"
TGT="${CARGO_TARGET_DIR:-target}"
PORT="${CORTEX_API_PORT:-7878}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
serve() {
  exec env -i PATH=/usr/bin:/bin HOME="$FAKE" CORTEX_HOME="$REC" CORTEX_KEY_SOURCE=file CORTEX_DEV=1 \
    CORTEX_DISCOVERY_HOME="$FAKE" CORTEX_DEMO_CORPUS="$CORPUS" CORTEX_SERVICE_LABEL=app.cortex.p5-demo \
    CORTEX_DEV_CALLER=app MallocSpaceEfficient=1 \
    "$TGT/debug/cortex" daemon --port "$PORT"
}
case "${1:-}" in
  seed)
    if [ -e "$REC" ]; then echo "$REC exists: delete $D first" >&2; exit 1; fi
    mkdir -p "$REC" "$FAKE"
    "$TGT/debug/cortex-demo" --out "$CORPUS"
    CORTEX_HOME="$REC" CORTEX_KEY_SOURCE=file \
      nice -n 15 cargo run -q -p cortex-core --example seed_predictions
    # the corpus through the running service, as a person's "Install the demo" does
    ( serve ) >"$D/service.log" 2>&1 &
    pid=$!
    for _ in $(seq 1 120); do [ -f "$REC/api.token" ] && [ -f "$REC/api.port" ] && break; sleep 0.5; done
    export PATH="$HOME/.local/node/bin:$PATH"
    node scripts/p5_setup.mjs "$REC"
    kill "$pid"
    wait "$pid" 2>/dev/null || true
    # Pulse's AI usage: invented, marked demo rows (the service is stopped)
    CORTEX_PULSE_SEED_HOME="$REC" \
      nice -n 15 cargo test -q -p cortex-core --test pulse -- --ignored seed_demo
    ;;
  service)
    serve
    ;;
  ui)
    export PATH="$HOME/.local/node/bin:$PATH"
    cd app
    exec env CORTEX_DEMO_HOME="$REC" CORTEX_DEMO_UI_PORT="${CORTEX_DEMO_UI_PORT:-5278}" \
      node_modules/.bin/vite --config vite.p8demo.config.ts
    ;;
  *)
    echo "usage: p5_record.sh seed|service|ui" >&2
    exit 2
    ;;
esac

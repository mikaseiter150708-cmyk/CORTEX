#!/usr/bin/env bash
# The Promo Studio's invented demo record and the app around it (spec 18 §1, §2.3). Everything lies in
# one neutral folder (default /tmp/cxpromo: no user name, no checkout path, no worktree name can show
# in a picture). Nothing touches the real record, the real home folder or the network.
#
#   promo/studio.sh seed      an empty record: a demo sign-in profile, the demo corpus through the
#                             service (as "Install the demo" does), the Range demo links
#   promo/studio.sh service   the debug service on it (port ${CORTEX_API_PORT:-7885})
#   promo/studio.sh ui        Vite on ${CORTEX_DEMO_UI_PORT:-5285}, its /api to that service
#
# Then: CORTEX_UI_URL=http://localhost:5285/ cortex promo render promo/scripts/brain-edit.yaml
# Build first (one debug build, features test-unlock + dev-identity):
#   cargo build -p cortex -p cortex-demo --features cortex/test-unlock,cortex/dev-identity
set -euo pipefail
cd "$(dirname "$0")/.."
D="${CORTEX_PROMO_DIR:-/tmp/cxpromo}"
REC="$D/rec"
FAKE="$D/home"
CORPUS="$D/corpus.ndjson"
TGT="${CARGO_TARGET_DIR:-target}"
PORT="${CORTEX_API_PORT:-7885}"
serve() {
  exec env -i PATH=/usr/bin:/bin HOME="$FAKE" CORTEX_HOME="$REC" CORTEX_KEY_SOURCE=file CORTEX_DEV=1 \
    CORTEX_DISCOVERY_HOME="$FAKE" CORTEX_DEMO_CORPUS="$CORPUS" CORTEX_SERVICE_LABEL=app.cortex.promo-demo \
    CORTEX_DEV_CALLER=app MallocSpaceEfficient=1 \
    "$TGT/debug/cortex" daemon --port "$PORT"
}
case "${1:-}" in
  seed)
    if [ -e "$REC" ]; then echo "$REC exists: delete $D first" >&2; exit 1; fi
    mkdir -p "$REC" "$FAKE"
    "$TGT/debug/cortex-demo" --out "$CORPUS"
    ( serve ) >"$D/service.log" 2>&1 &
    pid=$!
    for _ in $(seq 1 120); do [ -f "$REC/api.token" ] && [ -f "$REC/api.port" ] && break; sleep 0.5; done
    export PATH="$HOME/.local/node/bin:$PATH"
    node promo/lib/setup.mjs "$REC"
    kill "$pid"
    wait "$pid" 2>/dev/null || true
    ;;
  service)
    serve
    ;;
  ui)
    export PATH="$HOME/.local/node/bin:$PATH"
    cd app
    exec env CORTEX_DEMO_HOME="$REC" CORTEX_DEMO_UI_PORT="${CORTEX_DEMO_UI_PORT:-5285}" \
      node_modules/.bin/vite --config vite.p8demo.config.ts
    ;;
  *)
    echo "usage: promo/studio.sh seed|service|ui" >&2
    exit 2
    ;;
esac

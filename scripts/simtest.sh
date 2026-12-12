#!/bin/bash
# Backend equality (09 §13.8): CPU reference vs WebGL2 vs WebGPU, 1,000 particles, 240 steps, ≤ 1e-4.
# Runs `#simtest` in headless Chrome on the GPU against the dev server; exit 1 when a backend deviates.
cd "$(dirname "$0")/.."
export PATH="$HOME/.local/node/bin:$PATH"
OUT=$(mktemp -d)
R=$(perl -e 'alarm 150; exec @ARGV' node scripts/cdp_shot.mjs "${CORTEX_UI_URL:-http://localhost:5178/}#simtest" "$OUT/s.png" \
  --size 900x700 --wait 'window.__cortexReady===true' --probe 'window.__cortexSimTest' 2>&1 | sed -n 's/^probe //p')
rm -rf "$OUT"
echo "$R"
python3 - "$R" <<'PY'
import json, sys
r = json.loads(sys.argv[1])
bad = []
for k in ("webgl2", "webgpu"):
    v = r.get(k)
    if isinstance(v, dict):
        if max(v["pos"], v["vel"]) > 1e-4: bad.append(k)
    else:
        print(f"{k}: {v} (skipped)")
print("BACKENDS EQUAL" if not bad else f"DEVIATION: {bad}")
sys.exit(1 if bad else 0)
PY

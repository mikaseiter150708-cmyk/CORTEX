#!/bin/bash
# Phase 2 stills for the critic (headless Chrome on the GPU against the dev server).
cd "$(dirname "$0")/.."
export PATH="$HOME/.local/node/bin:$PATH"
OUT=docs/screenshots/phase2
U=${CORTEX_UI_URL:-http://localhost:5178/}#motion=full
shot() { # name eval after: boot settles for 3 s, then the action, then `after` ms before the shot
  perl -e 'alarm 150; exec @ARGV' node scripts/cdp_shot.mjs "$U" "$OUT/$1.png" --size 1440x900 \
    --wait 'window.__cortexReady===true' --delay 3000 --eval "$2" --after "${3:-3500}" >/dev/null 2>&1 || echo "FAILED $1"
}
shot 01-anatomy 'true'
for f in grid ribbon wheel spheres shells clusters folders; do
  shot "02-$f" "window.__cortexViz.getState().setForm('$f')"
done
shot 03-clusters-2d "window.__cortexViz.getState().setForm('clusters'); setTimeout(() => window.__cortexViz.getState().setSpec({ dims: 2 }), 2500)" 6000
shot 04-search "window.__cortexStore.getState().setQuery('merge queue'); window.__cortexStore.getState().search('merge queue')"
shot 05-drawer "window.__cortexViz.getState().setDrawer(true)"
shot 06-inspector "window.__cortexStore.getState().select('rec_01M8VX05FCD7XG1932EV1XXM96')"
echo done

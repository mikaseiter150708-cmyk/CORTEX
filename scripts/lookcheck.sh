#!/bin/bash
# Look comparison of spec/20_wenig_ram.md §3.5: every reference clip is rendered again, frame-exactly
# (film mode: virtual clock, fixed seed), and compared with its reference frame by frame.
# Bars: SSIM >= 0.98 on average and no frame below 0.95.
#
#   scripts/lookcheck.sh reference          render the reference clips (the state before a change)
#   scripts/lookcheck.sh [clip …]           render again and compare (all clips, or the ones named)
#
# Needs the interface dev server (5178) and the dev service on the unchanged development record:
# the record must be the same for reference and comparison.
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.local/node/bin:$PATH"
REF=docs/videos/ram-reference
NEW=target/look
# name:motion — the signatures of 09 in the three motion modes, and every form once
CLIPS="boot:full birth:full morph:full dimension:full click:full magnet:full search:full scrub:full panels:full forms:full
boot:calm morph:calm click:calm search:calm scrub:calm panels:calm boot:off morph:off click:off search:off"

render() { # name motion out
  local i
  for i in 1 2 3 4; do
    if node scripts/demo.mjs "$1" --motion "$2" --record "$3" >/dev/null 2>&1 && [ -s "$3" ]; then return 0; fi
    sleep 15
  done
  return 1
}

if [ "$1" = "reference" ]; then
  mkdir -p "$REF"
  for c in $CLIPS; do
    n=${c%%:*}; m=${c##*:}
    render "$n" "$m" "$REF/$n.$m.mp4" && echo "reference $n.$m" || echo "FAILED $n.$m"
  done
  exit 0
fi

mkdir -p "$NEW"
want=" $* "
bad=0
printf '%-16s %8s %8s  %s\n' clip mean lowest verdict
for c in $CLIPS; do
  n=${c%%:*}; m=${c##*:}; id="$n.$m"
  [ $# -gt 0 ] && [[ "$want" != *" $id "* ]] && continue
  [ -s "$REF/$id.mp4" ] || { echo "$id: no reference"; bad=1; continue; }
  render "$n" "$m" "$NEW/$id.mp4" || { echo "$id: could not be rendered"; bad=1; continue; }
  stats="$NEW/$id.ssim"
  ffmpeg -loglevel error -i "$NEW/$id.mp4" -i "$REF/$id.mp4" -lavfi "ssim=stats_file=$stats" -f null - 2>/dev/null
  read -r mean low frames <<EOF2
$(awk '{for(i=1;i<=NF;i++) if ($i ~ /^All:/) {v=substr($i,5)+0; s+=v; if (min==""||v<min) min=v; n++}} END {if (n==0) print "0 0 0"; else printf "%.4f %.4f %d", s/n, min, n}' "$stats")
EOF2
  ok=$(awk -v a="$mean" -v b="$low" 'BEGIN {print (a >= 0.98 && b >= 0.95) ? "ok" : "DIFFERENT"}')
  [ "$ok" = ok ] || bad=1
  printf '%-16s %8s %8s  %s (%s frames)\n' "$id" "$mean" "$low" "$ok" "$frames"
done
exit $bad

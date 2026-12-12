#!/usr/bin/env bash
# Critic 8A G1: no real user name, home folder path or worktree folder name in docs/ (reviews included).
# Generic patterns only; real strings go in the denylist outside the repo
# (~/.config/cortex/fixture-denylist.txt, one per line, shared with check_fixtures_private.sh).
set -uo pipefail
cd "$(dirname "$0")/.."
fail=0
patterns=("/Users/[a-z]+\.[a-z]+" "/Documents/[^/ ]+( [^/ ]+)?/CORTEX" "CORTEX-wt-[a-z0-9]+")
deny="$HOME/.config/cortex/fixture-denylist.txt"
if [ -f "$deny" ]; then while IFS= read -r l; do [ -n "$l" ] && patterns+=("$l"); done < "$deny"; fi
for p in "${patterns[@]}"; do
  hits=$(grep -RInE -i -- "$p" docs README.md README.de.md 2>/dev/null)
  if [ -n "$hits" ]; then
    echo "PRIVATE PATH OR NAME IN DOCS (pattern '$p'):"; echo "$hits" | cut -c1-160; fail=1
  fi
done
[ $fail -eq 0 ] && echo "ok: docs name no real user, home path or worktree"
exit $fail

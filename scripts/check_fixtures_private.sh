#!/usr/bin/env bash
# 01 §4.9 rule 1: fixtures are invented. Fails if a denylisted real string appears anywhere in them.
# The denylist lives outside the repo (~/.config/cortex/fixture-denylist.txt, one string per line) so
# real names and paths never get committed; without it only the generic checks run.
set -uo pipefail
cd "$(dirname "$0")/.."
fail=0
patterns=("privaterelay.appleid.com" "/Users/[a-z]+\.[a-z]+/")
deny="$HOME/.config/cortex/fixture-denylist.txt"
if [ -f "$deny" ]; then while IFS= read -r l; do [ -n "$l" ] && patterns+=("$l"); done < "$deny"; fi
for p in "${patterns[@]}"; do
  if grep -RIlE -i -- "$p" crates/cortex-core/tests/fixtures demo/src >/dev/null 2>&1; then
    echo "REAL DATA IN FIXTURES: pattern '$p'"; fail=1
  fi
done
exit $fail

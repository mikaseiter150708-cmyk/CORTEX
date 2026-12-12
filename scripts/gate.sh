#!/usr/bin/env bash
# Quality gate (spec/01 §4.3). Exit code 0 is the only form of green. Stops at the first failure.
# Steps that belong to a later phase say so instead of pretending to pass.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/.local/node/bin:$PATH"
step() { printf '\n== %s\n' "$*"; }

step "schema: all migrations apply";        python3 scripts/check_schema.py | head -1
step "cargo fmt";                            cargo fmt --all -- --check
step "cargo clippy -D warnings";             cargo clippy --workspace --all-targets --all-features -q -- -D warnings
step "cargo test";                           cargo test --workspace --all-features -q 2>&1 | grep -E 'test result|FAILED|panicked' ; test "${PIPESTATUS[0]}" -eq 0
step "cargo deny";                           cargo deny --log-level error check
step "web: install";                         ( cd app && npm ci --ignore-scripts --silent )
step "web: tsc";                             ( cd app && npx tsc --noEmit )
step "web: eslint";                          ( cd app && npx eslint . --max-warnings 0 )
step "web: prettier";                        ( cd app && npx prettier --check . >/dev/null )
step "web: vitest";                          ( cd app && npx vitest run --reporter=dot )
if [ -f app/playwright.config.ts ]; then step "e2e"; ( cd app && npm run e2e ); else step "e2e: from phase 1 (no flows yet)"; fi
if [ -d app/tests/visual ]; then step "visual"; ( cd app && npm run visual ); else step "visual: from phase 1"; fi
if [ -d benches ]; then step "budgets"; cargo bench --bench budgets -- --quick; else step "budgets: from phase 1"; fi
# the memory gate opens the app window; SKIP_RAMGATE=1 leaves it out where no window can be shown
if [ "${SKIP_RAMGATE:-0}" = "1" ]; then step "memory budgets (spec 20): SKIPPED (SKIP_RAMGATE=1), gate is not complete"
else step "memory budgets (spec 20)";           scripts/ramgate.sh; fi
step "forbidden patterns";                   scripts/forbidden.sh
step "fixtures contain no real data";       scripts/check_fixtures_private.sh
if [ "${SKIP_RAMGATE:-0}" = "1" ]; then printf '\nGATE GREEN (without the memory step)\n'; else printf '\nGATE GREEN\n'; fi

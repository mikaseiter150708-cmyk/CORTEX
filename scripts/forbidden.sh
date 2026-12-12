#!/usr/bin/env bash
# Forbidden patterns in production code (spec/01 §4.3). Clippy already denies unwrap/expect/panic/
# todo/dbg/print outside tests; this catches what the compilers do not see.
set -uo pipefail
cd "$(dirname "$0")/.."
fail=0
check() { # pattern, description, paths...
  local pat="$1" desc="$2"; shift 2
  local hits
  hits=$(grep -RInE --include='*.rs' --include='*.ts' --include='*.tsx' --include='*.css' "$pat" "$@" 2>/dev/null \
    | grep -vE '(/tests/|\.test\.tsx?:|/benches/|/src/design/(tokens|themes|palettes-[a-z]+)\.css:|/src/design/(palettes|colour)\.ts:)' \
    | grep -vE '#\[cfg\(test\)\]' || true)
  if [ -n "$hits" ]; then echo "FORBIDDEN: $desc"; echo "$hits"; fail=1; fi
}
RS=(crates/*/src demo/src app/src-tauri/src)
TS=(app/src)
# Only the ledger module (sealing, stamping) and forget may change ledger rows or blocks.
LEDGER_OK='crates/cortex-core/src/(ledger|stamp|forget)\.rs:'
hits=$(grep -RInE --include='*.rs' 'UPDATE ledger_entries|DELETE FROM ledger_entries|UPDATE blocks |DELETE FROM blocks' "${RS[@]}" 2>/dev/null | grep -vE "$LEDGER_OK" | grep -vE '/src/tests/' || true)
if [ -n "$hits" ]; then echo "FORBIDDEN: ledger/blocks change outside the ledger module"; echo "$hits"; fail=1; fi
# unsafe only under src/ffi/ (spec 01 §4.3: `crates/*/src/ffi/`; the shell's own Rust likewise)
hits=$(grep -RInE --include='*.rs' '\bunsafe (\{|fn |impl |extern)|#!?\[allow\(unsafe' "${RS[@]}" 2>/dev/null \
  | grep -vE '^(crates/[^/]+|app/src-tauri)/src/ffi/' | grep -vE '(/tests/|/benches/)' || true)
if [ -n "$hits" ]; then echo "FORBIDDEN: unsafe outside ffi/"; echo "$hits"; fail=1; fi
check '(:\s*any\s*([][;,)=|>{}]|$)|[<,]\s*any\s*[,>]|\bas any\b|<any>|@ts-ignore|@ts-expect-error)' 'any / ts-ignore' "${TS[@]}"
check 'catch\s*(\([^)]*\))?\s*\{\s*\}|\.catch\(\(\)\s*=>\s*\{\s*\}\)' 'silent catch' "${TS[@]}"
check 'console\.log' 'console.log' "${TS[@]}"
check '\b(TODO|FIXME|XXX)\b|[Ll]orem' 'TODO/FIXME/lorem' "${RS[@]}" "${TS[@]}"
check "#[0-9a-fA-F]{6}\b" 'hex colour outside the design token files (tokens.css, themes.css, palettes-*.css, palettes.ts, colour.ts)' "${TS[@]}"
exit $fail

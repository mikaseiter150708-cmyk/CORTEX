// Style rules the app's tests cannot see (vitest stands CSS modules in): node --test scripts/css_rules_test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const css = (p) => readFileSync(fileURLToPath(new URL(`../app/src/${p}`, import.meta.url)), 'utf8')

// Settings → Memory proxy marks its Off | On with aria-pressed on the ledger's segment style: the
// pressed half is drawn as chosen (agent S, phase 7: neither half looked chosen while it was on)
test('the segment style draws aria-pressed like aria-selected', () => {
  const rule = /([^{}]*)\{[^}]*--active-bg/.exec(css('ledger/ledger.module.css'))
  assert.ok(rule)
  assert.match(rule[1], /\.seg button\[aria-selected='true'\]/)
  assert.match(rule[1], /\.seg button\[aria-pressed='true'\]/)
})

// Unit test of the extension's chat reading (extension/lib/capture.js, 04 §15.30): turns in order by
// the selector packs, a turn goes once it has been still for 2 s and nothing streams, a regenerated
// answer goes again. A tiny stand-in DOM; no Chrome.   node --test scripts/ext_capture_test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { conversationId, readTurns, streaming, Tracker, STABLE_MS } from '../extension/lib/capture.js'

const pack = (site) => JSON.parse(readFileSync(fileURLToPath(new URL(`../extension/selectors/${site}.json`, import.meta.url)), 'utf8'))

/** A node that answers the few DOM calls capture.js makes. */
const el = (tag, attrs, text) => ({
  tag,
  attrs,
  innerText: text,
  getAttribute: (k) => attrs[k] ?? null,
  matches: (sel) => sel.split(',').some((s) => match(s.trim(), tag, attrs)),
})
function match(sel, tag, attrs) {
  const m = /^([a-z-]*)(?:\[([a-z-]+)(?:="([^"]*)")?\])?$/.exec(sel)
  if (!m) return false
  if (m[1] && m[1] !== tag) return false
  if (m[2] && !(m[2] in attrs)) return false
  if (m[3] !== undefined && attrs[m[2]] !== m[3]) return false
  return true
}
const root = (nodes) => ({
  querySelectorAll: (sel) => nodes.filter((n) => n.matches(sel)),
  querySelector: (sel) => nodes.find((n) => n.matches(sel)) ?? null,
})

test('claude.ai: turns in order, user and assistant, the chat id from the address', () => {
  const p = pack('claude.ai')
  const r = root([
    el('div', { 'data-testid': 'user-message' }, 'Make the middle tier cheaper'),
    el('div', { 'data-is-streaming': 'false' }, 'The middle tier now costs 12 a month.'),
  ])
  assert.deepEqual(readTurns(r, p), [
    { index: 0, role: 'user', text: 'Make the middle tier cheaper' },
    { index: 1, role: 'assistant', text: 'The middle tier now costs 12 a month.' },
  ])
  assert.equal(streaming(r, p), false)
  assert.equal(conversationId('https://claude.ai/chat/6c1f0a52-invented', p), '6c1f0a52-invented')
  assert.equal(conversationId('https://claude.ai/new', p), null)
})

test('chatgpt.com: the role comes from data-message-author-role', () => {
  const p = pack('chatgpt.com')
  const r = root([
    el('div', { 'data-message-author-role': 'user' }, 'Plan the trip'),
    el('div', { 'data-message-author-role': 'assistant' }, 'Day one: the harbour.'),
  ])
  assert.deepEqual(readTurns(r, p).map((t) => t.role), ['user', 'assistant'])
})

test('a turn goes once it was still for 2 s and nothing streams; a new text goes again', () => {
  const t = new Tracker()
  const turns = [{ index: 0, role: 'user', text: 'a' }]
  assert.deepEqual(t.due(turns, 0, false), [])
  assert.deepEqual(t.due(turns, STABLE_MS - 1, false), [])
  assert.deepEqual(t.due(turns, STABLE_MS, true), [], 'not while the page streams')
  assert.equal(t.due(turns, STABLE_MS, false).length, 1)
  t.mark(turns)
  assert.deepEqual(t.due(turns, STABLE_MS * 3, false), [], 'sent once')
  const again = [{ index: 0, role: 'user', text: 'b' }]
  assert.deepEqual(t.due(again, STABLE_MS * 4, false), [])
  assert.equal(t.due(again, STABLE_MS * 6, false).length, 1, 'a regenerated text goes again')
})

test('the popup hides what it marks hidden ("Allow on this site" only on chat sites)', () => {
  const css = readFileSync(fileURLToPath(new URL('../extension/popup.css', import.meta.url)), 'utf8')
  assert.match(css, /\[hidden\]\s*\{\s*display:\s*none\s*!important;?\s*\}/)
  const html = readFileSync(fileURLToPath(new URL('../extension/popup.html', import.meta.url)), 'utf8')
  assert.match(html, /<button id="allow"[^>]*\bhidden\b/)
})

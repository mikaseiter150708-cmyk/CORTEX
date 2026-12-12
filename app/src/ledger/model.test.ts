import { describe, expect, it } from 'vitest'
import type { LedgerEntry } from '../lib/api'
import {
  authorLabel,
  blockSeal,
  contentLabel,
  DAY_H,
  dayAt,
  dayLabel,
  entrySealState,
  entrySealTitle,
  entryTop,
  layout,
  locateSeq,
  moveBy,
  opLabel,
  parseSeq,
  ROW_H,
  rowIndex,
  separatorText,
  shortFingerprint,
  shortHash,
  slotsBetween,
  tsv,
} from './model'

const entry = (over: Partial<LedgerEntry> = {}): LedgerEntry => ({
  seq: 48211,
  entry_id: 'led_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD',
  op: 'add',
  refers_to: null,
  author: 'human',
  client: null,
  sealed_at: Date.UTC(2026, 11, 1, 22, 58, 2),
  claimed_at: null,
  verified: true,
  hash: '7c1e'.padEnd(62, '0') + 'a0',
  object: 'record',
  record_id: 'rec_x',
  forgotten: false,
  hidden: null,
  reason: null,
  content: 'Price per seat',
  ...over,
})

describe('layout of the virtual list', () => {
  const l = layout([{ matching: 3 }, { matching: 0 }, { matching: 1000 }])
  it('puts a separator before the entries of every day', () => {
    expect(l.tops).toEqual([0, DAY_H + 3 * ROW_H, 2 * DAY_H + 3 * ROW_H])
    expect(l.height).toBe(3 * DAY_H + 1003 * ROW_H)
    expect(l.count).toBe(1006)
    expect(entryTop(l, 2, 10)).toBe(3 * DAY_H + 13 * ROW_H)
  })
  it('numbers grid rows with the header as row 1', () => {
    expect(rowIndex(l, 0, -1)).toBe(2)
    expect(rowIndex(l, 0, 0)).toBe(3)
    expect(rowIndex(l, 2, -1)).toBe(7)
    expect(rowIndex(l, 2, 999)).toBe(1007)
  })
  it('finds the day under a scroll position', () => {
    expect(dayAt(l, 0)).toBe(0)
    expect(dayAt(l, DAY_H + 3 * ROW_H - 1)).toBe(0)
    expect(dayAt(l, DAY_H + 3 * ROW_H)).toBe(1)
    expect(dayAt(l, 1e9)).toBe(2)
  })
  it('renders only the window plus the overscan, however long the day', () => {
    const y = entryTop(l, 2, 500)
    const slots = slotsBetween(l, y, y + 10 * ROW_H)
    expect(slots.every((s) => s.kind === 'entry' && s.day === 2)).toBe(true)
    expect(slots).toHaveLength(10 + 40)
    expect(slots[0]).toMatchObject({ index: 480 })
    // a million rows cost no more than a short list
    const big = layout([{ matching: 1_000_000 }])
    expect(slotsBetween(big, 11_000_000, 11_000_600).length).toBeLessThan(80)
  })
  it('shows separators and the rows around them at the top', () => {
    const slots = slotsBetween(l, 0, 200, 0)
    expect(slots[0]).toEqual({ kind: 'day', day: 0, top: 0 })
    expect(slots.filter((s) => s.kind === 'day')).toHaveLength(3)
    expect(slots.filter((s) => s.kind === 'entry' && s.day === 0)).toHaveLength(3)
  })
  it('is empty for an empty ledger', () => {
    expect(slotsBetween(layout([]), 0, 500)).toEqual([])
    expect(moveBy(layout([]), null, 1)).toBeNull()
  })
  it('moves the keyboard position over day borders and stops at the ends', () => {
    expect(moveBy(l, null, 1)).toEqual({ day: 0, index: 0 })
    expect(moveBy(l, null, -1)).toEqual({ day: 2, index: 999 })
    expect(moveBy(l, { day: 0, index: 2 }, 1)).toEqual({ day: 2, index: 0 })
    expect(moveBy(l, { day: 2, index: 0 }, -1)).toEqual({ day: 0, index: 2 })
    expect(moveBy(l, { day: 0, index: 0 }, -5)).toEqual({ day: 0, index: 0 })
    expect(moveBy(l, { day: 2, index: 990 }, 30)).toEqual({ day: 2, index: 999 })
  })
})

describe('jump to a sequence number', () => {
  const days = [
    { first_seq: 8, last_seq: 10 },
    { first_seq: 1, last_seq: 7 },
  ]
  it('finds day and row of a seq (newest first)', () => {
    expect(locateSeq(days, 10)).toEqual({ day: 0, index: 0 })
    expect(locateSeq(days, 8)).toEqual({ day: 0, index: 2 })
    expect(locateSeq(days, 1)).toEqual({ day: 1, index: 6 })
    expect(locateSeq(days, 11)).toBeNull()
  })
  it('reads what was typed', () => {
    expect(parseSeq('48211')).toBe(48211)
    expect(parseSeq(' #48211 ')).toBe(48211)
    expect(parseSeq('0')).toBeNull()
    expect(parseSeq('12a')).toBeNull()
    expect(parseSeq('')).toBeNull()
  })
})

describe('cells', () => {
  it('names the author as 08 §5.12 does', () => {
    expect(authorLabel(entry())).toBe('human')
    expect(authorLabel(entry({ author: 'machine', client: 'agent:claude-code' }))).toBe(
      'machine · Claude Code',
    )
    expect(authorLabel(entry({ author: 'machine', client: 'import:claude_code' }))).toBe(
      'machine · Claude Code',
    )
    expect(authorLabel(entry({ author: 'system' }))).toBe('system')
  })
  it('shows what an amend or outcome refers to', () => {
    expect(opLabel(entry())).toBe('add')
    expect(opLabel(entry({ op: 'amend', refers_to: 48001 }))).toBe('amend → #48001')
    expect(opLabel(entry({ op: 'tombstone', refers_to: 12 }))).toBe('tombstone')
  })
  it('never shows words that were forgotten or taken out', () => {
    expect(contentLabel(entry())).toEqual({ text: 'Price per seat', dim: false })
    expect(contentLabel(entry({ forgotten: true, content: null }))).toEqual({ text: 'forgotten', dim: true })
    expect(contentLabel(entry({ hidden: 'not_mine', content: null }))).toEqual({
      text: 'not mine',
      dim: true,
    })
    expect(
      contentLabel(entry({ object: 'system', reason: 'capture_paused', content: 'reason=user' })),
    ).toEqual({
      text: 'capture paused · reason=user',
      dim: false,
    })
    expect(contentLabel(entry({ object: 'tombstone', reason: 'not_mine', content: '' }))).toEqual({
      text: 'not mine',
      dim: false,
    })
  })
  it('shortens hashes', () => {
    expect(shortHash(entry().hash)).toBe('7c1e…a0')
    expect(shortFingerprint('9f3a' + '0'.repeat(56) + 'c21e')).toBe('9f3a…c21e')
  })
  it('copies a row as TSV with the whole hash', () => {
    const t = tsv(entry({ content: 'a\tb' })).split('\t')
    expect(t).toHaveLength(8)
    expect(t[0]).toBe('48211')
    expect(t[2]).toBe('=')
    expect(t[6]).toBe('a b')
    expect(t[7]).toBe(entry().hash)
  })
})

describe('seals (08 §3.18)', () => {
  it('entry: full when sealed live, hollow when imported, red when broken', () => {
    expect(entrySealState(entry(), false)).toBe('verified')
    expect(entrySealState(entry({ verified: false }), false)).toBe('unverified')
    expect(entrySealState(entry({ forgotten: true }), false)).toBe('forgotten')
    expect(entrySealState(entry(), true)).toBe('broken')
    expect(entrySealTitle(entry(), 'broken')).toBe('Chain broken at #48211 · Verify ledger')
    expect(entrySealTitle(entry(), 'verified')).toMatch(/^Verified · sealed \d{2} Dec 2026, \d{2}:\d{2}$/)
    expect(entrySealTitle(entry({ claimed_at: Date.UTC(2024, 2, 12, 12) }), 'unverified')).toMatch(
      /^Unverified date · claimed 12 Mar 2024 · sealed \d{2} Dec 2026$/,
    )
  })
  it('block: the literal tooltips', () => {
    const b = { seal: 'open' as const, services: [], verify: null }
    expect(blockSeal(b, null)).toEqual({ state: 'open', word: 'Open', title: 'Open · seals at midnight' })
    expect(blockSeal({ ...b, seal: 'sealed' }, null)).toEqual({
      state: 'unverified',
      word: 'Sealed',
      title: 'Sealed on this Mac · not stamped yet',
    })
    expect(blockSeal({ ...b, seal: 'pending' }, null)).toEqual({
      state: 'pending',
      word: 'Pending',
      title: 'Stamp pending · usually a few hours',
    })
    expect(blockSeal({ ...b, seal: 'stamped', services: ['rfc3161', 'opentimestamps'] }, null)).toEqual({
      state: 'verified',
      word: 'Stamped',
      title: 'Stamped · RFC 3161, OpenTimestamps',
    })
    expect(blockSeal({ ...b, seal: 'stamped', verify: 'broken' }, 40)).toEqual({
      state: 'broken',
      word: 'Broken',
      title: 'Chain broken at #40 · Verify ledger',
    })
  })
  it('separator text', () => {
    expect(dayLabel('2026-12-01')).toBe('1 Dec 2026')
    expect(
      separatorText({ day: '2026-12-01', status: 'sealed', fingerprint: '9f3a' + '0'.repeat(56) + 'c21e' }),
    ).toBe('1 Dec 2026 · block sealed · fingerprint 9f3a…c21e')
    expect(separatorText({ day: '2026-12-03', status: 'open', fingerprint: null })).toBe(
      '3 Dec 2026 · block open',
    )
  })
})

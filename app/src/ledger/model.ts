// Pure parts of the Ledger screen (08 §5.12): the virtual layout of day separators and entry rows,
// and the texts of cells, separators and seals (08 §3.18).
import type { SealState } from '../design/icons'
import type { LedgerDay, LedgerEntry } from '../lib/api'

/** Entry row and day separator heights (08 §5.12). */
export const ROW_H = 22
export const DAY_H = 28
/** Rows fetched per request; one page of a day block. */
export const PAGE = 200

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
const two = (n: number): string => String(n).padStart(2, '0')

// ---------- virtual layout ----------

/** Where every day block sits in the one long list: the separator, then its matching entries. */
export interface Layout {
  /** Top of each day's separator, px. */
  tops: number[]
  /** Entry rows of each day. */
  rows: number[]
  /** Height of the whole list, px. */
  height: number
  /** Rows of the grid, separators included. */
  count: number
  /** Grid row of each day's separator (row 1 is the header). */
  rowOf: number[]
}

export function layout(days: readonly { matching: number }[]): Layout {
  const tops: number[] = []
  const rows: number[] = []
  const rowOf: number[] = []
  let y = 0
  let count = 0
  for (const d of days) {
    tops.push(y)
    rows.push(d.matching)
    rowOf.push(count + 2)
    y += DAY_H + d.matching * ROW_H
    count += 1 + d.matching
  }
  return { tops, rows, height: y, count, rowOf }
}

export type Slot =
  { kind: 'day'; day: number; top: number } | { kind: 'entry'; day: number; index: number; top: number }

/** Index of the day block that covers `y` (the last block whose top is at or above it). */
export function dayAt(l: Layout, y: number): number {
  let lo = 0
  let hi = l.tops.length - 1
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1
    if ((l.tops[mid] ?? 0) <= y) lo = mid
    else hi = mid - 1
  }
  return lo
}

/** The slots between two scroll positions, plus `overscan` entry rows on both sides (08 §3.12: ± 20). */
export function slotsBetween(l: Layout, y0: number, y1: number, overscan = 20): Slot[] {
  const out: Slot[] = []
  if (l.tops.length === 0) return out
  const from = Math.max(0, y0 - overscan * ROW_H)
  const to = Math.min(l.height, y1 + overscan * ROW_H)
  for (let d = dayAt(l, from); d < l.tops.length; d++) {
    const top = l.tops[d] ?? 0
    if (top >= to) break
    if (top + DAY_H > from) out.push({ kind: 'day', day: d, top })
    const first = top + DAY_H
    const n = l.rows[d] ?? 0
    const i0 = Math.max(0, Math.floor((from - first) / ROW_H))
    const i1 = Math.min(n, Math.ceil((to - first) / ROW_H))
    for (let i = i0; i < i1; i++) out.push({ kind: 'entry', day: d, index: i, top: first + i * ROW_H })
  }
  return out
}

/** Top of one entry row, px. */
export function entryTop(l: Layout, day: number, index: number): number {
  return (l.tops[day] ?? 0) + DAY_H + index * ROW_H
}

/** Position of an entry in the grid, separators counted (for `aria-rowindex`; index −1 = the separator). */
export function rowIndex(l: Layout, day: number, index: number): number {
  return (l.rowOf[day] ?? 2) + 1 + index
}

/** Without a filter the entries of a day are its seqs counted down, so a seq has a fixed place. */
export function locateSeq(
  days: readonly Pick<LedgerDay, 'first_seq' | 'last_seq'>[],
  seq: number,
): { day: number; index: number } | null {
  for (let d = 0; d < days.length; d++) {
    const b = days[d]
    if (b !== undefined && seq >= b.first_seq && seq <= b.last_seq) return { day: d, index: b.last_seq - seq }
  }
  return null
}

/** The next entry position `step` rows away (separators are skipped), clamped to the list. */
export function moveBy(
  l: Layout,
  at: { day: number; index: number } | null,
  step: number,
): { day: number; index: number } | null {
  const total = l.rows.reduce((a, b) => a + b, 0)
  if (total === 0) return null
  let flat = 0
  if (at === null) flat = step > 0 ? 0 : total - 1
  else {
    for (let d = 0; d < at.day; d++) flat += l.rows[d] ?? 0
    flat = Math.max(0, Math.min(total - 1, flat + at.index + step))
  }
  for (let d = 0; d < l.rows.length; d++) {
    const n = l.rows[d] ?? 0
    if (flat < n) return { day: d, index: flat }
    flat -= n
  }
  return null
}

// ---------- texts ----------

/** `2026-12-01` → `1 Dec 2026` (the ledger day is a calendar date, not an instant). */
export function dayLabel(iso: string): string {
  const [y, m, d] = iso.split('-').map(Number)
  if (y === undefined || m === undefined || d === undefined) return iso
  return `${String(d)} ${MONTHS[m - 1] ?? ''} ${String(y)}`
}

/** `01 Dec 23:58:02`, local time (08 §5.12 SEALED). */
export function sealedLabel(ms: number): string {
  const d = new Date(ms)
  return `${two(d.getDate())} ${MONTHS[d.getMonth()] ?? ''} ${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`
}

/** `12 Mar 2024`, local time (CLAIMED). */
export function claimedLabel(ms: number): string {
  const d = new Date(ms)
  return `${two(d.getDate())} ${MONTHS[d.getMonth()] ?? ''} ${String(d.getFullYear())}`
}

/** UTC for the tooltip (08 §9: ledger times also in UTC). */
export function utcLabel(ms: number): string {
  return new Date(ms)
    .toISOString()
    .replace('T', ' ')
    .replace(/\.\d+Z$/, ' UTC')
}

/** `7c1e…a0` */
export function shortHash(hex: string): string {
  return hex.length <= 8 ? hex : `${hex.slice(0, 4)}…${hex.slice(-2)}`
}

/** `9f3a…c21e` */
export function shortFingerprint(hex: string): string {
  return hex.length <= 10 ? hex : `${hex.slice(0, 4)}…${hex.slice(-4)}`
}

const CLIENTS: Record<string, string> = {
  'claude-code': 'Claude Code',
  'claude-export': 'Claude.ai',
  'chatgpt-export': 'ChatGPT',
  'gemini-takeout': 'Gemini',
  'gemini-cli': 'Gemini CLI',
  'codex-cli': 'Codex',
  codex: 'Codex',
  cursor: 'Cursor',
  windsurf: 'Windsurf',
  antigravity: 'Antigravity',
  cortex: 'cortex',
}

/** `agent:claude-code`, `import:claude_code` → `Claude Code`. */
export function clientLabel(c: string): string {
  const k = c.replace(/^[a-z]+:/, '').replace(/_/g, '-')
  return CLIENTS[k] ?? k
}

/** AUTHOR cell: `human` / `machine · client` / `quoted` / `system`. */
export function authorLabel(e: Pick<LedgerEntry, 'author' | 'client'>): string {
  return e.author === 'machine' && e.client !== null ? `machine · ${clientLabel(e.client)}` : e.author
}

/** OP cell: `add` / `amend → #48001` / `tombstone` / `outcome → #…`. */
export function opLabel(e: Pick<LedgerEntry, 'op' | 'refers_to'>): string {
  return (e.op === 'amend' || e.op === 'outcome') && e.refers_to !== null
    ? `${e.op} → #${String(e.refers_to)}`
    : e.op
}

/** CONTENT cell: the first line of the sealed words, or why there are none. */
export function contentLabel(
  e: Pick<LedgerEntry, 'content' | 'forgotten' | 'hidden' | 'reason' | 'object'>,
): {
  text: string
  dim: boolean
} {
  if (e.forgotten) return { text: 'forgotten', dim: true }
  if (e.hidden !== null)
    return {
      text: e.hidden === 'not_mine' ? 'not mine' : e.hidden === 'exclusion' ? 'excluded' : 'hidden',
      dim: true,
    }
  if (e.object === 'system' || e.object === 'tombstone') {
    const reason = (e.reason ?? e.object).replace(/_/g, ' ')
    const rest = e.content ?? ''
    return { text: rest === '' ? reason : `${reason} · ${rest}`, dim: false }
  }
  if (e.content === null) return { text: 'not readable', dim: true }
  return { text: e.content === '' ? '(no text)' : e.content, dim: e.content === '' }
}

export type EntrySeal = Extract<SealState, 'verified' | 'unverified' | 'broken' | 'forgotten'>

/** SEAL cell of an entry (08 §3.18): full = sealed live, hollow = imported, red = chain broken here. */
export function entrySealState(e: Pick<LedgerEntry, 'verified' | 'forgotten'>, broken: boolean): EntrySeal {
  if (broken) return 'broken'
  if (e.forgotten) return 'forgotten'
  return e.verified ? 'verified' : 'unverified'
}

/** Tooltip of an entry seal, the literal texts of 08 §3.18. */
export function entrySealTitle(
  e: Pick<LedgerEntry, 'seq' | 'sealed_at' | 'claimed_at'>,
  state: EntrySeal,
): string {
  const sealed = `${claimedLabel(e.sealed_at)}, ${sealedLabel(e.sealed_at).slice(7, 12)}`
  if (state === 'broken') return `Chain broken at #${String(e.seq)} · Verify ledger`
  if (state === 'forgotten') return 'Forgotten · hash kept'
  if (state === 'verified') return `Verified · sealed ${sealed}`
  return `Unverified date · claimed ${e.claimed_at === null ? 'unknown' : claimedLabel(e.claimed_at)} · sealed ${claimedLabel(e.sealed_at)}`
}

/** Seal of a day block (08 §3.18, 06 §2.2): symbol, the word beside it and the literal tooltip. */
export function blockSeal(
  d: Pick<LedgerDay, 'seal' | 'services' | 'verify'>,
  firstBadSeq: number | null,
): { state: SealState; word: string; title: string } {
  if (d.verify === 'broken')
    return {
      state: 'broken',
      word: 'Broken',
      title:
        firstBadSeq === null
          ? 'Chain broken · Verify ledger'
          : `Chain broken at #${String(firstBadSeq)} · Verify ledger`,
    }
  if (d.seal === 'stamped')
    return {
      state: 'verified',
      word: 'Stamped',
      title: `Stamped · ${d.services.length > 0 ? d.services.map(serviceLabel).join(', ') : 'public time stamp'}`,
    }
  if (d.seal === 'pending')
    return { state: 'pending', word: 'Pending', title: 'Stamp pending · usually a few hours' }
  if (d.seal === 'sealed')
    return { state: 'unverified', word: 'Sealed', title: 'Sealed on this Mac · not stamped yet' }
  return { state: 'open', word: 'Open', title: 'Open · seals at midnight' }
}

function serviceLabel(s: string): string {
  return s === 'opentimestamps' ? 'OpenTimestamps' : s === 'rfc3161' ? 'RFC 3161' : s
}

/** The words of a day separator (08 §5.12), without the rules and the seal. */
export function separatorText(d: Pick<LedgerDay, 'day' | 'status' | 'fingerprint'>): string {
  const parts = [dayLabel(d.day), `block ${d.status}`]
  if (d.fingerprint !== null) parts.push(`fingerprint ${shortFingerprint(d.fingerprint)}`)
  return parts.join(' · ')
}

/** One entry as a TSV line for ⌘C (08 §3.12). */
export function tsv(e: LedgerEntry): string {
  return [
    String(e.seq),
    new Date(e.sealed_at).toISOString(),
    e.claimed_at === null ? '=' : new Date(e.claimed_at).toISOString(),
    authorLabel(e),
    opLabel(e),
    e.verified ? 'VERIFIED' : 'UNVERIFIED',
    contentLabel(e).text.replace(/\t/g, ' '),
    e.hash,
  ].join('\t')
}

/** `Jump to #…`: the number in the field, or null when it is not a sequence number. */
export function parseSeq(text: string): number | null {
  const m = /^\s*#?\s*(\d{1,15})\s*$/.exec(text)
  if (m === null) return null
  const n = Number(m[1])
  return n >= 1 ? n : null
}

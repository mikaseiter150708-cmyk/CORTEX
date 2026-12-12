// You → Recall Log (08 §5.8) and You → Memory (§5.10): the shapes of `GET /api/recall-log`,
// `GET /api/recall-log/{id}`, `GET /api/memory/entities`, `GET /api/memory/inspect` (crates/cortex/src/
// p4ui_api.rs) and pure functions over them.
import { z } from 'zod'
import { clientName } from '../ai/model'
import { sentenceCount } from '../lib/format'

export const Gave = z.object({
  lessons: z.number(),
  notes: z.number(),
  dead_ends: z.number(),
  decisions: z.number(),
  preferences: z.number(),
  /** context passages: records, facts and every other unit of CONTEXT */
  passages: z.number(),
})
export type Gave = z.infer<typeof Gave>

export const LogRow = z.object({
  id: z.string(),
  at: z.number(),
  client: z.string(),
  channel: z.string(),
  tool: z.string(),
  query: z.string().nullable(),
  task: z.string().nullable(),
  gave: Gave,
  tokens: z.number(),
  latency_ms: z.number(),
  helpful: z.boolean().nullable(),
  withheld: z.number(),
  mode: z.string(),
})
export type LogRow = z.infer<typeof LogRow>

export const LogPage = z.object({
  summary: z.object({
    reads: z.number(),
    avg_ms: z.number().nullable(),
    helpful: z.number(),
    by_client: z.array(z.object({ client: z.string(), reads: z.number() })),
  }),
  clients: z.array(z.string()),
  rows: z.array(LogRow),
  more: z.boolean(),
})
export type LogPage = z.infer<typeof LogPage>

export const LogDetail = z.object({
  id: z.string(),
  at: z.number(),
  client: z.string(),
  tool: z.string(),
  query: z.string().nullable(),
  text: z.string(),
  tokens: z.number(),
  latency_ms: z.number(),
  helpful: z.boolean().nullable(),
  items: z.array(
    z.object({
      rank: z.number(),
      type: z.string(),
      id: z.string(),
      section: z.string(),
      score: z.number(),
      tokens: z.number(),
    }),
  ),
})
export type LogDetail = z.infer<typeof LogDetail>

export type Range = 'today' | '7d' | '30d' | 'all'
export const RANGES: readonly (readonly [Range, string])[] = [
  ['today', 'Today'],
  ['7d', '7 days'],
  ['30d', '30 days'],
  ['all', 'All'],
]

/** The `since` of a range: local midnight today, 7 or 30 days back; nothing for All. */
export function sinceOf(r: Range, now: Date = new Date()): number | null {
  const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
  if (r === 'today') return midnight
  if (r === '7d') return midnight - 6 * 86_400_000
  if (r === '30d') return midnight - 29 * 86_400_000
  return null
}

/** What a read gave, short (08 §5.8 "{l} L · {n} N · {d} D", here with decisions "Dc", preferences
 *  "P" and the context passages "C"): only the kinds it holds, so a block of twelve passages reads
 *  "12 C", never "0 L · 0 N"; an empty read "nothing". The long form is the tooltip. */
export function gaveShort(g: Gave): string {
  const parts: string[] = []
  const add = (k: number, mark: string): void => {
    if (k > 0) parts.push(`${String(k)} ${mark}`)
  }
  add(g.lessons, 'L')
  add(g.notes, 'N')
  add(g.dead_ends, 'D')
  add(g.decisions, 'Dc')
  add(g.preferences, 'P')
  add(g.passages, 'C')
  return parts.length === 0 ? 'nothing' : parts.join(' · ')
}

export function gaveLong(g: Gave): string {
  const n = (k: number, one: string, many: string): string => `${String(k)} ${k === 1 ? one : many}`
  const parts: string[] = []
  if (g.lessons > 0) parts.push(n(g.lessons, 'lesson', 'lessons'))
  if (g.notes > 0) parts.push(n(g.notes, 'note', 'notes'))
  if (g.dead_ends > 0) parts.push(n(g.dead_ends, 'dead end', 'dead ends'))
  if (g.decisions > 0) parts.push(n(g.decisions, 'decision', 'decisions'))
  if (g.preferences > 0) parts.push(n(g.preferences, 'preference', 'preferences'))
  if (g.passages > 0) parts.push(n(g.passages, 'context passage', 'context passages'))
  return parts.length === 0 ? 'Nothing was given.' : `Gave ${parts.join(', ')}.`
}

/** The key of the GAVE column, for its header's tooltip. */
export const GAVE_KEY =
  'L lessons · N notes · D dead ends · Dc decisions · P preferences · C context passages'

/** The day of a read for the day dividers of a multi-day range: "Thu 4 Dec 2026". */
export function dayHead(ms: number): string {
  const d = new Date(ms)
  const days = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']
  const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
  return `${days[d.getDay()] ?? ''} ${String(d.getDate())} ${months[d.getMonth()] ?? ''} ${String(d.getFullYear())}`
}

/** Local day key of a time, to know where a new day starts in the list. */
export function dayKey(ms: number): string {
  const d = new Date(ms)
  return `${String(d.getFullYear())}-${String(d.getMonth())}-${String(d.getDate())}`
}

/** Facts the Memory Inspector lists: the active ones, or all (the count in its head is this list's). */
export function listedFacts(facts: Fact[], all: boolean): Fact[] {
  return all ? facts : facts.filter((f) => f.status === 'active')
}

/** A fact can be edited while it holds: not once it was retracted or a newer fact replaced it
 *  (critic round 2: Edit on a SUPERSEDED fact; the newer one is the one to correct). */
export function editable(f: Pick<Fact, 'status'>): boolean {
  return f.status !== 'retracted' && f.status !== 'superseded'
}

/** The summary line: "Today: 41 reads · Claude Code 29 · Cursor 12 · avg 182 ms · 3 marked helpful". */
export function summaryLine(p: LogPage, range: Range): string {
  const label = RANGES.find(([r]) => r === range)?.[1] ?? 'All'
  const s = p.summary
  const parts = [`${label}: ${sentenceCount(s.reads)} ${s.reads === 1 ? 'read' : 'reads'}`]
  for (const c of s.by_client.slice(0, 4)) parts.push(`${clientName(c.client)} ${sentenceCount(c.reads)}`)
  if (s.avg_ms !== null) parts.push(`avg ${String(s.avg_ms)} ms`)
  parts.push(`${sentenceCount(s.helpful)} marked helpful`)
  return parts.join(' · ')
}

/** Over the recall budget of 300 ms (05 §18.10, 08 §5.8). */
export const OVER_MS = 300

/** The `<cortex_memory>` block, split at its `[L:…]`, `[src: …]` marks so they can be chips. */
export function blockParts(text: string): { text: string; mark: boolean }[] {
  const out: { text: string; mark: boolean }[] = []
  const re = /\[(?:[LPDX]:[A-Z0-9]{4,8}|src:[^\]]+)\]/g
  let at = 0
  for (let m = re.exec(text); m !== null; m = re.exec(text)) {
    if (m.index > at) out.push({ text: text.slice(at, m.index), mark: false })
    out.push({ text: m[0], mark: true })
    at = m.index + m[0].length
  }
  if (at < text.length) out.push({ text: text.slice(at), mark: false })
  return out
}

// ---------- Memory Inspector ----------

export const Entity = z.object({ id: z.string(), name: z.string(), type: z.string(), mentions: z.number() })
export type Entity = z.infer<typeof Entity>

export const Fact = z.object({
  id: z.string(),
  subject: z.string(),
  predicate: z.string(),
  object: z.string(),
  negated: z.boolean(),
  valid_from: z.number().nullable(),
  valid_to: z.number().nullable(),
  status: z.string(),
  confidence: z.number(),
  recorded_at: z.number(),
  asserted_by: z.string(),
})
export type Fact = z.infer<typeof Fact>

const Item = z.object({ id: z.string(), title: z.string(), at: z.number(), severity: z.string().optional() })
export type Item = z.infer<typeof Item>

export const Inspect = z.object({
  entity: z.object({
    id: z.string(),
    name: z.string(),
    type: z.string(),
    mentions: z.number(),
    summary: z.string().nullable(),
    first_seen: z.number().nullable(),
    last_seen: z.number().nullable(),
  }),
  facts: z.array(Fact),
  notes: z.array(Item),
  lessons: z.array(Item),
  preferences: z.array(Item),
  decisions: z.array(Item),
  dead_ends: z.array(Item),
  given: z.object({ count: z.number(), days: z.number() }),
})
export type Inspect = z.infer<typeof Inspect>

const TYPES: Record<string, string> = {
  person: 'Person',
  project: 'Project',
  tool: 'Tool',
  concept: 'Concept',
  org: 'Organisation',
  organization: 'Organisation',
  place: 'Place',
}
export function typeLabel(t: string): string {
  return TYPES[t] ?? t.charAt(0).toUpperCase() + t.slice(1)
}

/** "Unifolio – charges – per seat" (a negated fact says "not"). */
export function factText(f: Fact): string {
  return `${f.subject} – ${f.predicate.replace(/_/g, ' ')}${f.negated ? ' not' : ''} – ${f.object}`
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
const month = (ms: number): string => {
  const d = new Date(ms)
  return `${MONTHS[d.getMonth()] ?? ''} ${String(d.getFullYear())}`
}

/** "since Oct 2026", "Mar 2025 – Oct 2026", "until Oct 2026", "always" (08 §5.10). */
export function validity(f: Fact): string {
  if (f.valid_from === null && f.valid_to === null) return `known since ${month(f.recorded_at)}`
  if (f.valid_to === null) return `since ${month(f.valid_from ?? f.recorded_at)}`
  if (f.valid_from === null) return `until ${month(f.valid_to)}`
  return `${month(f.valid_from)} – ${month(f.valid_to)}`
}

/** The common time axis of the validity bars: from the earliest start to now. */
export function axis(facts: Fact[], now: number): [number, number] {
  let lo = now
  for (const f of facts) lo = Math.min(lo, f.valid_from ?? f.recorded_at)
  return [lo, Math.max(now, lo + 86_400_000)]
}

/** Left and width of a fact's bar on the axis, in percent. */
export function bar(f: Fact, ax: [number, number]): { left: number; width: number } {
  const span = ax[1] - ax[0]
  const a = f.valid_from ?? f.recorded_at
  const b = f.valid_to ?? ax[1]
  const left = ((a - ax[0]) / span) * 100
  return { left: Math.max(0, left), width: Math.max(0.5, ((b - a) / span) * 100) }
}

export const STATUS: Record<string, string> = {
  active: 'ACTIVE',
  superseded: 'SUPERSEDED',
  disputed: 'DISPUTED',
  retracted: 'RETRACTED',
}

/** What the Forget modal of a fact says (08 §5.10): what changes, what stays. */
export function forgetText(a: { sources: number; given: number }): string {
  const given =
    a.given === 0
      ? 'No AI has been given it yet.'
      : `It was given to your AIs ${String(a.given)} ${a.given === 1 ? 'time' : 'times'}; from now on it is not.`
  const sources =
    a.sources === 0
      ? ''
      : ` The ${a.sources === 1 ? 'entry' : `${String(a.sources)} entries`} it came from ${a.sources === 1 ? 'stays' : 'stay'} in your record.`
  return `${given} It stays under All as retracted, and no later run finds it again.${sources}`
}

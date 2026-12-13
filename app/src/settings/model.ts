// Settings → Advanced, Memory (20 §3.7): the answer of `GET /api/memory`, read tolerantly, and what
// the page shows of it. Pure functions; every number comes from the service, nothing is assumed here.
import { z } from 'zod'
import { sentenceCount } from '../lib/format'
import type { PressureLevel } from '../lib/pressure'

const MIB = 1024 * 1024

const Proc = z.object({
  pid: z.number(),
  role: z.string(),
  bytes: z.number(),
  name: z.string().optional(),
})
// a budget is named by `id` (or `state`) and limited by `limit_bytes` (or `bytes`)
const Budget = z.object({
  id: z.string().optional(),
  state: z.string().optional(),
  limit_bytes: z.number().optional(),
  bytes: z.number().optional(),
  kind: z.string().optional(),
  what: z.string().optional(),
})
const External = z.object({ name: z.string(), pid: z.number(), bytes: z.number() })

/** The answer of the service. Fields this page does not know are ignored. */
export const Memory = z.object({
  total_bytes: z.number(),
  state: z.string(),
  processes: z.array(Proc),
  budgets: z.array(Budget).optional(),
  // the line the service compares with, bridges included: the peak line with a window
  // (`limit_bytes`) and the line at rest (`rest_limit_bytes`)
  limit_bytes: z.number().nullish(),
  rest_limit_bytes: z.number().nullish(),
  external_models: z.array(External).optional(),
  external: z.array(External).optional(),
  external_models_shown: z.boolean().optional(),
  service: z.object({ pressure: z.string().optional() }).optional(),
})
export type Memory = z.infer<typeof Memory>

/** The states a budget of 20 §2 applies to, in the order of the page. */
export type MemState = 'idle' | 'load' | 'hidden' | 'background'

const BUDGET_LABELS: Record<string, string> = {
  idle: 'Window open, at rest',
  load: 'Window open, full load',
  hidden: 'Minimised, covered or screen off',
  background: 'Background, window closed',
  mcp: 'Each MCP bridge',
  million: 'Record with 1,000,000 entries, at rest',
  import: 'Import of a 1 GB export, service above rest',
  embed: 'Embedding job, service above rest',
  // the service's own words ("model file + up to this, back after 60 s") were cut to "ba…" (D-120)
  builtin_job: 'Built-in AI working, beside its model file',
}
const BUDGET_ORDER = Object.keys(BUDGET_LABELS)
const STATES: readonly string[] = ['idle', 'load', 'hidden', 'background']

const ROLE_LABELS: Record<string, string> = {
  service: 'Service',
  app: 'App',
  web_content: 'Web content',
  web_gpu: 'Graphics',
  web_network: 'Network',
  mcp: 'MCP bridge',
}
const ROLE_ORDER = Object.keys(ROLE_LABELS)

/** Bytes as MB the way Activity Monitor and `ramcheck` count them (1 MB = 1024 × 1024 bytes). */
export function mb(bytes: number): string {
  const v = Math.round((bytes / MIB) * 10) / 10
  return v >= 100 ? `${sentenceCount(Math.round(v))} MB` : `${v.toFixed(1)} MB`
}

/** A budget as the spec writes it: `≤ 220 MB`, `≤ 300 MB peak`, `≤ 4 MB each`, `+ ≤ 200 MB`. */
export function limitText(bytes: number, kind?: string): string {
  const n = `≤ ${sentenceCount(Math.round(bytes / MIB))} MB`
  if (kind === 'growth') return `+ ${n}`
  if (kind === 'peak') return `${n} peak`
  if (kind === 'each') return `${n} each`
  return n
}

/**
 * The state the service names. It cannot see whether the brain is at rest and says `window`; the
 * person reading this page has the window open with the brain resting behind it, so that is `idle`.
 */
export function stateOf(raw: string): MemState | null {
  if (raw === 'window') return 'idle'
  return STATES.includes(raw) ? (raw as MemState) : null
}

export interface ProcRow {
  key: string
  label: string
  pid: number
  bytes: number
  /** Bytes over the budget of this process alone (a bridge over its 4 MB); 0 when within. */
  over: number
}

export interface BudgetRow {
  id: string
  label: string
  limit: string
  /** The budget of the state CORTEX is in right now. */
  current: boolean
}

export interface ExternalRow {
  key: string
  name: string
  pid: number
  bytes: number
}

export interface MemoryView {
  state: MemState | null
  /** CORTEX in total: the processes of the app, never the models of other programs. */
  total: number
  /** The line the total is compared with: the budget of the state plus 4 MB per bridge. */
  limit: number | null
  /** Bytes over that line; 0 when within it or when no budget is known. */
  over: number
  /** Running bridges; each one moves the line by its own budget. */
  bridges: number
  /** The process that holds the most. */
  largest: ProcRow | null
  processes: ProcRow[]
  budgets: BudgetRow[]
  external: ExternalRow[]
  /** `ram.show_external_models`. */
  externalShown: boolean
  /** What the service says about memory pressure, when it says it. */
  pressure: PressureLevel | null
  /** The service found no window of the app while this page is open: the page runs outside the app (a
   *  browser), so the "window closed" budget is not the line to compare with (critic 7A finding 8). */
  outside: boolean
}

const rank = (order: readonly string[], id: string): number => {
  const i = order.indexOf(id)
  return i < 0 ? order.length : i
}

/** What the page shows of an answer. */
export function view(raw: Memory): MemoryView {
  const limits = new Map<string, { bytes: number; kind: string | undefined; what: string | undefined }>()
  for (const b of raw.budgets ?? []) {
    const id = b.id ?? b.state
    const bytes = b.limit_bytes ?? b.bytes
    if (id !== undefined && bytes !== undefined) limits.set(id, { bytes, kind: b.kind, what: b.what })
  }
  const each = limits.get('mcp')?.bytes

  const sorted = [...raw.processes].sort(
    (a, b) => rank(ROLE_ORDER, a.role) - rank(ROLE_ORDER, b.role) || a.pid - b.pid,
  )
  const bridges = sorted.filter((p) => p.role === 'mcp').length
  let bridge = 0
  const processes = sorted.map((p): ProcRow => {
    const known = ROLE_LABELS[p.role]
    const label =
      p.role === 'mcp' && bridges > 1
        ? `MCP bridge ${String(++bridge)}`
        : (known ?? (p.name !== undefined && p.name !== '' ? p.name : 'Process'))
    const over = p.role === 'mcp' && each !== undefined ? Math.max(0, p.bytes - each) : 0
    return { key: `${p.role}:${String(p.pid)}`, label, pid: p.pid, bytes: p.bytes, over }
  })
  const largest = processes.reduce<ProcRow | null>((m, p) => (m === null || p.bytes > m.bytes ? p : m), null)

  const state = stateOf(raw.state)
  // whoever reads this is a page that is open; a service that sees no window of the app is being read
  // from outside it (a browser): its "window closed" line does not apply to what this page costs
  const outside = raw.state === 'background'
  let limit: number | null = null
  if (outside) limit = null
  else if (raw.state === 'window' && typeof raw.rest_limit_bytes === 'number') limit = raw.rest_limit_bytes
  else if (raw.state === 'background' && typeof raw.limit_bytes === 'number') limit = raw.limit_bytes
  else {
    const base = state === null ? undefined : limits.get(state)?.bytes
    if (base !== undefined) limit = base + bridges * (each ?? 0)
  }

  const budgets = [...limits.entries()]
    .sort(([a], [b]) => rank(BUDGET_ORDER, a) - rank(BUDGET_ORDER, b))
    .map(([id, b]): BudgetRow => ({
      id,
      label: BUDGET_LABELS[id] ?? b.what ?? id,
      limit: limitText(b.bytes, b.kind ?? (id === 'mcp' ? 'each' : id === 'load' ? 'peak' : undefined)),
      // read from outside the app window, no row is "now": the window-closed line did not describe what
      // this page costs (critic 7A round 2, finding 4: "NOW · 118 MB" against 45 MB; D-120)
      current: id === state && !outside,
    }))

  const external = [...(raw.external_models ?? raw.external ?? [])]
    .sort((a, b) => b.bytes - a.bytes || a.pid - b.pid)
    .map((e): ExternalRow => ({
      key: `${e.name}:${String(e.pid)}`,
      name: e.name,
      pid: e.pid,
      bytes: e.bytes,
    }))

  const said = raw.service?.pressure
  return {
    state,
    total: raw.total_bytes,
    limit,
    over: limit === null ? 0 : Math.max(0, raw.total_bytes - limit),
    bridges,
    largest,
    processes,
    budgets,
    external,
    externalShown: raw.external_models_shown ?? true,
    pressure: said === 'normal' || said === 'warn' || said === 'critical' ? said : null,
    outside,
  }
}

/** The sentence under the total: within the line, over it, or no line to compare with. */
export function verdict(v: MemoryView): string {
  if (v.outside)
    return 'Read from outside the CORTEX window: no budget applies here. The budgets below are for the app.'
  if (v.limit === null) return 'No budget is known for this state.'
  if (v.over > 0) {
    const cause = v.largest === null ? '' : ` · largest: ${v.largest.label}, ${mb(v.largest.bytes)}`
    return `Over budget by ${mb(v.over)}${cause}`
  }
  return `Within budget · ${mb(v.limit - v.total)} left`
}

/** The line the total is held against; bridges move it: `budget 228 MB with 2 MCP bridges`. */
export function lineText(v: MemoryView): string {
  if (v.limit === null) return ''
  if (v.bridges === 0) return `budget ${mb(v.limit)}`
  return `budget ${mb(v.limit)} with ${String(v.bridges)} MCP ${v.bridges === 1 ? 'bridge' : 'bridges'}`
}

/** Why the memory could not be read, in words for the person. */
export function reason(code: string, message: string): string {
  if (code === 'NOT_FOUND' || message === 'HTTP 404') return 'This service does not report its memory yet.'
  if (code === 'CORTEX_UNAVAILABLE') return message
  if (code === 'FORMAT') return 'The service answered in a form this page does not know.'
  return message
}

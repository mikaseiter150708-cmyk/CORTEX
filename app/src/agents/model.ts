// Lab → Council and Lab → Code (13 §2.1–2.2, 14 §1–2): the answers of the service as types, and the
// pure parts of the views — where the agents sit around the core, which cells a Pipeline column
// holds, where a file card sits in the swarm and which files a scrub position shows. Nothing here
// asks the service.
import { z } from 'zod'

const n = z.number()
const s = z.string()

export const Cell = z.object({
  stage: s,
  model: s.nullable(),
  sub: n.nullable(),
  content: s.nullable(),
  verdict: s.nullable(),
  reason: s.nullable(),
  tokens_in: n.nullable(),
  tokens_out: n.nullable(),
  cost_minor: n.nullable(),
  at: n,
  /** what the cell says in words (the service writes it: titles, not ids; no markdown marks) */
  text: s.optional(),
})
export type Cell = z.infer<typeof Cell>

export const Run = z.object({
  id: s,
  header: s,
  question: s,
  origin: s,
  task_kind: s,
  models: z.array(s),
  status: s,
  agreement: s.nullable(),
  cost_usd: n,
  started_at: n,
  finished_at: n.nullable(),
  answer_md: s.nullable(),
  recall_hash: s.nullable(),
  columns: z.array(z.object({ stage: s, reached: z.boolean(), cells: z.array(Cell) })),
})
export type Run = z.infer<typeof Run>

export const Runs = z.object({
  runs: z.array(
    z.object({ id: s, question: s, status: s, agreement: s.nullable(), cost_minor: n, started_at: n }),
  ),
})
export type Runs = z.infer<typeof Runs>

export const Client = z.object({
  id: s,
  slug: s,
  label: s,
  locality: s,
  last_seen: n.nullable(),
  active: z.boolean(),
  calls: n,
  today: n.optional(),
  open: n.optional(),
})
export type Client = z.infer<typeof Client>

export const ToolCall = z.object({
  id: n,
  client: s.nullable(),
  tool: s,
  status: s,
  latency_ms: n.nullable(),
  visible_ms: n,
  at: n,
})
export type ToolCall = z.infer<typeof ToolCall>

export const Constellation = z.object({
  core: z.object({ serving: n, line: s, certified: n, certified_line: s }),
  clients: z.array(Client),
  calls: z.array(ToolCall),
  open: z.array(ToolCall).optional(),
  costs: z.array(z.object({ day: n, close_minor: n, check_minor: n })),
  cursor: n,
})
export type Constellation = z.infer<typeof Constellation>

export const FileCard = z.object({
  path: s,
  reads: n,
  edits: n,
  creates: n,
  deletes: n,
  lines_read: n,
  lines_changed: n,
  first_at: n,
  last_at: n,
  accesses: n,
  in_context: z.boolean(),
  marks: z.array(z.object({ id: s, rule: s })),
})
export type FileCard = z.infer<typeof FileCard>

export const Access = z.object({
  path: s,
  op: s,
  at: n,
  record: s,
  lines: n,
  excerpt: s.nullable(),
  before: z.object({ record: s, speaker: s, text: s, at: n }).nullable(),
})
export type Access = z.infer<typeof Access>

export const Swarm = z.object({
  session: s,
  agent: s,
  project: s,
  header: s,
  started_at: n,
  ended_at: n,
  totals: z.object({ files: n, lines_read: n, lines_changed: n, tokens: n }),
  files: z.array(FileCard),
  edges: z.array(z.object({ from: s, to: s, kind: s, weight: n })),
  timeline: z.array(z.object({ at: n, path: s, op: s })),
  accesses: z.record(s, z.array(Access)),
})
export type Swarm = z.infer<typeof Swarm>

export const Ops = z.object({
  session: s,
  agent: s,
  headline: s,
  metrics: z.object({
    latency_ms: n.nullable(),
    tokens: n,
    tool_calls: n,
    context: n,
    context_estimate: z.boolean(),
    memory: n,
    status: s,
  }),
  roles: z.array(z.object({ n: s, role: s, title: s, calls: n, detail: z.record(s, z.unknown()) })),
  terminal: z.object({ command: s, at: n, failed: z.boolean() }).nullable(),
  verification: z.record(s, z.array(z.object({ at: n, passed: z.boolean(), command: s }))),
  pipeline: z.array(z.object({ part: n, role: s.nullable(), calls: n })),
})
export type Ops = z.infer<typeof Ops>

export const RouterCell = z.object({
  model: s,
  task_kind: s,
  score: n.nullable(),
  trials: n,
  wins: n,
  label: s,
})
export type RouterCell = z.infer<typeof RouterCell>

export const RouterView = z.object({
  mode: s,
  min_trials: n,
  kinds: z.array(z.object({ task_kind: s, cells: z.array(RouterCell), best: RouterCell.nullable() })),
})
export type RouterView = z.infer<typeof RouterView>

/** The router window as a table (13 §1.3): the models as columns (most observed first), one row per
 *  task kind with at least one observation, every cell its score or "too few" (13 test 10). */
export function routerTable(r: RouterView): {
  models: string[]
  rows: { kind: string; cells: (RouterCell | null)[]; best: string | null }[]
} {
  const trials = new Map<string, number>()
  for (const k of r.kinds) for (const c of k.cells) trials.set(c.model, (trials.get(c.model) ?? 0) + c.trials)
  const models = [...trials.keys()].sort(
    (a, b) => (trials.get(b) ?? 0) - (trials.get(a) ?? 0) || a.localeCompare(b),
  )
  const rows = r.kinds
    .filter((k) => k.cells.length > 0)
    .map((k) => ({
      kind: k.task_kind,
      cells: models.map((m) => k.cells.find((c) => c.model === m) ?? null),
      best: k.best?.model ?? null,
    }))
  return { models, rows }
}

/** The four rows of the verification matrix, in order (14 §2). */
/** Agent Ops' LATENCY: "—" when no wait was measured, milliseconds under a second ("420 MS"),
 *  seconds above ("6.5 S"); never "0.0 S" (critic 6A round 2: a wait of nothing is no wait). */
export function latencyText(ms: number | null): string {
  if (ms === null || ms <= 0) return '—'
  if (ms < 1000) return `${String(Math.round(ms))} MS`
  return `${(ms / 1000).toFixed(1)} S`
}

export const CHECKS = ['tests', 'lint', 'typecheck', 'build'] as const

export interface Point {
  x: number
  y: number
}

/**
 * Where the agents sit around the core (13 §2.1): on an ellipse, evenly, the first one at the top,
 * clockwise. `w`/`h` are the drawing's size; the core is its centre.
 */
export function orbit(count: number, w: number, h: number): Point[] {
  const cx = w / 2
  const cy = h / 2
  const rx = w * 0.38
  const ry = h * 0.36
  return Array.from({ length: count }, (_, i) => {
    const a = -Math.PI / 2 + (2 * Math.PI * i) / Math.max(1, count)
    return { x: cx + rx * Math.cos(a), y: cy + ry * Math.sin(a) }
  })
}

/** The curved line from an agent to the core: a quadratic curve bent to the right of the way in. */
export function curve(from: Point, to: Point): string {
  const mx = (from.x + to.x) / 2
  const my = (from.y + to.y) / 2
  const dx = to.x - from.x
  const dy = to.y - from.y
  const bend = 0.18
  const c = { x: mx - dy * bend, y: my + dx * bend }
  return `M${f(from.x)} ${f(from.y)} Q${f(c.x)} ${f(c.y)} ${f(to.x)} ${f(to.y)}`
}

function f(v: number): string {
  return v.toFixed(1)
}

/** `CALL 7E1A`: the last four characters of a run id, upper case. */
export function callTag(id: string): string {
  return `CALL ${id.slice(-4).toUpperCase()}`
}

/** A Pipeline cell as one mono line: sub-question, model, the first line of the content. */
export function cellLine(c: Cell): string {
  const who = c.model === null ? '' : `${c.model.toUpperCase()} · `
  const part = c.sub === null ? '' : `${String(c.sub + 1)} · `
  const text = (c.content ?? '').split('\n')[0] ?? ''
  return `${part}${who}${text.length > 140 ? `${text.slice(0, 139)}…` : text}`
}

/** Kept or declined, for the check marks of VERIFY. */
export function verdictMark(c: Cell): '✓' | '✕' | '' {
  if (c.verdict === 'kept') return '✓'
  if (c.verdict === 'declined') return '✕'
  return ''
}

/** Files touched up to `until` (all when null), from the timeline (14 test 5). */
export function touchedUntil(sw: Swarm, until: number | null): Set<string> {
  const out = new Set<string>()
  for (const t of sw.timeline) if (until === null || t.at <= until) out.add(t.path)
  return out
}

export interface Placed {
  card: FileCard
  x: number
  y: number
  w: number
  h: number
}

/** Room kept free around the context core (its outer ring plus a margin). */
export const CORE_R = 92
/** The least gap between two cards (no card touches another: critic 6A #6). */
export const GAP = 14

/** A card's size by its accesses (14 test 1): √ so a file read fifty times does not hide the rest. */
export function cardSize(accesses: number, most: number): { w: number; h: number } {
  const k = Math.sqrt(accesses / Math.max(1, most))
  return { w: Math.round(96 + 84 * k), h: Math.round(40 + 12 * k) }
}

/**
 * The swarm (14 §1): the context core in the middle, every file a card on rings around it in the
 * order it was first touched, the size by its accesses. Cards in the agent's context sit on the
 * inner ring. Then the cards are pushed apart until none touches another or the core (a few
 * dozen rounds on a grid of buckets, so 2,000 cards stay fast: 14 test 17), and kept inside the box.
 */
export function placeCards(files: FileCard[], w: number, h: number): Placed[] {
  const sorted = [...files].sort((a, b) => a.first_at - b.first_at || a.path.localeCompare(b.path))
  const most = Math.max(1, ...files.map((c) => c.accesses))
  const inner = sorted.filter((c) => c.in_context)
  const outer = sorted.filter((c) => !c.in_context)
  const cx = w / 2
  const cy = h / 2
  const out: Placed[] = []
  const ring = (list: FileCard[], r: number, rxScale: number, turn: number): void => {
    list.forEach((card, i) => {
      const a = -Math.PI / 2 + turn + (2 * Math.PI * i) / Math.max(1, list.length)
      const { w: cw, h: ch } = cardSize(card.accesses, most)
      out.push({
        card,
        x: cx + r * rxScale * Math.cos(a) - cw / 2,
        y: cy + r * Math.sin(a) - ch / 2,
        w: cw,
        h: ch,
      })
    })
  }
  // big sessions: more rings, so the first guess is already loose
  const rings = Math.max(1, Math.ceil(outer.length / 28))
  ring(inner, Math.min(w, h) * 0.24, 1.55, 0)
  for (let k = 0; k < rings; k++) {
    const part = outer.filter((_, i) => i % rings === k)
    ring(part, Math.min(w, h) * (0.4 + (0.08 * k) / Math.max(1, rings - 1 || 1)), 1.6, k * 0.37)
  }
  separate(out, w, h)
  return out
}

/** Push overlapping cards apart (and out of the core), inside the box. Deterministic. */
export function separate(cards: Placed[], w: number, h: number, rounds = 80): void {
  const cx = w / 2
  const cy = h / 2
  const cell = 160
  for (let round = 0; round < rounds; round++) {
    let moved = false
    const grid = new Map<number, number[]>()
    const key = (gx: number, gy: number): number => gx * 4096 + gy
    cards.forEach((c, i) => {
      const gx0 = Math.floor((c.x - GAP) / cell)
      const gx1 = Math.floor((c.x + c.w + GAP) / cell)
      const gy0 = Math.floor((c.y - GAP) / cell)
      const gy1 = Math.floor((c.y + c.h + GAP) / cell)
      for (let gx = gx0; gx <= gx1; gx++)
        for (let gy = gy0; gy <= gy1; gy++) {
          const k = key(gx + 64, gy + 64)
          const l = grid.get(k)
          if (l === undefined) grid.set(k, [i])
          else l.push(i)
        }
    })
    const seen = new Set<number>()
    for (const list of grid.values())
      for (let a = 0; a < list.length; a++)
        for (let b = a + 1; b < list.length; b++) {
          const i = list[a] ?? 0
          const j = list[b] ?? 0
          const pair = Math.min(i, j) * 100_000 + Math.max(i, j)
          if (seen.has(pair)) continue
          seen.add(pair)
          const p = cards[i]
          const q = cards[j]
          if (p === undefined || q === undefined) continue
          const ox = Math.min(p.x + p.w, q.x + q.w) - Math.max(p.x, q.x) + GAP
          const oy = Math.min(p.y + p.h, q.y + q.h) - Math.max(p.y, q.y) + GAP
          if (ox <= 0 || oy <= 0) continue
          moved = true
          // along the shorter overlap, each half the way, away from each other
          if (ox / (p.w + q.w) < oy / (p.h + q.h)) {
            const d = (p.x + p.w / 2 <= q.x + q.w / 2 ? -1 : 1) * (ox / 2 + 0.5)
            p.x += d
            q.x -= d
          } else {
            const d = (p.y + p.h / 2 <= q.y + q.h / 2 ? -1 : 1) * (oy / 2 + 0.5)
            p.y += d
            q.y -= d
          }
        }
    for (const c of cards) {
      // out of the core: the nearest point of the card at least CORE_R from the centre
      const nx = Math.max(c.x, Math.min(cx, c.x + c.w))
      const ny = Math.max(c.y, Math.min(cy, c.y + c.h))
      const d = Math.hypot(nx - cx, ny - cy)
      if (d < CORE_R) {
        const mx = c.x + c.w / 2 - cx
        const my = c.y + c.h / 2 - cy
        const len = Math.hypot(mx, my) || 1
        c.x += (mx / len) * (CORE_R - d + 1)
        c.y += (my / len) * (CORE_R - d + 1)
        moved = true
      }
      const x = Math.min(Math.max(4, c.x), w - c.w - 4)
      const y = Math.min(Math.max(4, c.y), h - c.h - 4)
      if (x !== c.x || y !== c.y) {
        c.x = x
        c.y = y
      }
    }
    if (!moved) break
  }
}

/** Do two placed cards touch (with the gap)? For the tests. */
export function touching(a: Placed, b: Placed, gap = 1): boolean {
  return a.x < b.x + b.w + gap && b.x < a.x + a.w + gap && a.y < b.y + b.h + gap && b.y < a.y + a.h + gap
}

/**
 * The name a card shows: the file name, and where two files share it, as many folders in front as
 * make them different (`routes/places.rs`, `tests/places.rs`: critic 6A #6).
 */
export function cardLabels(paths: string[]): Map<string, string> {
  const parts = new Map(paths.map((p) => [p, p.split('/')]))
  const depth = new Map(paths.map((p) => [p, 1]))
  for (let round = 0; round < 8; round++) {
    const by = new Map<string, string[]>()
    for (const p of paths) {
      const seg = parts.get(p) ?? [p]
      const l = seg.slice(-(depth.get(p) ?? 1)).join('/')
      by.set(l, [...(by.get(l) ?? []), p])
    }
    let again = false
    for (const list of by.values())
      if (list.length > 1)
        for (const p of list) {
          const seg = parts.get(p) ?? [p]
          const d = depth.get(p) ?? 1
          if (d < seg.length) {
            depth.set(p, d + 1)
            again = true
          }
        }
    if (!again) break
  }
  return new Map(paths.map((p) => [p, (parts.get(p) ?? [p]).slice(-(depth.get(p) ?? 1)).join('/')]))
}

/**
 * An edge of the swarm as a curve bent towards the core: lines between the same parts of the ring
 * gather into bundles instead of crossing the picture as a hairball (critic 6A #6).
 */
export function bundled(a: Point, b: Point, core: Point, pull = 0.55): string {
  const mx = (a.x + b.x) / 2
  const my = (a.y + b.y) / 2
  const c = { x: mx + (core.x - mx) * pull, y: my + (core.y - my) * pull }
  return `M${f(a.x)} ${f(a.y)} Q${f(c.x)} ${f(c.y)} ${f(b.x)} ${f(b.y)}`
}

/** A point on the quadratic curve of `curve()` at u ∈ [0, 1] (the Constellation's light dots). */
export function onCurve(from: Point, to: Point, u: number): Point {
  const mx = (from.x + to.x) / 2
  const my = (from.y + to.y) / 2
  const dx = to.x - from.x
  const dy = to.y - from.y
  const c = { x: mx - dy * 0.18, y: my + dx * 0.18 }
  const v = 1 - u
  return {
    x: v * v * from.x + 2 * v * u * c.x + u * u * to.x,
    y: v * v * from.y + 2 * v * u * c.y + u * u * to.y,
  }
}

/** Which edges the swarm draws: every import, and steps one after the other that happened at least
 *  `minSteps` times (all with `minSteps` 1). */
export function visibleEdges(edges: Swarm['edges'], minSteps: number): Swarm['edges'] {
  return edges.filter((e) => e.kind === 'import' || e.weight >= minSteps)
}

/** The access marks of a card in words: `4 READS · 2 EDITS · NEW` (critic 6A #7). */
export function accessWords(c: FileCard): { key: 'read' | 'edit' | 'create' | 'delete'; text: string }[] {
  const out: { key: 'read' | 'edit' | 'create' | 'delete'; text: string }[] = []
  if (c.reads > 0) out.push({ key: 'read', text: `${String(c.reads)} READ${c.reads === 1 ? '' : 'S'}` })
  if (c.edits > 0) out.push({ key: 'edit', text: `${String(c.edits)} EDIT${c.edits === 1 ? '' : 'S'}` })
  if (c.creates > 0) out.push({ key: 'create', text: 'NEW' })
  if (c.deletes > 0) out.push({ key: 'delete', text: 'DELETED' })
  return out
}

/** The file name of a path. */
export function base(path: string): string {
  const i = path.lastIndexOf('/')
  return i < 0 ? path : path.slice(i + 1)
}

/** `40 S` / `12 MIN` / `1 H 05 MIN` for a duration in ms. */
export function duration(ms: number): string {
  // under a minute in seconds: a live session of 40 s is not "0 MIN"
  if (ms < 60_000) return `${String(Math.max(0, Math.round(ms / 1000)))} S`
  const m = Math.max(0, Math.round(ms / 60_000))
  return m < 60
    ? `${String(m)} MIN`
    : `${String(Math.floor(m / 60))} H ${String(m % 60).padStart(2, '0')} MIN`
}

/** The colour role of a STATUS word (14 §2). */
export function statusTone(status: string): 'ok' | 'warn' | 'live' | 'idle' {
  if (status === 'EDITING') return 'live'
  if (status === 'TESTING') return 'warn'
  if (status === 'THINKING') return 'ok'
  return 'idle'
}

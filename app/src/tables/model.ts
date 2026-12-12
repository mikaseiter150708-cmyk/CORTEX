// The table builder's data (08 §5.15; docs/api/tables.md): what the service counts, what a saved table
// holds, and the pure helpers of the page (templates, smoothing, log scale, the answer's words). The
// numbers are the service's; nothing here counts entries.
import { z } from 'zod'

export const DIMS = [
  'month',
  'week',
  'day',
  'year',
  'weekday',
  'hour',
  'space',
  'project',
  'folder',
  'source',
  'speaker',
  'kind',
  'author',
  'tag',
] as const
export type Dim = (typeof DIMS)[number]

export const DIM_LABEL: Record<Dim, string> = {
  month: 'Month',
  week: 'Week',
  day: 'Day',
  year: 'Year',
  weekday: 'Weekday',
  hour: 'Hour',
  space: 'Space',
  project: 'Project',
  folder: 'Folder',
  source: 'Source',
  speaker: 'Speaker',
  kind: 'What it is',
  author: 'Author',
  tag: 'Tag',
}

export const TIME_DIMS: ReadonlySet<Dim> = new Set(['month', 'week', 'day', 'year', 'weekday', 'hour'])

export type Order = 'date' | 'count' | 'name'

export interface Merge {
  keys: string[]
  label?: string | null
}

export interface Axis {
  dim: Dim
  order?: Order | null
  hide?: string[]
  merge?: Merge[]
  largest?: number
}

export interface Filter {
  dim: Dim
  keys: string[]
}

/** What the service counts (`tables::Config`). */
export interface Config {
  across: Axis
  down?: Axis | null
  filter?: Filter | null
  from?: string | null
  to?: string | null
}

/** The six forms of 08 §5.15. */
export const FORMS = ['table', 'columns', 'bars', 'heatmap', 'waves', 'dots'] as const
export type Form = (typeof FORMS)[number]
export const FORM_LABEL: Record<Form, string> = {
  table: 'Table',
  columns: 'Columns',
  bars: 'Bars',
  heatmap: 'Heatmap',
  waves: 'Waves',
  dots: 'Dots',
}
export type Scale = 'linear' | 'log'

const Value1 = z.object({ key: z.string(), label: z.string(), count: z.number() })
export type Value1 = z.infer<typeof Value1>

const AxisOut = z.object({
  dim: z.enum(DIMS).nullable(),
  label: z.string(),
  values: z.array(Value1),
  hidden: z.array(Value1),
})
export type AxisOut = z.infer<typeof AxisOut>

export const Table = z.object({
  across: AxisOut,
  down: AxisOut,
  cells: z.array(z.array(z.number())),
  total: z.number(),
  entries: z.number(),
  max: z.number(),
  question: z.string(),
  answer: z.string(),
})
export type Table = z.infer<typeof Table>

export const Values = z.object({ dim: z.enum(DIMS), values: z.array(Value1) })

/** A saved table's `view_config`: the builder's state, or a view of the lens. */
export interface TableView {
  kind: 'table'
  table: Config
  form: Form
  scale?: Scale
  smoothing?: number
}
export interface LensView {
  kind: 'view'
  form: string
  spec?: Record<string, unknown>
}
export type ViewConfig = TableView | LensView

export const Saved = z.object({
  id: z.string(),
  name: z.string(),
  view_config: z.record(z.string(), z.unknown()),
  created_at: z.number(),
  updated_at: z.number(),
})
export type Saved = z.infer<typeof Saved>
export const SavedList = z.object({ tables: z.array(Saved) })
export const SavedOne = z.object({ table: Saved })

export const Written = z.object({ file: z.string(), path: z.string(), bytes: z.number() })
export type Written = z.infer<typeof Written>

/** START FROM (08 §5.15): three templates that set both axes. */
export const TEMPLATES: readonly { name: string; config: Config; form: Form }[] = [
  { name: 'Month × Folder', config: { across: { dim: 'month' }, down: { dim: 'folder' } }, form: 'heatmap' },
  { name: 'Speaker × Time', config: { across: { dim: 'month' }, down: { dim: 'speaker' } }, form: 'columns' },
  { name: 'Project × Intent', config: { across: { dim: 'kind' }, down: { dim: 'project' } }, form: 'table' },
]

export const DEFAULT_CONFIG: Config = { across: { dim: 'month' }, down: { dim: 'project' } }

/** Read a saved `view_config` back; null when it is not one of ours. */
export function readView(v: Record<string, unknown>): ViewConfig | null {
  if (v['kind'] === 'view' && typeof v['form'] === 'string') {
    const spec = v['spec']
    return {
      kind: 'view',
      form: v['form'],
      ...(spec !== null && typeof spec === 'object' ? { spec: spec as Record<string, unknown> } : {}),
    }
  }
  if (v['kind'] !== 'table') return null
  const t = v['table'] as Config | undefined
  const f = v['form']
  if (t === undefined || typeof t !== 'object' || !DIMS.includes(t.across.dim)) return null
  return {
    kind: 'table',
    table: t,
    form: FORMS.includes(f as Form) ? (f as Form) : 'table',
    scale: v['scale'] === 'log' ? 'log' : 'linear',
    smoothing: typeof v['smoothing'] === 'number' ? v['smoothing'] : 0,
  }
}

/** "Swap across and down" (a table without "down" keeps its single row). */
export function swap(c: Config): Config {
  if (c.down === undefined || c.down === null) return c
  return { ...c, across: c.down, down: c.across }
}

/** Set one axis' property; the other axis gives way when both would be the same. */
export function setDim(c: Config, which: 'across' | 'down', dim: Dim): Config {
  const other = which === 'across' ? c.down : c.across
  const next: Config = { ...c, [which]: { dim } }
  if (other !== undefined && other !== null && other.dim === dim) {
    const old = which === 'across' ? c.across.dim : (c.down?.dim ?? null)
    const free = old ?? DIMS.find((d) => d !== dim) ?? 'month'
    if (which === 'across') next.down = { dim: free }
    else next.across = { dim: free }
  }
  return next
}

/** Gaussian smoothing over `sigma` bins (Waves, 09 §6.1: σ = 2 bins for the hectic days). */
export function smooth(v: readonly number[], sigma: number): number[] {
  if (sigma <= 0 || v.length < 3) return [...v]
  const r = Math.ceil(sigma * 3)
  const w: number[] = []
  for (let k = -r; k <= r; k++) w.push(Math.exp(-(k * k) / (2 * sigma * sigma)))
  return v.map((_, i) => {
    let s = 0
    let n = 0
    for (let k = -r; k <= r; k++) {
      const j = i + k
      if (j < 0 || j >= v.length) continue
      const wk = w[k + r] ?? 0
      s += (v[j] ?? 0) * wk
      n += wk
    }
    return n > 0 ? s / n : 0
  })
}

/** A value on the axis of a form, 0…1 of the largest (`log`: log10(1 + v)). */
export function scaled(v: number, max: number, scale: Scale): number {
  if (max <= 0 || v <= 0) return 0
  if (scale === 'log') return Math.log10(1 + v) / Math.log10(1 + max)
  return v / max
}

/** Rows for "Export counts" (CSV): the head, a row per down value with its total, the total row. */
export function countRows(t: Table): string[][] {
  const head = [`${t.down.label} \\ ${t.across.label}`, ...t.across.values.map((v) => v.label), 'Total']
  const rows = t.down.values.map((d, i) => {
    const r = t.cells[i] ?? []
    return [d.label, ...r.map(String), String(r.reduce((a, b) => a + b, 0))]
  })
  const last = [
    'Total',
    ...t.across.values.map((_, j) => String(t.cells.reduce((a, r) => a + (r[j] ?? 0), 0))),
  ]
  last.push(String(t.total))
  return [head, ...rows, last]
}

/** A short, file-name friendly title of a table ("projects by month"). */
export function tableTitle(c: Config): string {
  const a = DIM_LABEL[c.across.dim].toLowerCase()
  if (c.down === undefined || c.down === null) return `entries by ${a}`
  return `${DIM_LABEL[c.down.dim].toLowerCase()} by ${a}`
}

/** The camera angle in words, for VoiceOver (spec 16 §1.2). */
export function angleWords(yawDeg: number, pitchDeg: number): string {
  const y = Math.round(yawDeg)
  const p = Math.round(pitchDeg)
  if (y === 0 && p === 0) return 'Front view'
  const parts: string[] = []
  if (y !== 0) parts.push(`turned ${String(Math.abs(y))}° ${y > 0 ? 'right' : 'left'}`)
  if (p !== 0) parts.push(`tilted ${String(Math.abs(p))}° ${p > 0 ? 'back' : 'forward'}`)
  const s = parts.join(', ')
  return s.charAt(0).toUpperCase() + s.slice(1)
}

/** The builder's state named in the URL hash, if any. */
export function fromHash(hash: string): { config: Config; form: Form | null } | null {
  const h = new URLSearchParams(hash.replace(/^#/, ''))
  const across = h.get('across')
  if (across === null || !DIMS.includes(across as Dim)) return null
  const down = h.get('down')
  const config: Config = {
    across: { dim: across as Dim },
    down:
      down === null
        ? (DEFAULT_CONFIG.down ?? null)
        : down === 'none' || !DIMS.includes(down as Dim)
          ? null
          : { dim: down as Dim },
  }
  if (config.down?.dim === config.across.dim) config.down = null
  const f = h.get('form')
  return { config, form: FORMS.includes(f as Form) ? (f as Form) : null }
}

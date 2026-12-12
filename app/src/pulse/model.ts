// Pulse (spec/12_pulse_dashboard.md): the answer of `GET /api/pulse` and what the page makes of it.
// Every number and its words come from the service (`cortex_core::pulse::tiles`), so the page,
// `cortex pulse` and the MCP tool show the same numbers (12 test 18); the page only draws them.
import { z } from 'zod'

export const Tile = z.object({
  id: z.string(),
  /** Plain-English title (D-062); an older service sends none, the page then names the key itself. */
  title: z.string().optional(),
  size: z.enum(['1x1', '2x1', '2x2']),
  value: z.number().nullable(),
  display: z.string(),
  note: z.string(),
  estimate: z.boolean(),
  empty: z.string().nullable(),
  source: z.string(),
  calc: z.string(),
  open: z.string(),
  spoken: z.string(),
  data: z.record(z.string(), z.unknown()),
})
export type Tile = z.infer<typeof Tile>

export const TickerLine = z.object({ at: z.number(), kind: z.string(), text: z.string() })
export type TickerLine = z.infer<typeof TickerLine>

export const Hero = z.object({
  records: z.number(),
  records_display: z.string(),
  tokens_today: z.number(),
  tokens_display: z.string(),
  recalls_today: z.number(),
  recalls_display: z.string(),
  sessions_live: z.number(),
})
export type Hero = z.infer<typeof Hero>

export const Pulse = z.object({
  at: z.number(),
  tz: z.string(),
  day_start: z.number(),
  month_start: z.number(),
  hero: Hero,
  tiles: z.array(Tile),
  ticker: z.array(TickerLine),
  /** The AI numbers come from invented demo rows; an older service does not say. */
  demo: z.boolean().optional(),
})
export type Pulse = z.infer<typeof Pulse>

/** A number list out of a tile's data (missing or wrong: empty). */
export function nums(v: unknown): number[] {
  return Array.isArray(v) ? v.map((x) => (typeof x === 'number' && Number.isFinite(x) ? x : 0)) : []
}

/** A matrix of numbers out of a tile's data. */
export function grid(v: unknown): number[][] {
  return Array.isArray(v) ? v.map(nums) : []
}

/** A list of records out of a tile's data. */
export function rows(v: unknown): Record<string, unknown>[] {
  return Array.isArray(v)
    ? v.filter((x): x is Record<string, unknown> => typeof x === 'object' && x !== null)
    : []
}

export function num(v: unknown): number | null {
  return typeof v === 'number' && Number.isFinite(v) ? v : null
}

export function str(v: unknown): string | null {
  return typeof v === 'string' ? v : null
}

/** Points of a sparkline in a `w` × `h` box (the line ends at the right edge, 12 §5). */
export function sparkPath(values: number[], w: number, h: number, area = false): string {
  if (values.length === 0) return ''
  const max = Math.max(1, ...values)
  const step = values.length > 1 ? w / (values.length - 1) : 0
  const pts = values.map((v, i) => `${(i * step).toFixed(1)},${(h - (v / max) * (h - 1) - 0.5).toFixed(1)}`)
  const line = `M${pts.join('L')}`
  return area ? `${line}L${w.toFixed(1)},${String(h)}L0,${String(h)}Z` : line
}

/** Arc of a donut from 12 o'clock, `share` 0–1, as an SVG path. */
export function donutPath(share: number, r: number, c: number): string {
  const s = Math.min(Math.max(share, 0), 0.9999)
  if (s <= 0) return ''
  const a = s * 2 * Math.PI
  const x = c + r * Math.sin(a)
  const y = c - r * Math.cos(a)
  return `M${String(c)},${String(c - r)}A${String(r)},${String(r)} 0 ${s > 0.5 ? '1' : '0'} 1 ${x.toFixed(2)},${y.toFixed(2)}`
}

/** The hover text of a tile (12 §2): where its number comes from and how it is made. */
export function hoverText(t: Tile): string {
  return `${t.estimate ? '≈ estimate · ' : ''}Source: ${t.source}\n${t.calc}`
}

/** Where a click on a tile goes (12 §2: "click opens the detail view"); null: no built view yet. */
export type Target = { page: 'settings' | 'files' | 'you' | 'review' | 'brain'; tab?: 'ledger' | 'sources' }
export function target(open: string): Target | null {
  if (open === 'files:ledger') return { page: 'files', tab: 'ledger' }
  if (open === 'files:sources') return { page: 'files', tab: 'sources' }
  if (open.startsWith('settings')) return { page: 'settings' }
  if (open === 'you') return { page: 'you' }
  if (open === 'review') return { page: 'review' }
  if (open === 'brain') return { page: 'brain' }
  return null
}

/** Grid order: the service's order; the grid packs densely (12 columns, no gaps, 12 §1). */
export function spanOf(size: Tile['size'], empty = false): { col: number; row: number } {
  if (size === '2x2') return { col: 2, row: empty ? 1 : 2 }
  if (size === '2x1') return { col: 2, row: 1 }
  return { col: 1, row: 1 }
}

/** A ticker line split at its first " · " into time and the rest (the time is drawn dimmer). */
export function tickerParts(text: string): [string, string] {
  const i = text.indexOf(' · ')
  return i < 0 ? ['', text] : [text.slice(0, i), text.slice(i + 3)]
}

/** Duration as "1 h 04 min" / "12 min" / "40 s". */
export function duration(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000))
  if (s < 60) return `${String(s)} s`
  const m = Math.floor(s / 60)
  if (m < 60) return `${String(m)} min`
  return `${String(Math.floor(m / 60))} h ${String(m % 60).padStart(2, '0')} min`
}

/** "72 ms" → ["72", " ms"], "$42.88" → ["$42.88", ""], "—" → ["", "—"]: the part that flaps and the rest. */
export function splitUnit(display: string): [string, string] {
  const m = /^([$]?[\d][\d,.]*)(.*)$/.exec(display)
  return m === null ? ['', display] : [m[1] ?? '', m[2] ?? '']
}

/** Plain-English titles of the tiles (D-062), for a service that does not send `title` yet. */
const TITLES: Record<string, string> = {
  TOKENS_TODAY: 'Tokens today',
  SPEND_MONTH: 'Spend this month',
  SPEND_BY_AGENT: 'Spend by agent',
  CONTEXT_SAVED: 'Context saved',
  MISTAKES_AVOIDED: 'Mistakes avoided',
  RECALL_LATENCY: 'Recall time',
  CACHE_HIT: 'Cache hits',
  INGEST_RATE: 'Entries per minute',
  ACTIVITY_HEATMAP: 'When you work',
  SESSIONS_LIVE: 'Live sessions',
  TOOLS_TOP: 'Top tools today',
  MODELS: 'Models',
  ENERGY_EST: 'Energy',
  WATER_EST: 'Water',
  CO2_EST: 'CO2',
  LEDGER: 'Ledger',
  MEMORY_GROWTH: 'Memory growth',
  BRAIN_HEALTH: 'Brain health',
  RANGE: 'Range',
  BRIDGES: 'Bridges',
  TRANSFERS: 'Transfers',
}

/** The title a person reads on a tile: never the developer key (critic round p5: "TOKENS_TODAY"). */
export function titleOf(t: Pick<Tile, 'id' | 'title'>): string {
  if (t.title !== undefined && t.title !== '' && t.title !== 'Tile') return t.title
  const known = TITLES[t.id]
  if (known !== undefined) return known
  const words = t.id.replace(/_/g, ' ').toLowerCase()
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/** A number as shown, split for counting: "$1,204.50 limit" → prefix "$", 1204.5, 2 decimals, grouped,
 *  rest " limit". Null when the text holds no number to count ("—", "OPEN"). */
export interface Countable {
  pre: string
  value: number
  decimals: number
  grouped: boolean
  post: string
}
export function countable(display: string): Countable | null {
  const m = /^([^\d-]*?)(-?\d[\d,]*(?:\.\d+)?)(.*)$/.exec(display)
  if (m === null) return null
  const raw = m[2] ?? ''
  const value = Number(raw.replace(/,/g, ''))
  if (!Number.isFinite(value)) return null
  const dot = raw.indexOf('.')
  return {
    pre: m[1] ?? '',
    value,
    decimals: dot < 0 ? 0 : raw.length - dot - 1,
    grouped: raw.includes(','),
    post: m[3] ?? '',
  }
}

/** `c` with its number replaced by `v` (same decimals and grouping): the frames of a count. */
export function countTo(c: Countable, v: number): string {
  const fixed = Math.abs(v).toFixed(c.decimals)
  const [int = '0', frac] = fixed.split('.')
  const body = c.grouped || Math.abs(c.value) >= 1000 ? int.replace(/\B(?=(\d{3})+(?!\d))/g, ',') : int
  const sign = v < 0 ? '-' : ''
  return `${c.pre}${sign}${body}${frac !== undefined ? `.${frac}` : ''}${c.post}`
}

// What the Collections views compute without the service (02 §4.5): board columns by a select field,
// the month of a calendar with its "No date" side list, the rows of a virtualised table, the colour
// of a type (a palette slot, so every theme draws it in its own colours) and the particle miniature
// of a Gallery tile.
import type { Field, Row } from '../superset/api'

export const VIEWS = ['table', 'board', 'calendar', 'gallery', 'list'] as const
export type View = (typeof VIEWS)[number]
export const VIEW_LABEL: Record<View, string> = {
  table: 'Table',
  board: 'Board',
  calendar: 'Calendar',
  gallery: 'Gallery',
  list: 'List',
}

/** Row height of Table and List (08 §3.12). */
export const ROW_H = 24

/** `palette:3` → `var(--data-3)`. */
export function colourVar(color: string): string {
  const n = /^palette:(\d{1,2})$/.exec(color)?.[1]
  return n === undefined ? 'var(--text-2)' : `var(--data-${n})`
}

/** The field a Board groups by: the chosen one, else the first select. */
export function boardField(fields: Field[], chosen: string | null): Field | null {
  const sel = fields.filter((f) => f.field_type === 'select')
  return sel.find((f) => f.key === chosen) ?? sel[0] ?? null
}

/** The field a Calendar places by: the chosen one, else the first date or datetime. */
export function calendarField(fields: Field[], chosen: string | null): Field | null {
  const d = fields.filter((f) => f.field_type === 'date' || f.field_type === 'datetime')
  return d.find((f) => f.key === chosen) ?? d[0] ?? null
}

/** Board columns: one per option (in the field's order), then `No value`. */
export function columns(rows: Row[], field: Field): { key: string; label: string; rows: Row[] }[] {
  const cols = field.choices.map((c) => ({ key: c, label: c, rows: [] as Row[] }))
  const none = { key: '', label: 'No value', rows: [] as Row[] }
  for (const r of rows) {
    const v = r.cells[field.key]?.value
    const col = typeof v === 'string' ? cols.find((c) => c.key === v) : undefined
    ;(col ?? none).rows.push(r)
  }
  return none.rows.length > 0 ? [...cols, none] : cols
}

/** The days of a month grid (Monday first), each with the rows dated that day, and the undated. */
export function month(
  rows: Row[],
  field: Field,
  year: number,
  m: number,
): { weeks: { day: string; inMonth: boolean; rows: Row[] }[][]; undated: Row[] } {
  const byDay = new Map<string, Row[]>()
  const undated: Row[] = []
  for (const r of rows) {
    const v = r.cells[field.key]?.value
    if (typeof v !== 'string' || v.length < 10) {
      undated.push(r)
      continue
    }
    const day = v.slice(0, 10)
    byDay.set(day, [...(byDay.get(day) ?? []), r])
  }
  const first = new Date(Date.UTC(year, m, 1))
  const lead = (first.getUTCDay() + 6) % 7
  const start = new Date(Date.UTC(year, m, 1 - lead))
  const weeks: { day: string; inMonth: boolean; rows: Row[] }[][] = []
  for (let w = 0; w < 6; w++) {
    const week: { day: string; inMonth: boolean; rows: Row[] }[] = []
    for (let d = 0; d < 7; d++) {
      const t = new Date(start.getTime() + (w * 7 + d) * 86_400_000)
      const day = t.toISOString().slice(0, 10)
      week.push({ day, inMonth: t.getUTCMonth() === m, rows: byDay.get(day) ?? [] })
    }
    weeks.push(week)
  }
  return { weeks, undated }
}

/** The rows a virtualised list draws: first index, count, and the padding above. */
export function windowOf(
  scrollTop: number,
  height: number,
  total: number,
  rowH = ROW_H,
  overscan = 8,
): {
  from: number
  to: number
  padTop: number
  padBottom: number
} {
  const from = Math.max(0, Math.floor(scrollTop / rowH) - overscan)
  const to = Math.min(total, Math.ceil((scrollTop + height) / rowH) + overscan)
  return { from, to, padTop: from * rowH, padBottom: Math.max(0, (total - to) * rowH) }
}

/** Counter text: `48.2k` above 9,999, the exact number in the tooltip (01 §4.10). */
export function short(n: number): string {
  if (n < 10_000) return n.toLocaleString('en')
  if (n < 1_000_000) return `${(n / 1000).toFixed(1)}k`
  return `${(n / 1_000_000).toFixed(1)}M`
}

/** A deterministic small dot pattern of an entity (the Gallery's particle miniature). */
export function miniature(id: string, n = 24): { x: number; y: number; r: number }[] {
  let h = 2166136261
  for (let i = 0; i < id.length; i++) {
    h ^= id.charCodeAt(i)
    h = Math.imul(h, 16777619)
  }
  const out: { x: number; y: number; r: number }[] = []
  for (let i = 0; i < n; i++) {
    h ^= h << 13
    h ^= h >>> 17
    h ^= h << 5
    const a = ((h >>> 0) % 6283) / 1000
    h ^= h << 13
    h ^= h >>> 17
    h ^= h << 5
    const d = Math.sqrt(((h >>> 0) % 1000) / 1000)
    out.push({
      x: 0.5 + Math.cos(a) * d * 0.42,
      y: 0.5 + Math.sin(a) * d * 0.42,
      r: 0.6 + ((h >>> 0) % 10) / 10,
    })
  }
  return out
}

/** A value typed into a cell, as the service takes it. */
export function parseInput(field: Field, text: string): unknown {
  const t = text.trim()
  if (t === '') return null
  switch (field.field_type) {
    case 'number':
      return Number(t.replace(/,/g, ''))
    case 'rating':
      return Number(t)
    case 'checkbox':
      return t === 'true' || t === 'yes' || t === '1'
    case 'multi_select':
      return t
        .split(',')
        .map((x) => x.trim())
        .filter((x) => x !== '')
    default:
      return t
  }
}

/** The latest month that holds a dated entry in `field` (the Calendar opens there). */
export function latestMonth(rows: Row[], field: Field): { y: number; m: number } | null {
  let best: string | null = null
  for (const r of rows) {
    const v = r.cells[field.key]?.display ?? ''
    if (/^\d{4}-\d{2}/.test(v) && (best === null || v > best)) best = v
  }
  return best === null ? null : { y: Number(best.slice(0, 4)), m: Number(best.slice(5, 7)) - 1 }
}

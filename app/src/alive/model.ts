// Phase 6 "alive" in the window: the morning brief (08 §5.2), looking back (§5.18), quick capture
// (§5.13), the write editor (§5.14) and the energy tiles of Pulse (12 §3). Shapes of the service's
// answers (zod) and the pure wording; the pages render what these return.
import { z } from 'zod'

const Lesson = z.object({
  id: z.string(),
  rule: z.string(),
  severity: z.string(),
  times_corrected: z.number().optional(),
  source_record: z.string().nullable().optional(),
})
const Violated = z.object({ id: z.string(), client: z.string(), at: z.number(), rule: z.string() })
const OnThisDay = z.object({
  years_ago: z.number(),
  record_id: z.string(),
  excerpt: z.string(),
  day: z.string(),
})
const Forgotten = z.object({
  direction_id: z.string(),
  statement: z.string(),
  first_raised: z.string(),
  days_quiet: z.number(),
})
const Thought = z.object({
  bridge_id: z.string(),
  idea: z.string(),
  a: z.string(),
  a_type: z.string(),
  c: z.string(),
  c_type: z.string(),
})
const Bench = z
  .object({
    value: z.number().nullable(),
    headline: z.string().nullable().optional(),
    n: z.number().nullable().optional(),
    ci95: z.array(z.number()).nullable().optional(),
    model: z.string().nullable().optional(),
    date: z.string().nullable().optional(),
  })
  .nullable()

export const Brief = z.object({
  day: z.string(),
  written_at: z.number(),
  mode: z.string(),
  seen_at: z.number().optional(),
  new_counts: z.object({
    records: z.number(),
    sources: z.number(),
    facts: z.number(),
    notes_updated: z.number(),
    /** older history an import brought in (not news of the day) */
    imported: z.number().default(0),
    imported_sources: z.number().default(0),
  }),
  new_lessons: z.array(Lesson),
  violated_lessons: z.array(Violated),
  open_conflicts: z.number(),
  inbox_open: z.number(),
  on_this_day: z.array(OnThisDay),
  forgotten_ideas: z.array(Forgotten),
  unconnected_thoughts: z.array(Thought),
  archived_lessons: z.array(z.object({ id: z.string(), rule: z.string() })),
  recall_stats: z.object({
    reads_today: z.number(),
    by_client: z.record(z.string(), z.number()),
    lessons_delivered: z.number(),
    mistakes_avoided_estimate: z.number(),
  }),
  mistakes_avoided_benchmark: Bench,
  sealed: z.object({ day: z.string(), status: z.string(), fingerprint: z.string().nullable() }).nullable(),
})
export type Brief = z.infer<typeof Brief>
export const TodayAnswer = z.object({ brief: Brief.nullable() })

/** The four numbers of 08 §5.2 in their order. */
export interface Kpi {
  value: string
  label: string
  title?: string
}

export function kpis(b: Brief): Kpi[] {
  const bench = b.mistakes_avoided_benchmark
  let mistakes: Kpi = {
    value: '–',
    label: 'mistakes avoided',
    title: 'Run the replay benchmark in Settings → Memory to measure this.',
  }
  if (bench !== null && bench.value !== null) {
    const ci = bench.ci95 ?? null
    const detail = [
      bench.n === null || bench.n === undefined ? null : `n = ${String(bench.n)}`,
      ci === null || ci.length < 2
        ? null
        : `95 % CI ${String(Math.round((ci[0] ?? 0) * 100))}–${String(Math.round((ci[1] ?? 0) * 100))} %`,
      bench.date ?? null,
      bench.model ?? null,
    ]
      .filter((x) => x !== null)
      .join(', ')
    mistakes =
      bench.headline === 'Too few mistakes to measure'
        ? { value: '–', label: 'mistakes avoided', title: 'Too few mistakes to measure' }
        : {
            value: `${String(Math.round(bench.value * 100))}%`,
            label: 'mistakes avoided',
            title: `(${detail})`,
          }
  }
  return [
    { value: String(b.recall_stats.reads_today), label: 'read by your AIs' },
    mistakes,
    { value: String(b.new_lessons.length), label: 'new lessons' },
    { value: String(b.open_conflicts), label: 'to decide' },
  ]
}

/** `9f3a…c21e` (08 §5.2). */
export function shortPrint(hex: string | null): string {
  if (hex === null || hex.length < 8) return ''
  return `${hex.slice(0, 4)}…${hex.slice(-4)}`
}

export function longDay(iso: string): string {
  const d = new Date(`${iso}T12:00:00Z`)
  if (Number.isNaN(d.getTime())) return iso
  return d.toLocaleDateString('en-GB', {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    year: 'numeric',
    timeZone: 'UTC',
  })
}

/** Is there anything at all to tell? (08 §5.2 empty state) */
export function quiet(b: Brief): boolean {
  return (
    b.new_counts.records === 0 &&
    b.new_lessons.length === 0 &&
    b.violated_lessons.length === 0 &&
    b.open_conflicts === 0 &&
    b.unconnected_thoughts.length === 0 &&
    b.forgotten_ideas.length === 0 &&
    b.on_this_day.length === 0
  )
}

export function newSince(b: Brief): string {
  const n = b.new_counts.records
  const s = b.new_counts.sources
  return `${n.toLocaleString('en-US')} ${n === 1 ? 'entry' : 'entries'} · ${String(s)} ${s === 1 ? 'source' : 'sources'}`
}

/** Older history an import brought in during the day: said apart, never as the day's news. */
export function importedLine(b: Brief): string | null {
  const n = b.new_counts.imported
  if (n === 0) return null
  const s = b.new_counts.imported_sources
  return `Plus ${n.toLocaleString('en-US')} older ${n === 1 ? 'entry' : 'entries'} brought in by an import (${String(s)} ${s === 1 ? 'source' : 'sources'})`
}

/** At most five rows per section, then "Show all" (08 §5.2). */
export function firstFive<T>(rows: T[], all: boolean): { shown: T[]; more: number } {
  if (all || rows.length <= 5) return { shown: rows, more: 0 }
  return { shown: rows.slice(0, 5), more: rows.length - 5 }
}

export function severityLine(l: { severity: string; times_corrected?: number | undefined }): string {
  const n = l.times_corrected ?? 1
  return `${l.severity} · corrected ${String(n)}×`
}

// ---------------------------------------------------------------- looking back

const Quote = z.object({ record_id: z.string(), text: z.string(), day: z.string() })
const Row = z.object({
  topic: z.string(),
  from: z.string(),
  to: z.string(),
  sentence: z.string(),
  quotes: z.array(Quote),
  size: z.number(),
})
export const Lookback = z.object({
  drifts: z.array(Row),
  breaks: z.array(Row),
  comebacks: z.array(Row),
  months: z.array(z.string()),
  too_early: z.boolean(),
})
export type Lookback = z.infer<typeof Lookback>
export type LookRow = z.infer<typeof Row>

export function period(r: LookRow): string {
  const m = (s: string): string => {
    const d = new Date(`${s}-15T12:00:00Z`)
    return Number.isNaN(d.getTime())
      ? s
      : d.toLocaleDateString('en-GB', { month: 'short', year: 'numeric', timeZone: 'UTC' })
  }
  return r.from === r.to ? m(r.from) : `${m(r.from)} – ${m(r.to)}`
}

export function emptyLookback(l: Lookback): boolean {
  return l.drifts.length === 0 && l.breaks.length === 0 && l.comebacks.length === 0
}

// ---------------------------------------------------------------- quick capture

export type Intent = 'entry' | 'daily' | 'new_note'

/** The prefixes of 08 §5.13, as the service reads them (`alive::capture::parse`). */
export function intent(line: string): Intent {
  const t = line.trim().toLowerCase()
  if (t === 'new note' || t.startsWith('new note ')) return 'new_note'
  if (t === 'note' || t.startsWith('note ')) return 'daily'
  return 'entry'
}

export function hint(line: string): string {
  switch (intent(line)) {
    case 'daily':
      return "Adds to today's daily note"
    case 'new_note':
      return 'Starts a new note'
    default:
      return 'Saved as an entry and sorted'
  }
}

export const Captured = z.object({
  kind: z.string(),
  record_id: z.string().nullable(),
  ledger_seq: z.number().nullable(),
  note_id: z.string().nullable(),
  file: z.string().nullable(),
  confirmation: z.string(),
})

// ---------------------------------------------------------------- write editor

export const Note = z.object({
  id: z.string(),
  title: z.string(),
  body: z.string(),
  version: z.number(),
  folder: z.string().nullable(),
  updated_at: z.number(),
  human: z.boolean(),
  changed_outside: z.string().nullable().optional(),
})
export type Note = z.infer<typeof Note>
export const Saved = z.object({
  result: z.string(),
  version: z.number(),
  ledger_seq: z.number().optional(),
  file: z.string().nullable().optional(),
})
export const Suggest = z.object({
  notes: z
    .array(
      z.object({
        id: z.string(),
        title: z.string(),
        origin: z.string(),
        created_by: z.string().optional(),
        updated_at: z.number().optional(),
      }),
    )
    .optional(),
  tags: z.array(z.string()).optional(),
})
export const Versions = z.object({
  versions: z.array(
    z.object({
      version: z.number(),
      title: z.string(),
      author: z.string(),
      via: z.string(),
      added: z.number(),
      removed: z.number(),
      ledger_seq: z.number().nullable(),
      at: z.number(),
    }),
  ),
})

/** The `[[` the caret stands in, with what was typed after it (`null`: not inside a link). */
export function openLink(text: string, caret: number): { start: number; typed: string } | null {
  const before = text.slice(0, caret)
  const i = before.lastIndexOf('[[')
  if (i < 0) return null
  const typed = before.slice(i + 2)
  if (typed.includes(']]') || typed.includes('\n')) return null
  return { start: i, typed }
}

/** Put `[[Title]]` in place of the open link. Returns the new text and caret. */
export function closeLink(
  text: string,
  caret: number,
  title: string,
): { text: string; caret: number } | null {
  const o = openLink(text, caret)
  if (o === null) return null
  const link = `[[${title}]]`
  const rest = text.slice(caret).replace(/^[^\]\n]*\]\]/, '')
  return { text: text.slice(0, o.start) + link + rest, caret: o.start + link.length }
}

/** The status of the editor bar (08 §5.14). */
export function saveStatus(s: 'idle' | 'saving' | 'saved' | 'error', at: number | null, reason = ''): string {
  if (s === 'saving') return 'Saving…'
  if (s === 'error') return `Not saved · ${reason}`
  if (s === 'saved' && at !== null) {
    const d = new Date(at)
    return `Saved · ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
  }
  return ''
}

// ---------------------------------------------------------------- energy tiles (12 §3)

const Tile = z.object({
  tile: z.string(),
  status: z.string(),
  label: z.string(),
  value: z.number().nullable(),
  unit: z.string(),
  compare: z.string().nullable().optional(),
  covered: z.number(),
  uncovered: z.number(),
  /** why there is no number, when the reason is not just "no source" (b5: "factors not checked yet") */
  reason: z.string().nullable().optional(),
})
const Period = z.object({ energy: Tile, water: Tile, co2: Tile })
export const Energy = z.object({
  today: Period,
  month: Period,
  formula: z.string(),
  factors: z.array(
    z.object({
      class: z.string(),
      basis: z.string().nullable(),
      wh: z.object({
        value: z.number().nullable(),
        source: z.string().nullable(),
        date: z.string().nullable(),
      }),
      ml: z.object({
        value: z.number().nullable(),
        source: z.string().nullable(),
        date: z.string().nullable(),
      }),
      g_co2: z.object({
        value: z.number().nullable(),
        source: z.string().nullable(),
        date: z.string().nullable(),
      }),
    }),
  ),
})
export type Energy = z.infer<typeof Energy>
export type Tile = z.infer<typeof Tile>

/** A tile's big number: never a number without a source (12 test 6). */
export function tileValue(t: Tile): string {
  if (t.status !== 'estimate' || t.value === null)
    return t.reason === undefined || t.reason === null
      ? 'no reliable estimate'
      : `no reliable estimate · ${t.reason}`
  const v = t.value
  if (t.unit === 'ml' && v >= 1000) return `${(v / 1000).toFixed(2)} l`
  const digits = v < 1 ? 3 : v < 100 ? 2 : 0
  return `${v.toFixed(digits)} ${t.unit}`
}

/** VoiceOver: title + value + "estimate" (12 test 20). */
export function tileSpeech(t: Tile): string {
  return t.status === 'estimate' ? `${t.tile}, ${tileValue(t)}, estimate` : `${t.tile}, ${tileValue(t)}`
}

export function coverage(t: Tile): string {
  if (t.uncovered === 0) return ''
  return `${String(t.uncovered)} ${t.uncovered === 1 ? 'request' : 'requests'} without a sourced factor not counted`
}

const ORIGIN: Record<string, string> = {
  human: 'Your note',
  daily: 'Daily note',
  generated: 'Written by CORTEX',
  imported: 'Imported note',
  agent_memory: "An AI's memory",
}

/** The meta of a link suggestion: what the note is and when it last changed ("Your note · 3 Dec"). */
export function noteMeta(n: { origin: string; updated_at?: number | undefined }): string {
  const what = ORIGIN[n.origin] ?? 'Note'
  if (n.updated_at === undefined) return what
  const d = new Date(n.updated_at).toLocaleDateString('en-GB', {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  })
  return `${what} · ${d}`
}

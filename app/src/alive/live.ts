// Phase-6 windows of rework L (D-087): the Range numbers (19 §3), an entry's witnesses and its seal
// strokes (17 B3), the activity sources of the Bring-in hub with IMAP (17 A) and the Day view. Shapes
// of the service's answers (zod), the pure wording, and the stores.
import { z } from 'zod'
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { getJson, sendJson } from '../lib/api'
import { why } from './store'

// ---------------------------------------------------------------- Range numbers

export const RangeMetrics = z.object({
  range: z.object({
    active_30d: z.number(),
    entropy_30d: z.number(),
    active_12m: z.number(),
    entropy_12m: z.number(),
    line: z.string(),
  }),
  bridges: z.object({
    new_this_month: z.number(),
    strongest: z
      .object({
        id: z.string(),
        object: z.object({ type: z.string(), id: z.string() }),
        fields: z.array(z.string()),
        strength: z.number(),
      })
      .nullable(),
    line: z.string(),
  }),
  transfers: z.object({ count: z.number(), mean_gap_days: z.number().nullable(), line: z.string() }),
  classified: z.boolean(),
})
export type RangeMetrics = z.infer<typeof RangeMetrics>

export interface RangeCell {
  label: 'RANGE' | 'BRIDGES' | 'TRANSFERS'
  value: string
  line: string
}

/** The three numbers, as numbers and plain lines — no "good" or "bad" (19 §3). */
export function rangeCells(m: RangeMetrics): RangeCell[] {
  const gap = m.transfers.mean_gap_days
  const strongest = m.bridges.strongest
  return [
    {
      label: 'RANGE',
      value: String(m.range.active_30d),
      line: `fields in 30 days · ${String(m.range.active_12m)} in 12 months · spread ${m.range.entropy_30d.toFixed(2)}`,
    },
    {
      label: 'BRIDGES',
      value: m.bridges.new_this_month.toLocaleString('en-US'),
      line:
        strongest === null
          ? 'new this month'
          : `new this month · strongest: ${strongest.fields.slice(0, 2).join(' + ')}`,
    },
    {
      label: 'TRANSFERS',
      value: m.transfers.count.toLocaleString('en-US'),
      line:
        gap === null
          ? 'carried across fields'
          : `carried across fields · ${String(Math.round(gap))} days apart on average`,
    },
  ]
}

interface RangeState {
  data: RangeMetrics | null
  error: string | null
  load: () => Promise<void>
}

export const useRangeNumbers = create<RangeState>((set) => ({
  data: null,
  error: null,
  load: async () => {
    await whenRecordOpen()
    try {
      set({ data: await getJson(RangeMetrics, '/api/p6b/range'), error: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
}))

// ---------------------------------------------------------------- witnesses

export const Witness = z.object({
  kind: z.string(),
  evidence: z.string().nullable().optional(),
  valid: z.boolean().nullable(),
  verified_at: z.number().nullable().optional(),
  details: z.record(z.string(), z.unknown()).nullable().optional(),
  service: z.string().nullable().optional(),
})
export const Witnesses = z.object({ seq: z.number(), score: z.number(), witnesses: z.array(Witness) })
export type Witnesses = z.infer<typeof Witnesses>

const KIND: Record<string, string> = {
  public_timestamp: 'Public time stamp',
  dkim: 'Mail signature (DKIM)',
  git_signature: 'Signed commit',
  push_time: 'Push time',
  provider_export: 'Provider export',
  second_device: 'Second device',
  person_signature: 'Co-signature',
  publication: 'Publication',
  calendar: 'Calendar entry',
}

/** One witness in plain words: what it is, whether it holds, and its evidence in short. */
export function witnessLine(w: z.infer<typeof Witness>): { what: string; state: string; detail: string } {
  const what = KIND[w.kind] ?? w.kind.replace(/_/g, ' ')
  const state = w.valid === true ? 'checked' : w.valid === false ? 'does not match' : 'not checked yet'
  const d = w.details ?? {}
  const str = (k: string): string | null => {
    const v = d[k]
    return typeof v === 'string' ? v : null
  }
  const detail =
    w.kind === 'dkim'
      ? `${str('domain') ?? ''}${str('selector') === null ? '' : ` · key ${str('selector') ?? ''}`}`
      : w.kind === 'person_signature'
        ? `${str('person') ?? 'a person'} · Ed25519 key`
        : w.kind === 'public_timestamp'
          ? (w.service ?? w.evidence ?? '')
          : (w.evidence ?? '').slice(0, 48)
  return { what, state, detail }
}

/** Why the strength is what it is (17 B3): 0 local, 1 sealed, 2 stamped, 3–5 with witnesses. */
export function scoreLine(w: Witnesses): string {
  const valid = w.witnesses.filter((x) => x.valid === true && x.kind !== 'public_timestamp').length
  const base =
    w.score === 0
      ? "Only on this Mac so far: the entry's day is not sealed yet. It seals at midnight."
      : w.score === 1
        ? 'Sealed on this Mac. Public time stamps are off, so witnesses do not count yet.'
        : w.score === 2
          ? 'Sealed and publicly stamped.'
          : `Sealed, publicly stamped and confirmed by ${String(valid)} independent ${valid === 1 ? 'witness' : 'witnesses'}.`
  if (w.score < 2 && valid > 0)
    return `${base} ${String(valid)} ${valid === 1 ? 'witness waits' : 'witnesses wait'} for that.`
  return base
}

interface WitnessState {
  bySeq: Record<number, Witnesses | undefined>
  load: (seq: number) => Promise<void>
}

export const useWitnesses = create<WitnessState>((set) => ({
  bySeq: {},
  load: async (seq) => {
    await whenRecordOpen()
    try {
      const w = await getJson(Witnesses, `/api/p6b/witness/${String(seq)}`)
      set((st) => ({ bySeq: { ...st.bySeq, [seq]: w } }))
    } catch {
      // no witness data: the section says nothing rather than a wrong number
    }
  },
}))

// ---------------------------------------------------------------- activity sources

export const ActivitySource = z.object({
  source: z.string(),
  enabled: z.boolean(),
  keep_raw: z.boolean(),
  retention_days: z.number().nullable(),
  paused_since: z.number().nullable(),
  records: z.number(),
  last_read_at: z.number().nullable(),
  available: z.boolean(),
})
export type ActivitySource = z.infer<typeof ActivitySource>
const Sources = z.object({ sources: z.array(ActivitySource) })
export const ImapAccount = z.object({
  account: z.object({ host: z.string(), port: z.number(), user: z.string(), mailbox: z.string() }).nullable(),
  last_uid: z.number().nullable(),
  read_only: z.boolean(),
})

export const SOURCE_NAMES: Record<string, { name: string; how: string; later?: string }> = {
  git: { name: 'Git', how: 'Your own commits in the folders you choose: message, time, files, signature.' },
  email: {
    name: 'E-mail',
    how: 'Apple Mail files, mbox exports or IMAP (read only). Sent mail is yours in full; received mail keeps subject, sender and time.',
  },
  calendar: {
    name: 'Calendar',
    how: 'Events from macOS Calendar.',
    later: 'Phase 7: it needs your permission and the signed app.',
  },
  doc_versions: {
    name: 'Document versions',
    how: 'Every saved version of files in chosen folders.',
    later: 'Later phase',
  },
  shell: { name: 'Shell history', how: 'Your own terminal commands, without secrets.', later: 'Later phase' },
  browser: {
    name: 'Browser',
    how: 'Pages you visited, only with your explicit permission.',
    later: 'Later phase',
  },
  media: {
    name: 'Design & media',
    how: 'Exports and photo metadata from chosen folders.',
    later: 'Later phase',
  },
}

/** Order of the hub: built ones first. */
export function sourceOrder(list: ActivitySource[]): ActivitySource[] {
  const rank = ['git', 'email', 'calendar', 'doc_versions', 'shell', 'browser', 'media']
  return [...list].sort((a, b) => rank.indexOf(a.source) - rank.indexOf(b.source))
}

interface ActivityState {
  sources: ActivitySource[]
  imap: z.infer<typeof ImapAccount> | null
  busy: string | null
  error: string | null
  note: string | null
  load: () => Promise<void>
  set: (kind: string, on: boolean) => Promise<void>
  setImap: (a: { host: string; user: string; mailbox: string; password: string }) => Promise<void>
  readImap: () => Promise<void>
}

export const useSources = create<ActivityState>((set, get) => ({
  sources: [],
  imap: null,
  busy: null,
  error: null,
  note: null,
  load: async () => {
    await whenRecordOpen()
    try {
      const [s, i] = await Promise.all([
        getJson(Sources, '/api/p6b/activity'),
        getJson(ImapAccount, '/api/p6l/activity/imap').catch(() => null),
      ])
      set({ sources: s.sources, imap: i, error: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  set: async (kind, on) => {
    set({ busy: kind, error: null, note: null })
    try {
      await sendJson(z.unknown(), `/api/p6b/activity/${encodeURIComponent(kind)}`, { enabled: on }, 'PUT')
      set({
        note: on ? 'Switched on. The ledger has an entry for it.' : 'Paused. The ledger keeps a dated gap.',
      })
      await get().load()
    } catch (e) {
      set({ error: why(e) })
    } finally {
      set({ busy: null })
    }
  },
  setImap: async (a) => {
    set({ busy: 'imap', error: null, note: null })
    try {
      await sendJson(z.unknown(), '/api/p6l/activity/imap', a, 'PUT')
      set({ note: 'IMAP account saved. The password is in your keychain, not in the record.' })
      await get().load()
    } catch (e) {
      set({ error: why(e) })
    } finally {
      set({ busy: null })
    }
  },
  readImap: async () => {
    set({ busy: 'imap', error: null, note: null })
    try {
      const r = await sendJson(
        z.object({ mail: z.object({ messages: z.number(), new: z.number() }), left: z.number() }),
        '/api/p6l/activity/imap/import',
        {},
      )
      set({
        note: `Read ${String(r.mail.messages)} mails, ${String(r.mail.new)} new${r.left > 0 ? ` · ${String(r.left)} left for the next run` : ''}.`,
      })
      await get().load()
    } catch (e) {
      set({ error: why(e) })
    } finally {
      set({ busy: null })
    }
  },
}))

// ---------------------------------------------------------------- Day view

const DayItem = z.object({
  id: z.string(),
  ref: z.number().optional(),
  at: z.number(),
  until: z.number().optional(),
  speaker: z.string().optional(),
  author: z.string().optional(),
  line: z.string().nullable(),
  source: z.string().optional(),
  conversation: z.string().nullable().optional(),
})
export const Day = z.object({
  day: z.string(),
  tracks: z.array(z.object({ track: z.string(), items: z.array(DayItem) })),
  counts: z.record(z.string(), z.number()),
  first_at: z.number().nullable(),
  last_at: z.number().nullable(),
})
export type Day = z.infer<typeof Day>
export type DayItem = z.infer<typeof DayItem>

export const TRACK_NAMES: Record<string, string> = {
  chats: 'Chats',
  mail: 'Mail',
  commits: 'Commits',
  documents: 'Notes & captures',
  messages: 'Messages',
  calendar: 'Calendar',
}

/** Local `YYYY-MM-DD` of a time. */
export function isoDay(ms: number): string {
  const d = new Date(ms)
  const p = (n: number): string => String(n).padStart(2, '0')
  return `${String(d.getFullYear())}-${p(d.getMonth() + 1)}-${p(d.getDate())}`
}

/** The hours the time line shows: whole hours around the day's first and last trace (at least 8). */
export function hourSpan(d: Day): [number, number] {
  if (d.first_at === null || d.last_at === null) return [8, 18]
  const a = new Date(d.first_at).getHours()
  const b = new Date(d.last_at).getHours() + 1
  let lo = Math.max(0, a - 1)
  let hi = Math.min(24, b + 1)
  while (hi - lo < 8) {
    if (lo > 0) lo--
    if (hi - lo < 8 && hi < 24) hi++
  }
  return [lo, hi]
}

interface DayState {
  day: string
  data: Day | null
  error: string | null
  load: (day?: string) => Promise<void>
}

export const useDay = create<DayState>((set, get) => ({
  day: isoDay(Date.now()),
  data: null,
  error: null,
  load: async (day) => {
    const d = day ?? get().day
    set({ day: d })
    await whenRecordOpen()
    try {
      set({ data: await getJson(Day, `/api/p6b/day/${d}`), error: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
}))

/** A label line for each mark so that no two labels overlap: the lowest free of four lines (a label
 *  takes about a quarter of the lane). */
export function levels(xs: number[], width = 34): number[] {
  const end = [-Infinity, -Infinity, -Infinity, -Infinity]
  return xs.map((x) => {
    // a label near the right edge reads to the left of its mark (`markLeft`)
    const [a, b] = x > 72 ? [x - width, x] : [x, x + width]
    const i = end.findIndex((e) => e <= a)
    const lv = i < 0 ? end.indexOf(Math.min(...end)) : i
    end[lv] = b
    return lv
  })
}

// Lessons (08 §5.4, 05 §8–§9): the shapes the service answers with and what a card, a table row
// and the detail say. Pure functions; the service decides everything that is stored.
import { z } from 'zod'
import { day } from '../lib/format'

const Named = z.object({ id: z.string(), name: z.string() })
export type Named = z.infer<typeof Named>

export const Severity = z.enum(['low', 'med', 'high', 'critical'])
export type Severity = z.infer<typeof Severity>

export const Lesson = z.object({
  id: z.string(),
  title: z.string(),
  rule: z.string(),
  kind: z.string(),
  severity: Severity,
  confidence: z.number(),
  status: z.enum(['active', 'archived']),
  scope: z.enum(['global', 'space', 'project']),
  space: Named.nullable(),
  project: Named.nullable(),
  times_corrected: z.number(),
  times_triggered: z.number(),
  times_violated: z.number(),
  last_corrected_at: z.number().nullable(),
  last_triggered_at: z.number().nullable(),
  last_seen_at: z.number(),
  created_at: z.number(),
  created_by: z.string(),
  reviewed: z.boolean(),
  merged_into: z.string().nullable(),
  sources: z.number(),
  clients: z.array(z.string()),
  marks: z.object({
    created: z.boolean(),
    confirmed: z.boolean(),
    edited: z.boolean(),
    archived: z.boolean(),
    fields: z.array(z.string()),
  }),
})
export type Lesson = z.infer<typeof Lesson>

export const Evidence = z.object({
  record_id: z.string(),
  short: z.string(),
  role: z.string(),
  mine: z.boolean(),
  speaker: z.string(),
  quote: z.string().nullable(),
  at: z.number(),
  verified: z.boolean(),
  conversation: z.string().nullable(),
  source: z.string(),
})
export type Evidence = z.infer<typeof Evidence>

export const LessonEvent = z.object({
  event: z.string(),
  at: z.number(),
  record_id: z.string().nullable(),
  client: z.string().nullable(),
})
export type LessonEvent = z.infer<typeof LessonEvent>

export const LessonDetail = Lesson.extend({
  mistake: z.string(),
  correction: z.string(),
  applies_when: z.string(),
  never_when: z.string(),
  evidence: z.array(Evidence),
  history: z.array(LessonEvent),
  inbox: z.array(z.string()),
})
export type LessonDetail = z.infer<typeof LessonDetail>

export const LessonList = z.object({
  total: z.number(),
  counts: z.object({
    all: z.number(),
    active: z.number(),
    archived: z.number(),
    new: z.number(),
    violated_7d: z.number(),
  }),
  lessons: z.array(Lesson),
  spaces: z.array(Named),
  projects: z.array(Named),
})
export type LessonList = z.infer<typeof LessonList>

export type StatusFilter = 'all' | 'active' | 'archived'
export type SortKey = 'last' | 'severity' | 'confidence' | 'corrected' | 'triggered' | 'violated' | 'rule'

export interface Filter {
  status: StatusFilter
  severity: Severity | 'all'
  /** `all`, `global`, or the id of a project (`prj_…`) or space (`spc_…`). */
  scope: string
  q: string
  /** "Violated in the last 7 days" (08 §5.4). */
  violated: boolean
  sort: SortKey
}

export const START: Filter = {
  status: 'active',
  severity: 'all',
  scope: 'all',
  q: '',
  violated: false,
  sort: 'last',
}

/** The query of `GET /api/lessons` for a filter. */
export function listQuery(f: Filter): string {
  const p = new URLSearchParams({ status: f.status, sort: f.sort })
  if (f.severity !== 'all') p.set('severity', f.severity)
  if (f.scope === 'global') p.set('scope', 'global')
  else if (f.scope.startsWith('prj_')) p.set('project', f.scope)
  else if (f.scope.startsWith('spc_')) p.set('space', f.scope)
  if (f.q.trim() !== '') p.set('q', f.q.trim())
  if (f.violated) p.set('violated_days', '7')
  return p.toString()
}

/** Does a filter differ from the page as it opens (sort aside)? */
export function isFiltered(f: Filter): boolean {
  return f.severity !== 'all' || f.scope !== 'all' || f.q.trim() !== '' || f.violated
}

const SEVERITY: Record<Severity, string> = { low: 'LOW', med: 'MED', high: 'HIGH', critical: 'CRITICAL' }

/** The badge word (08 §5.4). */
export function severityWord(s: Severity): string {
  return SEVERITY[s]
}

/** `41× · 2×` with its tooltip "Used 41 times · broken 2 times". */
export function usage(l: Pick<Lesson, 'times_triggered' | 'times_violated'>): {
  text: string
  title: string
} {
  const times = (n: number): string => (n === 1 ? '1 time' : `${String(n)} times`)
  return {
    text: `${String(l.times_triggered)}× · ${String(l.times_violated)}×`,
    title: `Used ${times(l.times_triggered)} · broken ${times(l.times_violated)}`,
  }
}

/** `corrected 3× · last 28 Nov 2026`; for a rule to keep doing: `praised`. */
export function correctedLine(
  l: Pick<Lesson, 'kind' | 'times_corrected' | 'last_corrected_at' | 'created_at'>,
): string {
  const verb = l.kind === 'keep_doing' ? 'praised' : 'corrected'
  return `${verb} ${String(l.times_corrected)}× · last ${day(l.last_corrected_at ?? l.created_at)}`
}

/** `Claude Code · 3 sources`. */
export function sourceLine(l: Pick<Lesson, 'clients' | 'sources'>): string {
  const n = `${String(l.sources)} ${l.sources === 1 ? 'source' : 'sources'}`
  return l.clients.length === 0 ? n : `${l.clients.join(', ')} · ${n}`
}

/** Confidence as the list shows it: `40%`, and `confirmed` once the person stands behind it. */
export function confidenceWord(l: Pick<Lesson, 'confidence' | 'marks'>): string {
  if (l.marks.confirmed || l.marks.created) return 'confirmed'
  return `${String(Math.round(l.confidence * 100))}%`
}

/** Where a rule holds: `Everywhere`, the project or the space. */
export function scopeWord(l: Pick<Lesson, 'scope' | 'space' | 'project'>): string {
  if (l.scope === 'project' && l.project !== null) return l.project.name
  if (l.scope === 'space' && l.space !== null) return l.space.name
  return 'Everywhere'
}

/** The value of the scope menu for a lesson (see `Filter.scope`). */
export function scopeValue(l: Pick<Lesson, 'scope' | 'space' | 'project'>): string {
  if (l.scope === 'project' && l.project !== null) return l.project.id
  if (l.scope === 'space' && l.space !== null) return l.space.id
  return 'global'
}

/** The body of `PATCH /api/lessons/{id}` for a value of the scope menu. */
export function scopeEdit(value: string): { scope: string; space_id?: string; project_id?: string } {
  if (value.startsWith('prj_')) return { scope: 'project', project_id: value }
  if (value.startsWith('spc_')) return { scope: 'space', space_id: value }
  return { scope: 'global' }
}

const ROLES: Record<string, string> = {
  correction: 'What you said',
  confirmation: 'What you said',
  original_instruction: 'What you had asked for',
  mistake: 'What the AI did',
}

/** The heading of one piece of evidence. */
export function roleWord(e: Pick<Evidence, 'role' | 'mine'>): string {
  return ROLES[e.role] ?? (e.mine ? 'What you said' : 'What the AI did')
}

const EVENTS: Record<string, string> = {
  created: 'Learned',
  corrected_again: 'Corrected again',
  triggered: 'Handed to an AI',
  violated: 'Broken by an AI',
  confirmed: 'Confirmed by you',
  merged: 'Merged with another rule',
  edited: 'Edited by you',
  archived: 'Archived',
  restored: 'Restored',
}

/** One line of the history in words. */
export function eventWord(e: Pick<LessonEvent, 'event' | 'client'>): string {
  const w = EVENTS[e.event] ?? e.event.replace(/_/g, ' ')
  if ((e.event === 'archived' || e.event === 'restored') && e.client === 'app') return `${w} by you`
  return w
}

/** What the page says when the list is empty (08 §5.4). */
export function emptyText(f: Filter, counts: LessonList['counts'] | null): string {
  if (counts === null || counts.all === 0) return 'No lessons yet. They appear when you correct an AI.'
  if (f.violated && !isFiltered({ ...f, violated: false })) return 'No lesson was broken in the last 7 days.'
  if (isFiltered(f)) return 'No lesson matches these filters.'
  return f.status === 'archived'
    ? 'Nothing is archived.'
    : 'No active lessons. Archived ones are under Archived.'
}

/** Only what changed, as the body of the edit; `null` when nothing did. */
export function changes(
  d: Pick<LessonDetail, 'rule' | 'title' | 'never_when' | 'severity' | 'scope' | 'space' | 'project'>,
  draft: { rule: string; title: string; never_when: string; severity: Severity; scope: string },
): Record<string, string> | null {
  const out: Record<string, string> = {}
  if (draft.rule.trim() !== d.rule) out['rule'] = draft.rule.trim()
  if (draft.title.trim() !== d.title) out['title'] = draft.title.trim()
  if (draft.never_when.trim() !== d.never_when) out['never_when'] = draft.never_when.trim()
  if (draft.severity !== d.severity) out['severity'] = draft.severity
  if (draft.scope !== scopeValue(d)) Object.assign(out, scopeEdit(draft.scope))
  return Object.keys(out).length === 0 ? null : out
}

/** Why a draft cannot be saved, or `null` (the limits of 05 §8.8). */
export function draftError(draft: { rule: string; title: string; never_when: string }): string | null {
  if (draft.rule.trim() === '') return 'A lesson needs a rule.'
  if (draft.rule.trim().length > 160) return 'The rule has at most 160 characters.'
  if (draft.title.trim() === '') return 'A lesson needs a title.'
  if (draft.title.trim().length > 80) return 'The title has at most 80 characters.'
  if (draft.never_when.trim().length > 240) return '“Never when” has at most 240 characters.'
  return null
}

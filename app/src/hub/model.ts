// Bring-in hub (04 §13, 08 §5.33): what a source row says and offers. Pure functions over the
// source object of docs/api/hub.md; the service decides which actions a state allows.
import { z } from 'zod'
import { sentenceCount } from '../lib/format'

export const Source = z.object({
  id: z.string(),
  kind: z.string(),
  label: z.string(),
  group: z.string(),
  path: z.string().nullable(),
  status: z.string(),
  actions: z.array(z.string()),
  live_capable: z.boolean(),
  watch: z.boolean(),
  whose_words: z.string(),
  asks_whose: z.boolean(),
  estimate: z.object({ label: z.string() }).nullable(),
  records: z.number(),
  later_until: z.number().nullable(),
  error_code: z.string().nullable(),
  error: z.string().nullable(),
  job: z
    .object({ id: z.string(), type: z.string(), status: z.string(), progress: z.number().nullable() })
    .nullable(),
  last_import_at: z.number().nullable(),
})
export type Source = z.infer<typeof Source>

export const Live = z.object({
  on: z.boolean(),
  recording: z.boolean(),
  paused_by: z.string().nullable(),
})
export type Live = z.infer<typeof Live>

export const Sources = z.object({
  sources: z.array(Source),
  record_live: Live,
  places: z.object({ known: z.boolean(), invented: z.boolean() }),
})
export type Sources = z.infer<typeof Sources>

export const Service = z.object({
  service: z.string(),
  label: z.string(),
  url: z.string(),
  steps: z.array(z.string()),
  typical_wait: z.string(),
  file: z.string(),
})
export type Service = z.infer<typeof Service>

export const ExportRequest = z.object({
  id: z.string(),
  service: z.string(),
  requested_at: z.number(),
  expires_at: z.number(),
  status: z.string(),
})
export type ExportRequest = z.infer<typeof ExportRequest>

/** Groups of 04 §13.1 in the order of the page. */
export const GROUPS: readonly (readonly [string, string])[] = [
  ['ai_agents', 'AI agents'],
  ['notes', 'Notes & vaults'],
  ['exports', 'Exports'],
  // the comparison tools (02 §1): read-later and task apps have their own heading (critic 8A X2)
  ['reading', 'Reading & highlights'],
  ['tasks', 'Tasks'],
  ['files', 'Voice & files'],
]

const ACTIONS: Record<string, string> = {
  'bring-in': 'Bring it in',
  'keep-out': 'Keep it out',
  later: 'Later',
  pause: 'Pause',
  resume: 'Resume',
  cancel: 'Cancel',
  'stop-watching': 'Stop watching',
  watch: 'Watch',
  'import-again': 'Import again',
  remove: 'Remove',
}

/** Button text of an action in a state (08 §3.1: verbs in sentence case). */
export function actionLabel(action: string, status: string): string {
  if (action === 'bring-in' && status === 'kept_out') return 'Bring it in after all'
  if (action === 'import-again' && (status === 'partial' || status === 'error')) return 'Try again'
  if (action === 'remove' && status === 'request_expired') return 'Dismiss'
  return ACTIONS[action] ?? action
}

/** Actions the row shows as buttons; `whose` and `locate` have their own controls. */
export function buttons(src: Source): string[] {
  return src.actions.filter((a) => a !== 'whose' && a !== 'locate')
}

export type Tone = 'plain' | 'live' | 'quiet' | 'danger'

/** The state as a word in capitals (08 §5.39: `LIVE`, `IDLE`, `ERROR`) with its tone. */
export function statusWord(src: Source): { word: string; tone: Tone } {
  switch (src.status) {
    case 'discovered':
      return { word: 'FOUND', tone: 'plain' }
    case 'awaiting_authorship':
      return { word: 'WHOSE WORDS?', tone: 'plain' }
    case 'later':
      return { word: 'LATER', tone: 'quiet' }
    case 'kept_out':
      return { word: 'KEPT OUT', tone: 'quiet' }
    case 'queued':
      return { word: 'WAITING', tone: 'plain' }
    case 'importing': {
      const p = src.job?.progress
      return {
        word: p === null || p === undefined ? 'IMPORTING' : `IMPORTING ${String(Math.round(p * 100))}%`,
        tone: 'plain',
      }
    }
    case 'paused':
      return { word: 'PAUSED', tone: 'quiet' }
    case 'watching':
      return { word: 'LIVE', tone: 'live' }
    case 'up_to_date':
      return { word: 'IDLE', tone: 'quiet' }
    case 'partial':
      return { word: 'PARTIAL', tone: 'danger' }
    case 'error':
      return { word: 'ERROR', tone: 'danger' }
    case 'not_readable':
      return { word: 'NOT READABLE', tone: 'danger' }
    case 'missing':
      return { word: 'MISSING', tone: 'danger' }
    case 'export_requested':
      return { word: 'WAITING FOR FILE', tone: 'plain' }
    case 'request_expired':
      return { word: 'EXPIRED', tone: 'quiet' }
    default:
      return { word: src.status.replace(/_/g, ' ').toUpperCase(), tone: 'quiet' }
  }
}

/** How much a source holds: the estimate while nothing is in, the count in the record afterwards. */
export function amount(src: Source): string {
  if (src.records > 0) return `${sentenceCount(src.records)} ${src.records === 1 ? 'entry' : 'entries'}`
  return src.estimate?.label ?? ''
}

/** A path for a row: the home folder as `~`, the middle cut when it is long. */
export function shortPath(path: string | null, max = 64): string {
  if (path === null || path === '') return ''
  let p = path.replace(/^\/Users\/[^/]+(?=\/|$)/, '~')
  if (p.length > max) {
    const head = Math.ceil((max - 1) / 2)
    p = `${p.slice(0, head)}…${p.slice(p.length - (max - 1 - head))}`
  }
  return p
}

const ORDER = [
  'awaiting_authorship',
  'discovered',
  'importing',
  'queued',
  'paused',
  'error',
  'partial',
  'missing',
]

/** Rows of one group: what waits for the person first, then by name; removed rows never show. */
export function rowsOf(sources: Source[], group: string): Source[] {
  const rank = (s: Source): number => {
    const i = ORDER.indexOf(s.status)
    return i < 0 ? ORDER.length : i
  }
  return sources
    .filter((s) => s.group === group && s.status !== 'removed' && s.status !== 'export_requested')
    .sort((a, b) => rank(a) - rank(b) || a.label.localeCompare(b.label) || a.id.localeCompare(b.id))
}

/** "3 sources wait for your word" for the head, or nothing. */
export function waiting(sources: Source[]): string {
  const n = sources.filter((s) => s.status === 'discovered' || s.status === 'awaiting_authorship').length
  if (n === 0) return ''
  return n === 1 ? '1 source waits for your word' : `${String(n)} sources wait for your word`
}

const KINDS: Record<string, string> = {
  csv: 'CSV table',
  text: 'Text file',
  markdown: 'Markdown folder',
  obsidian: 'Obsidian vault',
  docx: 'Word document',
  pdf: 'PDF',
  image: 'Image',
  web: 'Web page',
  chatgpt_export: 'ChatGPT export',
  claude_export: 'Claude export',
  gemini_takeout: 'Gemini (Google Takeout)',
}

/** A kind as the person reads it, when the service asks what a file is. */
export function kindLabel(kind: string): string {
  return KINDS[kind] ?? kind.replace(/_/g, ' ')
}

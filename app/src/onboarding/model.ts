// Onboarding after the first start (08 §5.34, 21 §5): three steps, Sources · AI mode · Start. Pure
// parts: the steps, the AI modes with what each means, which sources the compact hub shows.
import { ApiError } from '../lib/api'
import { GROUPS, rowsOf, type Source } from '../hub/model'

/** The head sentence of every step (08 §5.34). */
export const HEAD = 'The earlier your record runs, the more you can prove.'

export type Step = 1 | 2 | 3

export const STEPS: readonly (readonly [Step, string])[] = [
  [1, 'Sources'],
  [2, 'AI mode'],
  [3, 'Start'],
]

/** The choice of step 2 (spec 22 §1): "Use my AI subscription" is `memory.mode = api`, "Built-in AI
 *  (offline)" is `local` with the built-in engine (set by the download), "No AI" is `no_ai`. Ollama
 *  is chosen in Settings → Models. */
export type Mode = 'api' | 'builtin' | 'no_ai'

/** A choice this version shows but does not offer yet (`later`): it cannot be picked. */
export interface ModeChoice {
  mode: Mode
  label: string
  means: string
  later?: boolean
}

export const MODES: readonly ModeChoice[] = [
  {
    mode: 'api',
    label: 'Use my AI subscription',
    // critic 7A finding 3: no place for an AI account's key exists in this version
    means: 'Later. This version has no place for an AI account’s key yet, so nothing can be sent to one.',
    later: true,
  },
  {
    mode: 'builtin',
    label: 'Built-in AI (offline)',
    means: 'An open model that comes with CORTEX sorts your entries on this Mac.',
  },
  {
    mode: 'no_ai',
    label: 'No AI',
    means: 'CORTEX records and seals. Nothing is sorted by a model.',
  },
]

/** Nothing leaves the Mac until the person chooses. */
export const DEFAULT_MODE: Mode = 'no_ai'

export function modeLabel(m: Mode): string {
  return MODES.find((x) => x.mode === m)?.label ?? m
}

/** The choices this Mac is offered: no built-in AI where it is not offered (Intel, spec 22 §1). */
export function modesFor(builtinOffered: boolean): readonly ModeChoice[] {
  return builtinOffered ? MODES : MODES.filter((m) => m.mode !== 'builtin')
}

/** The modes that can be picked now. */
export function choosable(builtinOffered: boolean): readonly ModeChoice[] {
  return modesFor(builtinOffered).filter((m) => m.later !== true)
}

/** Actions the compact hub offers (08 §5.33): "Bring it in" (Secondary) · "Keep it out" · "Later" (Ghost). */
export const COMPACT_ACTIONS = ['bring-in', 'keep-out', 'later'] as const

/** The found sources in the order of the hub, all groups in one list. */
export function compactRows(sources: Source[]): Source[] {
  return GROUPS.flatMap(([key]) => rowsOf(sources, key))
}

const COMING = new Set(['awaiting_authorship', 'queued', 'importing', 'watching', 'up_to_date', 'partial'])

/** Sources the person said "Bring it in" to (waiting, importing or already in). */
export function broughtIn(sources: Source[]): Source[] {
  return compactRows(sources).filter((s) => COMING.has(s.status))
}

/** An import still runs for one of these sources. */
export function importing(sources: Source[]): boolean {
  return sources.some((s) => s.status === 'queued' || s.status === 'importing')
}

/** The service does not know the route or the key yet (404): the choice waits for Settings. */
export function missing(e: unknown): boolean {
  return e instanceof ApiError && (e.code === 'NOT_FOUND' || e.message === 'HTTP 404')
}

/** One look at the record while the first import runs. */
export interface Seen {
  records: number
  at: number
}

/** When the brain is read again during the first import (09 §9.2: it grows while the import runs):
 *  as soon as the first entries are there, then when a quarter more arrived or 8 s passed with new
 *  entries — never while the birth plays (`quietUntil`). */
export function shouldReload(last: Seen | null, now: Seen, quietUntil = 0): boolean {
  if (now.records <= 0 || now.at < quietUntil) return false
  if (last === null) return true
  if (now.records <= last.records) return false
  return now.records >= last.records * 1.25 || now.at - last.at >= 8000
}

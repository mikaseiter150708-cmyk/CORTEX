// Plain-words answers of the phase-8 canvas views: computed in the worker from the full data
// (sentence inputs), never from visible particles.
import { sentenceCount } from '../../lib/format'
import { pct } from './draw'
import type { LabName } from './names'

const num = (v: number | string | undefined): number => (typeof v === 'number' ? v : Number(v ?? 0))
const str = (v: number | string | undefined): string => (v === undefined ? '' : String(v))
const plural = (n: number, one: string, many: string): string => `${sentenceCount(n)} ${n === 1 ? one : many}`

/** A duration in plain words. */
function span(ms: number): string {
  if (ms < 90_000) return `${String(Math.round(ms / 1000))} seconds`
  if (ms < 90 * 60_000) return `${String(Math.round(ms / 60_000))} minutes`
  if (ms < 36 * 3_600_000) return `${String(Math.round(ms / 3_600_000))} hours`
  return `${String(Math.round(ms / 86_400_000))} days`
}

const KIND_WORDS: Record<string, string> = {
  you: 'your messages',
  ai: 'AI answers',
  read: 'reading files',
  edit: 'edits',
  run: 'commands',
  tool: 'other tools',
  other: 'other voices',
}

export function labAnswer(form: LabName, s: Record<string, number | string>): string {
  switch (form) {
    case 'candidates': {
      const n = num(s['examined'])
      if (n === 0)
        return 'No pair of thoughts to try yet. Candidates appear once your record has ideas from different places or times.'
      const kept = num(s['kept'])
      const idea = str(s['idea'])
      return `${plural(n, 'pair', 'pairs')} tried from ${plural(num(s['anchors']), 'recent thought', 'recent thoughts')}; ${sentenceCount(kept)} kept, ${pct(num(s['cut']))} % cut.${idea === '' ? '' : ` The strongest: ${idea}`}`
    }
    case 'tree': {
      const n = num(s['examined'])
      if (n === 0) return 'The search has no path to try yet.'
      const idea = str(s['idea'])
      return idea === ''
        ? `${plural(n, 'path', 'paths')} tried from ${plural(num(s['nodes']), 'start', 'starts')}; none came through the filters.`
        : `${plural(n, 'path', 'paths')} tried from ${plural(num(s['nodes']), 'start', 'starts')}; the best one ends in: ${idea}`
    }
    case 'scoreboard': {
      const demo = num(s['demo']) === 1 ? ' (demo data, invented on a development record)' : ''
      const models = num(s['models'])
      const q = `${sentenceCount(num(s['closed']))} of ${plural(num(s['asked']), 'open question', 'open questions')} closed.`
      if (models === 0) return `No council has run yet, so no model can be compared. ${q}`
      const lead = str(s['lead'])
      return lead === ''
        ? `${plural(models, 'model', 'models')}, each with too few questions to compare yet${demo}. ${q}`
        : `${lead} gave the best answer most often lately: ${String(Math.round(num(s['share']) * 100))} % of its questions${demo}. ${q}`
    }
    case 'spectrum': {
      if (num(s['sessions']) === 0) return 'No session with three or more events yet.'
      if (num(s['multiples']) === 1)
        return `${plural(num(s['sessions']), 'session', 'sessions')} side by side, ${plural(num(s['events']), 'event', 'events')} in all.`
      const busy = KIND_WORDS[str(s['busiest'])] ?? 'events'
      return `${plural(num(s['first']), 'event', 'events')} over ${span(num(s['duration']))}; most of them ${busy}.`
    }
  }
}

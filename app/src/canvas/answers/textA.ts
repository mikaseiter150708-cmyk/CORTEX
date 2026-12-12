// Questions and answers of 6.1–6.9 in plain words (09 §6, §7): the numbers come from the worker's
// sentence inputs (computed over the whole record), this file only writes them out.
import { sentenceCount } from '../../lib/format'
import { KIND_PLURAL } from './flow'
import { dayLabel, MONTH_NAMES, WEEKDAYS } from './common'
import type { AnswerA } from './index'

export const QUESTIONS_A: Record<AnswerA, string> = {
  stream: 'What is flowing in right now?',
  flow: 'Where do my topics go?',
  chord: 'Which areas are connected, and by what?',
  clock: 'What is my rhythm by hour, weekday and season?',
  calendar: 'When was I active?',
  returns: 'What do I keep coming back to?',
  lifelines: 'How long did projects live?',
  balance: 'User vs. AI – who talks how much?',
  waves: 'Are there phases?',
}

const num = (v: number | string | undefined): number => (typeof v === 'number' ? v : Number(v ?? 0))
const str = (v: number | string | undefined): string => (v === undefined ? '' : String(v))
/** whole percent, "<1" under 0.5 (09 §6.0) */
const pct = (v: number): string => (v > 0 && v < 0.5 ? '<1' : String(Math.round(v)))
const plural = (n: number, one: string, many: string): string => `${sentenceCount(n)} ${n === 1 ? one : many}`

export function answerA(form: AnswerA, s: Record<string, number | string>): string {
  switch (form) {
    case 'stream': {
      if (num(s['empty']) === 1)
        return `Nothing came in during the last 30 days. Last entry: ${dayLabel(num(s['last']))}.`
      const first = `Most of the last 30 days went to ${str(s['space'])}, ${pct(num(s['pct']))}%.`
      return s['space2'] === undefined
        ? first
        : `${first} ${str(s['space2'])} is rising fastest, +${sentenceCount(num(s['rise']))}%.`
    }
    case 'flow': {
      if (num(s['empty']) === 1) return 'No entries yet.'
      const kind = KIND_PLURAL[str(s['kind'])] ?? str(s['kind'])
      return str(s['project']) === ''
        ? `Most of ${str(s['space'])} has no project yet: ${plural(num(s['n']), 'entry', 'entries')}, mostly ${kind}.`
        : `Most of ${str(s['space'])} ends up in ${str(s['project'])}, ${plural(num(s['n']), 'entry', 'entries')}, mostly as ${kind}.`
    }
    case 'chord':
      if (num(s['groups']) === 0) return 'No entries yet.'
      if (num(s['groups']) < 2) return `Only one area so far: ${str(s['one'])}.`
      return `The strongest bridge is between ${str(s['a'])} and ${str(s['b'])}, ${plural(num(s['n']), 'entry', 'entries')}.`
    case 'clock': {
      if (num(s['empty']) === 1) return 'No entries yet.'
      const a = str(s['around'])
      const at = (v: number): string =>
        a === 'hour'
          ? `at ${String(v).padStart(2, '0')}:00`
          : a === 'weekday'
            ? `on ${WEEKDAYS[v] ?? ''}`
            : `in ${MONTH_NAMES[v] ?? ''}`
      return `Busiest ${at(num(s['slot']))}, most of all ${str(s['space'])} ${at(num(s['slot2']))}.`
    }
    case 'calendar': {
      const d = num(s['d'])
      if (d === 0) return 'No entries yet.'
      if (d === 1) return `Written on 1 day so far, ${dayLabel(num(s['end']))}.`
      return `Written on ${sentenceCount(d)} days, the longest run ${plural(num(s['k']), 'day', 'days')} in a row, to ${dayLabel(num(s['end']))}.`
    }
    case 'returns':
      if (num(s['k']) === 0) return 'Nothing has come back after a break of 14 days or more yet.'
      return `You keep coming back to ${str(s['topic'])}${s['tie'] === undefined ? '' : ` (tied with ${str(s['tie'])})`}: ${plural(num(s['k']), 'return', 'returns')}, the longest after ${sentenceCount(num(s['gap']))} days.`
    case 'lifelines': {
      const n = num(s['n'])
      if (n === 0) return 'No projects yet.'
      const months = num(s['months'])
      const life = months >= 1 ? plural(months, 'month', 'months') : plural(num(s['days']), 'day', 'days')
      const m = num(s['m'])
      // two sentences at most (09 §7)
      return `${plural(n, 'project', 'projects')}; the longest-lived is ${str(s['p'])}, ${life}. ${sentenceCount(m)} ${m === 1 ? 'is' : 'are'} still active.`
    }
    case 'balance': {
      if (num(s['empty']) === 1) return 'No entries yet.'
      const first = `You write ${pct(num(s['pct']))}% of all words.`
      return s['space'] === undefined
        ? first
        : `${first} The AI talks most in ${str(s['space'])}, ${num(s['ratio']).toFixed(1)}:1.`
    }
    default: {
      if (num(s['short']) === 1) return 'Not enough time yet to see phases (needs 30 days).'
      // the line is named as its label names it ("Answer"), not in another word (critic 5A item 13)
      const k = str(s['kind'])
      const Kind = k === '' || k === 'none' ? 'Unsorted' : k.charAt(0).toUpperCase() + k.slice(1)
      if (num(s['phases']) === 1)
        return `Yes: the ${Kind} line comes in phases about every ${sentenceCount(num(s['period']))} days, strongest in ${MONTH_NAMES[num(s['month'])] ?? ''}.`
      return `No clear phases; the ${Kind} line is steady.`
    }
  }
}

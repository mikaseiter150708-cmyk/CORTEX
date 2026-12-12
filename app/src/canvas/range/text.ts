// Plain-words answers of the Range views (19 §2): computed in the worker from the full data (sentence
// inputs), never from visible particles. Breadth is shown, never graded (19 §3).
import { day, sentenceCount } from '../../lib/format'
import type { RangeName } from './names'

const num = (v: number | string | undefined): number => (typeof v === 'number' ? v : Number(v ?? 0))
const str = (v: number | string | undefined): string => (v === undefined ? '' : String(v))
const MONTHS = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
]

/** `2026-03` → `March 2026`. */
export function monthName(ym: string): string {
  const m = /^(\d{4})-(\d{2})$/.exec(ym)
  if (m === null) return ym
  return `${MONTHS[Number(m[2]) - 1] ?? ''} ${m[1] ?? ''}`
}

const plural = (n: number, one: string, many: string): string => `${sentenceCount(n)} ${n === 1 ? one : many}`

/** A note's title inside a sentence: its first sentence only, without the full stop, at most 60
 *  characters — so a quoted title never adds a sentence or ends the answer in `”.` (09 §7, critic 5A
 *  item 13). */
export function quoted(t: string): string {
  const first = (t.split(/(?<=[.!?])\s/)[0] ?? t).trim().replace(/[.!?;:,\s]+$/u, '')
  return first.length > 60 ? `${first.slice(0, 59).trimEnd()}…` : first
}

export function rangeAnswer(form: RangeName, s: Record<string, number | string>): string {
  switch (form) {
    case 'range': {
      const n = num(s['n'])
      if (n === 0) return 'No fields yet. They appear once CORTEX has read your entries.'
      if (str(s['z']) !== '')
        return `${str(s['z'])}: ${plural(num(s['k']), 'project', 'projects')}; the largest is ${str(s['top'])}.`
      const widest = str(s['widest'])
      // Range counts the active fields (19 §1); Fields × Time shows every field with an entry: the
      // difference is said (critic 5A item 7: 15 here, 16 there)
      const all = num(s['all'])
      const rest = all > n ? ` (${sentenceCount(all)} with the ones you touch only now and then)` : ''
      return `You think across ${plural(n, 'field', 'fields')}${rest}.${widest !== '' ? ` The widest month was ${monthName(widest)}.` : ''}`
    }
    case 'bridges': {
      const b = num(s['b'])
      if (b === 0) return 'No bridges between fields yet. They appear when one note draws on two fields.'
      return `${plural(b, 'bridge joins', 'bridges join')} ${plural(num(s['f']), 'field', 'fields')}. The strongest, “${quoted(str(s['top']))}”, links ${str(s['fa'])} and ${str(s['fb'])}.`
    }
    case 'fieldtime': {
      if (num(s['n']) === 0) return 'No fields yet. They appear once CORTEX has read your entries.'
      const unit = str(s['unit']) === 'week' ? 'weeks' : 'months'
      return `${str(s['top'])} was busiest in ${str(s['when'])}, ${plural(num(s['n']), 'entry', 'entries')}; ${plural(num(s['rows']), 'field', 'fields')} over ${sentenceCount(num(s['cols']))} ${unit}.`
    }
    case 'transfers': {
      const n = num(s['n'])
      if (n === 0) return 'No ideas carried between fields yet.'
      const m = num(s['months'])
      return `Carried from ${str(s['from'])} to ${str(s['to'])} after ${plural(m, 'month', 'months')}; ${plural(n, 'transfer', 'transfers')}, ${num(s['mean']).toFixed(1)} months apart on average.`
    }
    default: {
      const d = num(s['d'])
      if (str(s['root']) === '') return 'No idea with predecessors yet.'
      if (d === 0) return `“${quoted(str(s['root']))}” has no predecessors yet.`
      return `This idea goes back ${plural(d, 'step', 'steps')} through ${plural(num(s['f']), 'field', 'fields')}, to “${quoted(str(s['first']))}” of ${day(num(s['at']))}.`
    }
  }
}

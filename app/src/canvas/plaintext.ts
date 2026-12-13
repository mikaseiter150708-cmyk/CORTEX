// Plain-text question and answer per form (09 §5, §7): the question is fixed, the answer is computed
// from the full data in the worker (sentence inputs), never from visible particles.
import { day, sentenceCount } from '../lib/format'
import type { VizMeta } from './data/columns'
import type { FormName } from './workers/viz.worker'
import { isRange, RANGE_QUESTIONS } from './range/names'
import { rangeAnswer } from './range/text'
import { isLab, LAB_QUESTIONS } from './lab/names'
import { labAnswer } from './lab/text'
import { ANSWER_B_QUESTIONS, isAnswerB } from './answers/names'
import { answerB } from './answers/text'
import { isAnswerA } from './answers'
import { answerA, QUESTIONS_A } from './answers/textA'

export const QUESTIONS: Record<FormName, string> = {
  anatomy: 'What is in my head right now?',
  grid: 'What do I have, in order?',
  ribbon: 'How did my spaces move through time?',
  wheel: 'How is each space spread over time?',
  spheres: 'How big is each group, side by side?',
  shells: 'How much of my record has turned into knowledge?',
  clusters: 'What are my main themes?',
  folders: 'Where is everything filed?',
  ...RANGE_QUESTIONS,
  ...LAB_QUESTIONS,
  ...QUESTIONS_A,
  ...ANSWER_B_QUESTIONS,
}

const num = (v: number | string | undefined): number => (typeof v === 'number' ? v : Number(v ?? 0))
const str = (v: number | string | undefined): string => (v === undefined ? '' : String(v))

/** ISO week label of a day offset: "week of 4 Jun 2026". */
function weekOf(meta: VizMeta, tDays: number): string {
  return `the week of ${day(meta.t0 + tDays * 86_400_000)}`
}

export function answer(form: FormName, s: Record<string, number | string>, meta: VizMeta | null): string {
  if (meta === null) return 'Counting…'
  if (isRange(form)) return rangeAnswer(form, s)
  if (isLab(form)) return labAnswer(form, s)
  if (isAnswerA(form)) return answerA(form, s)
  if (isAnswerB(form)) return answerB(form, s)
  const date = (t: number | string | undefined): string => day(meta.t0 + num(t) * 86_400_000)
  switch (form) {
    case 'anatomy':
      // no layout of the record yet (the brain is still being born): not "0 originals" beside the
      // head's entry count (critic 7A round 2, finding 3; D-119)
      if (s['records'] === undefined) return 'Counting…'
      // singular for one ("1 original from 1 source")
      return `${sentenceCount(num(s['records']))} ${num(s['records']) === 1 ? 'original' : 'originals'} from ${sentenceCount(num(s['sources']))} ${num(s['sources']) === 1 ? 'source' : 'sources'}. Notes will grow as CORTEX reads them.`
    case 'grid':
      return `${sentenceCount(num(s['n']))} entries, from ${date(s['oldest'])} to ${date(s['newest'])}.`
    case 'ribbon':
      return `${str(s['space'])} leads the last month; the densest week was ${weekOf(meta, num(s['week']))}, ${sentenceCount(num(s['count']))} entries.`
    case 'wheel':
      return `${str(s['space'])} is the oldest area, since ${date(s['date'])}; ${str(s['space2'])} is the newest, since ${date(s['date2'])}.`
    case 'spheres': {
      const k = num(s['k'])
      if (k < 2) return `${sentenceCount(k)} group.`
      return `${sentenceCount(k)} groups. ${str(s['g'])} is the largest, ${num(s['x']).toFixed(1)}× the size of ${str(s['g2'])}.`
    }
    case 'shells':
      return `${sentenceCount(num(s['records']))} originals → 0 facts → 0 notes → 0 lessons. Knowledge grows when CORTEX reads them.`
    case 'clusters':
      return num(s['p']) === 1
        ? `${sentenceCount(num(s['k']))} groups by project, as there are no spaces yet. The largest is ${str(s['g'])}, ${sentenceCount(num(s['n']))} entries.`
        : `${sentenceCount(num(s['k']))} themes. The largest is ${str(s['g'])}, ${sentenceCount(num(s['n']))} entries${num(s['u']) > 0 ? `; ${sentenceCount(num(s['u']))} ${num(s['u']) === 1 ? 'entry is' : 'entries are'} not in a space` : ''}.`
    default:
      // with folders: how many, and what is not filed (the tutorial's merge turns two rows into one)
      return num(s['f']) === 0
        ? `${sentenceCount(num(s['f']))} folders yet. ${sentenceCount(num(s['i']))} entries are still in the Inbox.`
        : `${sentenceCount(num(s['f']))} ${num(s['f']) === 1 ? 'folder' : 'folders'}. ${sentenceCount(num(s['i']))} entries are not in a folder.`
  }
}

/** Clusters and Spheres inside a time window (09 §9.21): the labels count what the window holds, so
 *  the answer does too (critic round 3: the lens said "atlas, 10,630" while the bubble said 4,510),
 *  and it says why some circles have no label (nothing of theirs in the window). `groups` are the
 *  form's groups with their counts inside the window. */
export function windowGroupsAnswer(
  form: FormName,
  s: Record<string, number | string>,
  groups: readonly { label: string; n: number }[],
): string | null {
  if (form !== 'clusters' && form !== 'spheres') return null
  if (groups.length === 0) return null
  const lit = groups.filter((g) => g.n > 0).sort((a, b) => b.n - a.n || (a.label < b.label ? -1 : 1))
  const empty = groups.length - lit.length
  const k = groups.length
  const head =
    form === 'clusters'
      ? num(s['p']) === 1
        ? `${sentenceCount(k)} groups by project, as there are no spaces yet.`
        : `${sentenceCount(k)} themes.`
      : `${sentenceCount(k)} ${k === 1 ? 'group' : 'groups'}.`
  const top = lit[0]
  if (top === undefined) return `${head} Nothing of ${k === 1 ? 'it' : 'them'} falls in this time range.`
  const tail =
    empty === 0
      ? ''
      : empty === 1
        ? ' One group has nothing in it; its circle stays empty and unlabelled.'
        : ` ${sentenceCount(empty)} groups have nothing in it; their circles stay empty and unlabelled.`
  return `${head} In this time range the largest is ${top.label.toLowerCase()}, ${sentenceCount(top.n)} ${top.n === 1 ? 'entry' : 'entries'}.${tail}`
}

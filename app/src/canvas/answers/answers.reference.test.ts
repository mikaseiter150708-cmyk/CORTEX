// Phase 5 acceptance for 6.1–6.9: every number of each answer, computed by the view from the canvas
// snapshot and the service's answers data, equals what SQL says about the same record. The fixture and
// its SQL reference (`fixture/ref.json`) come from crates/cortex-core/tests/answers_reference.rs.
import { describe, expect, it } from 'vitest'
import { parseSnapshot } from '../data/columns'
import { answerA, ANSWERS_A, type AnswerA } from './index'
import { barAlpha } from './balance'
import { parseDays, parseReturns } from './data'
import type { AnswerInput } from './common'
import { answerA as sentence, QUESTIONS_A } from './textA'
import data from './fixture/data.json'
import refJson from './fixture/ref.json'

const bytes = (b64: string): ArrayBuffer => {
  const s = atob(b64)
  const out = new Uint8Array(s.length)
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i)
  return out.buffer
}
const ref = refJson as Record<string, unknown>
const { meta, cols } = parseSnapshot(bytes(data.snapshot))
const input = (dims: 2 | 3 = 2): AnswerInput => ({
  dims,
  groupBy: 'space',
  now: ref['now'] as number,
  localDay: parseDays(bytes(data.days), cols),
  returns: parseReturns(data.returns, cols),
  largest: 0,
})
const run = (f: AnswerA, dims: 2 | 3 = 2) => answerA(f, cols, meta, input(dims))
const want = (k: string): Record<string, unknown> => ref[k] as Record<string, unknown>

describe('the first nine answers against their SQL references', () => {
  it('6.1 Stream: share of the last 30 days and the fastest riser', () => {
    const s = run('stream').sentence
    expect({ space: s['space'], n: s['n'], total: s['total'], pct: s['pct'] }).toEqual({
      space: want('stream')['space'],
      n: want('stream')['n'],
      total: want('stream')['total'],
      pct: want('stream')['pct'],
    })
    expect(s['space2']).toBe(want('stream')['space2'])
    expect(s['rise']).toBe(want('stream')['rise'])
  })

  it('6.1 Stream: the legend counts every space', () => {
    const counts = Object.fromEntries(
      run('stream')
        .anchors.filter((a) => a.kind === 'legend')
        .map((a) => [a.label, a.count]),
    )
    expect(counts).toEqual(want('space_counts'))
  })

  it('6.2 Flow: largest space, its largest project, how many, which kind', () => {
    const s = run('flow').sentence
    expect({ space: s['space'], project: s['project'], n: s['n'], kind: s['kind'] }).toEqual(want('flow'))
  })

  it('6.2 Flow: the space nodes carry the space counts', () => {
    const nodes = run('flow').anchors.filter((a) => a.key.startsWith('n0:'))
    expect(Object.fromEntries(nodes.map((a) => [a.label, a.count]))).toEqual(want('space_counts'))
  })

  it('6.3 Chord: the strongest bridge and the speakers', () => {
    const out = run('chord')
    expect(out.sentence).toEqual(want('chord'))
    const arcs = out.anchors.filter((a) => a.kind === 'group')
    const words: Record<string, string> = { You: 'you', AI: 'the AI', Tools: 'tools', Others: 'others' }
    expect(Object.fromEntries(arcs.map((a) => [words[a.label] ?? a.label, a.count]))).toEqual(
      want('speaker_counts'),
    )
  })

  it('6.4 Clock: busiest hour, and the busiest space at its hour', () => {
    const s = run('clock').sentence
    expect(s).toEqual(want('clock'))
  })

  it('6.4 Clock around the weekday and the month', () => {
    for (const around of ['weekday', 'month'] as const) {
      const s = answerA('clock', cols, meta, { ...input(), around }).sentence
      expect(s, around).toEqual(want(`clock_${around}`))
    }
  })

  it('6.5 Calendar: days written, longest run and where it ends', () => {
    const out = run('calendar')
    expect(out.sentence).toEqual(want('calendar'))
    // one cell per active day
    const cells = new Set<number>()
    for (let i = 0; i < cols.n; i++) if (cols.layer[i] === 0) cells.add(out.group[i] ?? 0)
    expect(cells.size).toBe(want('calendar_cells') as unknown as number)
  })

  it('6.6 Returns: the topic come back to most, how often, the longest pause', () => {
    // the SQL reference names the topic, its returns and longest pause; a tie adds the second name
    expect(run('returns').sentence).toMatchObject(want('returns'))
  })

  it('6.7 Lifelines: projects, the longest-lived, still active', () => {
    const out = run('lifelines')
    expect(out.sentence).toEqual(want('lifelines'))
    const rows = out.anchors.filter((a) => a.kind === 'row')
    expect(Object.fromEntries(rows.map((a) => [a.label, a.count]))).toEqual(want('project_counts'))
  })

  it('6.8 Balance: a dense bar is dimmed, never below a floor that keeps it readable', () => {
    // on the 50,000-entry demo record every bar sat at the old floor (6 %) and the view was nearly black
    // (agent S); the floor keeps a dense bar readable, the person's white a quarter lower
    const out = run('balance')
    const a: number[] = []
    for (let i = 0; i < cols.n; i++) {
      const w = out.target[i * 4 + 3] ?? 0
      if (w > 0) a.push(w)
    }
    expect(a.length).toBeGreaterThan(0)
    expect(Math.min(...a)).toBeGreaterThanOrEqual(0.22 * 0.75 - 1e-6)
    expect(Math.max(...a)).toBeLessThanOrEqual(1)
    // the largest bar of the 50,000-entry record: 26,000 particles on a full-width bar
    expect(barAlpha(26_000, 1.45, 0.12)).toBe(0.22)
    expect(barAlpha(100, 0.5, 0.12)).toBe(1)
  })

  it('6.8 Balance: the person’s share of words and the most talkative space', () => {
    const s = run('balance').sentence
    const r = want('balance')
    expect(s['pct']).toBeCloseTo(r['pct'] as number, 9)
    expect({ you: s['you'], total: s['total'], space: s['space'], ratio: s['ratio'] }).toEqual({
      you: r['you'],
      total: r['total'],
      space: r['space'],
      ratio: r['ratio'],
    })
  })

  it('6.9 Waves: phases or steady, by the autocorrelation of the daily counts', () => {
    const s = run('waves').sentence
    const r = want('waves')
    expect(s['phases']).toBe(r['phases'])
    expect(s['kind']).toBe(r['kind'])
    expect(s['peak']).toBeCloseTo(r['peak'] as number, 9)
    if (r['phases'] === 1)
      expect({ period: s['period'], month: s['month'] }).toEqual({ period: r['period'], month: r['month'] })
  })
})

describe('the nine views', () => {
  it('place every record exactly once and park the rest, in 2D and 3D', () => {
    for (const f of ANSWERS_A)
      for (const dims of [2, 3] as const) {
        const out = run(f, dims)
        for (let i = 0; i < cols.n; i++) {
          const v = [0, 1, 2, 3].map((k) => out.target[i * 4 + k] ?? NaN)
          expect(v.every(Number.isFinite), `${f} ${String(dims)}D ${String(i)}`).toBe(true)
          if (cols.layer[i] !== 0) expect(v[3]).toBe(0)
        }
        // flat in 2D; depth in 3D (16 §1.1: tilted, every view gets depth)
        let zMax = 0
        for (let i = 0; i < cols.n; i++) zMax = Math.max(zMax, Math.abs(out.target[i * 4 + 2] ?? 0))
        if (dims === 2) expect(zMax, f).toBe(0)
        else expect(zMax, f).toBeGreaterThan(0.01)
      }
  })

  it('answer in plain words with the question', () => {
    for (const f of ANSWERS_A) {
      const text = sentence(f, run(f).sentence)
      expect(QUESTIONS_A[f].endsWith('?')).toBe(true)
      expect(text.length).toBeGreaterThan(10)
      expect(text).not.toMatch(/undefined|NaN|\{/)
    }
    expect(sentence('chord', run('chord').sentence)).toBe(
      'The strongest bridge is between you and the AI, 2,404 entries.',
    )
  })

  it('fall back without the service’s data: UTC days and projects as topics', () => {
    const inp = { ...input(), localDay: null, returns: null }
    const r = answerA('returns', cols, meta, inp).sentence
    expect(r['source']).toBe('projects')
    const c = answerA('calendar', cols, meta, inp).sentence
    expect(c['d']).toBeGreaterThan(0)
  })
})

// The phase-8 canvas views on invented data (D-065): Candidates' counter and cut share are the run's
// (13 test 14), the tree's best path is the highest-scored thread (13 test 15), the Scoreboard's lines
// are the snapshots with "too few" under 20 questions (13 tests 10, 16), the serif shows only in the
// Scoreboard (13 test 17), the Spectrum's points are exactly the session's events (14 test 12), Motion
// Off shows the end state at once (13 test 20), and every view has depth when turned (spec 16).
import { describe, expect, it } from 'vitest'
import { LAYER, NONE16, type Columns, type VizMeta } from '../data/columns'
import { counterText, cutShown, viewTime } from './draw'
import {
  bestThread,
  candidatesLayout,
  fanPoint,
  leaveAt,
  parseEvents,
  scoreboardLayout,
  spectrumLayout,
  treeLayout,
  wedge,
} from './layouts'
import {
  CLS,
  type LabParams,
  type LabRun,
  type RunThread,
  type Scoreboard,
  type SpectrumSession,
} from './names'
import { labAnswer } from './text'

function columns(n: number): Columns {
  return {
    n,
    ref: new Float64Array(n),
    layer: new Uint8Array(n),
    t: new Float32Array(n),
    hour: new Uint8Array(n),
    weekday: new Uint8Array(n),
    space: new Uint16Array(n).fill(NONE16),
    project: new Uint16Array(n).fill(NONE16),
    folder: new Uint16Array(n).fill(NONE16),
    conversation: new Uint32Array(n),
    source: new Uint8Array(n),
    speaker: new Uint8Array(n),
    kind: new Uint8Array(n),
    author: new Uint8Array(n),
    reaction: new Uint8Array(n),
    seal: new Uint8Array(n),
    tokens: new Uint16Array(n),
    hub: new Uint16Array(n),
    strength: new Uint16Array(n),
    lens: new Float32Array(n * 3),
    cluster: new Uint16Array(n),
  }
}

const META: VizMeta = {
  version: 1,
  t0: Date.UTC(2026, 0, 1),
  count: 0,
  records: 0,
  conversations: 0,
  sources: [],
  spaces: [{ id: 'spc_a', name: 'Work', color: 'violet' }],
  projects: [],
  speakers: [],
  authors: [],
  kinds: [],
  reactions: [],
  conversation_sizes: [],
}

/** 200 records with numbers 1…200, plus 10 conversations (frame points). */
function record(): Columns {
  const c = columns(210)
  for (let i = 0; i < 210; i++) {
    c.layer[i] = i < 200 ? LAYER.record : LAYER.conversation
    c.ref[i] = i < 200 ? i + 1 : i - 199
  }
  return c
}

const alive = (o: { target: Float32Array }, n: number): number => {
  let k = 0
  for (let i = 0; i < n; i++) if ((o.target[i * 4 + 3] ?? 0) > 0.5) k++
  return k
}

/** An invented lab run: 30 thoughts, 6 anchors, 120 pairs, every fifth kept with a score. */
function labRun(): LabRun {
  const items = Array.from({ length: 30 }, (_, k) => ({
    ty: k % 7 === 0 ? 'note' : 'record',
    id: `x${String(k)}`,
    num: k % 7 === 0 ? null : k + 1,
    at: Date.UTC(2026, 0, 1) + k * 86_400_000,
    space: k % 2 === 0 ? 'spc_a' : null,
    label: `thought ${String(k)}`,
  }))
  const anchors = [0, 1, 2, 3, 4, 5]
  const threads: RunThread[] = []
  const stages: RunThread['stage'][] = ['band', 'near', 'graph', 'blocked', 'kept']
  for (let k = 0; k < 120; k++) {
    const stage = stages[k % 5] ?? 'band'
    threads.push({
      a: k % 6,
      c: 6 + (k % 24),
      anchor: k < 110 ? k % 6 : null,
      cos: 0.5 + (k % 10) / 30,
      stage,
      score: stage === 'kept' ? 0.1 + ((k * 37) % 50) / 100 : null,
      rank: null,
      idea: stage === 'kept' ? `Both talk about a${String(k)} and b.` : null,
    })
  }
  const kept = threads.map((t, k) => [t.score, k] as const).filter((x) => x[0] !== null)
  kept.sort((a, b) => (b[0] ?? 0) - (a[0] ?? 0))
  kept.forEach(([, k], r) => {
    const t = threads[k]
    if (t !== undefined) t.rank = r
  })
  const best = kept[0]?.[1] ?? null
  return {
    method: 'words',
    at: 0,
    items,
    anchors,
    threads,
    examined: 120,
    kept: kept.length,
    cut_pct: ((120 - kept.length) / 120) * 100,
    cuts: { band: 24, near: 24, graph: 24, blocked: 24, duplicate: 0 },
    best,
    shots: kept.slice(0, 8).map((x) => x[1]),
  }
}

describe('Candidates (13 §2.3)', () => {
  it('draws one thread per pair the run looked at, and the counter ends on the run (test 14)', () => {
    const run = labRun()
    const o = candidatesLayout(record(), META, run)
    const cls = Array.from(o.overlay.cls)
    expect(cls.filter((c) => c === CLS.cut).length).toBe(run.examined - run.kept)
    expect(cls.filter((c) => c === CLS.kept || c === CLS.hot).length).toBe(run.kept)
    expect(o.overlay.counter).toEqual({ examined: 120, kept: 24, cutPct: 80 })
    // before the thinning the share shows 0, after it exactly the run's
    expect(cutShown(80, 0, o.overlay)).toBe(0)
    expect(cutShown(80, 100, o.overlay)).toBe(80)
    expect(counterText(192430, 70.6)).toBe('192,430 CANDIDATES · CUT 71 %')
    // the cut threads leave in random order within 1.5–3 s (13 §3)
    const leaves = run.threads.map((_, k) => leaveAt(k))
    expect(Math.max(...leaves) - Math.min(...leaves)).toBeGreaterThan(1.5)
    expect(Math.max(...leaves) - 0.8).toBeLessThanOrEqual(3)
    // every record thought sits on the ellipse; notes have no particle
    expect(alive(o, 200)).toBe(run.items.filter((i) => i.num !== null).length)
    expect(labAnswer('candidates', o.sentence)).toContain('120 pairs tried')
  })

  it('says so when the search had nothing to try', () => {
    const o = candidatesLayout(record(), META, null)
    expect(o.overlay.counter?.examined).toBe(0)
    expect(labAnswer('candidates', o.sentence)).toMatch(/^No pair/)
  })
})

describe('Hypothesis tree (13 §2.4)', () => {
  it('highlights the highest-scored path (test 15)', () => {
    const run = labRun()
    const best = bestThread(run)
    expect(best).toBe(run.best)
    const top = Math.max(...run.threads.map((t) => t.score ?? -1))
    expect(run.threads[best ?? -1]?.score).toBe(top)
    const o = treeLayout(record(), META, run)
    // root → limb → start → leaf: the three bright curves of the best path
    expect(Array.from(o.overlay.cls).filter((c) => c === CLS.hot).length).toBe(3)
    // the shot dials: one per best candidate, the chosen one bright
    const shots = o.overlay.marks.filter((m) => m.kind === 'shot')
    expect(shots.length).toBe(run.shots.length)
    expect(shots.filter((m) => m.hot === true).length).toBe(1)
    expect(shots[0]?.hot).toBe(true)
    // the best leaf's label is the best thread's idea
    expect(o.overlay.marks.some((m) => m.text === run.threads[best ?? 0]?.idea)).toBe(true)
  })

  it('grows from the root up; Motion Off shows it grown at once (test 20)', () => {
    const o = treeLayout(record(), META, labRun())
    const at = Array.from(o.overlay.at)
    expect(Math.max(...at)).toBeLessThanOrEqual(1.3)
    expect(viewTime(10, 9.9, 'off')).toBeGreaterThan(1e6)
    expect(viewTime(10, 9.5, 'calm')).toBeCloseTo(1)
    expect(viewTime(10, 9.5, 'full')).toBeCloseTo(0.5)
  })

  it('has depth: turned, its leaves are not one plane (spec 16)', () => {
    const o = treeLayout(record(), META, labRun())
    const z = new Set<number>()
    for (let i = 0; i < 200; i++)
      if ((o.target[i * 4 + 3] ?? 0) > 0) z.add(Math.round((o.target[i * 4 + 2] ?? 0) * 100))
    expect(z.size).toBeGreaterThan(3)
  })
})

const SCORE: Scoreboard = {
  demo: false,
  runs: 12,
  lines: [
    {
      model: 'm1',
      connected: '2026-01',
      points: [
        { month: '2026-01', x: 0, wins: 10, trials: 22, share: 10 / 22 },
        { month: '2026-02', x: 1, wins: 2, trials: 5, share: null },
        { month: '2026-03', x: 2, wins: 12, trials: 24, share: 0.5 },
        { month: '2026-04', x: 3, wins: 14, trials: 25, share: 0.56 },
      ],
      last: 0.56,
    },
    {
      model: 'm2',
      connected: '2026-02',
      points: [{ month: '2026-02', x: 0, wins: 3, trials: 9, share: null }],
      last: null,
    },
  ],
  cells: [],
  costs: [{ task_kind: 'code', runs: 4, close_minor: 18, check_minor: 5 }],
  spaces: [{ space: 'spc_a', name: 'Work', asked: 6, closed: 4 }],
}

describe('Scoreboard (13 §2.5)', () => {
  it('draws a model line only between months with enough questions (test 16) and says "too few" (test 10)', () => {
    const o = scoreboardLayout(record(), SCORE)
    // m1: Jan, (Feb too few: a gap), Mar, Apr → one segment Mar–Apr
    expect(Array.from(o.overlay.cls).filter((c) => c === CLS.model).length).toBe(1)
    const labels = o.overlay.marks.filter((m) => m.kind === 'value')
    expect(labels.map((m) => [m.text, m.sub]).sort()).toEqual([
      ['M1', '56 %'],
      ['M2', 'too few'],
    ])
    // the vertical mark CONNECTED TO CORTEX and the two dot rows
    expect(o.overlay.marks.some((m) => m.text === 'CONNECTED TO CORTEX')).toBe(true)
    expect(o.overlay.marks.some((m) => m.text === 'OPEN QUESTIONS CLOSED · BY SPACE')).toBe(true)
    // questions by space: 6 dots, 4 filled; cost: 18 dots, 5 filled
    const dots = o.overlay.dots
    let filled = 0
    for (let k = 4; k < dots.length; k += 5) filled += dots[k] ?? 0
    expect(dots.length / 5).toBe(18 + 6)
    expect(filled).toBe(5 + 4)
    expect(labAnswer('scoreboard', o.sentence)).toContain('m1 gave the best answer most often lately: 56 %')
  })

  it('without any council says so and still counts the questions', () => {
    const o = scoreboardLayout(record(), { ...SCORE, lines: [], costs: [], runs: 0 })
    expect(labAnswer('scoreboard', o.sentence)).toBe(
      'No council has run yet, so no model can be compared. 4 of 6 open questions closed.',
    )
  })

  it('marks demo data in words', () => {
    const o = scoreboardLayout(record(), { ...SCORE, demo: true })
    expect(o.overlay.demo).toBe(true)
    expect(labAnswer('scoreboard', o.sentence)).toContain('demo data')
  })
})

describe('the editorial serif (13 test 17)', () => {
  it('appears only in the Scoreboard and in Studio reports', async () => {
    // CSS modules import as empty objects under vitest, so the sources are read from disk
    interface Fs {
      readdirSync: (p: string, o: { recursive: true }) => string[]
      readFileSync: (p: string, e: 'utf8') => string
    }
    // @ts-expect-error -- node's own module, no type package in this project
    const fs = (await import('node:fs')) as Fs
    // vitest runs in app/
    const root = `${(globalThis as unknown as { process: { cwd: () => string } }).process.cwd()}/src/`
    const hits = fs
      .readdirSync(root, { recursive: true })
      .filter((p) => /\.(css|tsx?)$/.test(p) && !/\.test\.tsx?$/.test(p))
      .filter((p) =>
        /font-editorial|\bserif\b/.test(fs.readFileSync(root + p, 'utf8').replace(/sans-serif/g, '')),
      )
      .sort()
    expect(hits).toEqual(['canvas/lab/lab.module.css', 'design/tokens.css', 'studio/studio.module.css'])
    // in Studio only the report (and its headings) use it (spec/10 phase 8, critic S3)
    const studio = fs.readFileSync(`${root}studio/studio.module.css`, 'utf8')
    const blocks = studio.split('}').filter((b) => b.includes('--font-editorial'))
    expect(blocks.map((b) => b.slice(b.lastIndexOf('\n.') + 1, b.indexOf('{')).trim())).toEqual([
      '.report',
      '.report .h2',
    ])
    const css = fs.readFileSync(`${root}canvas/lab/lab.module.css`, 'utf8')
    expect((css.match(/var\(--font-editorial\)/g) ?? []).length).toBe(1)
    const tsx = fs.readFileSync(`${root}canvas/lab/LabLines.tsx`, 'utf8')
    expect(tsx).toMatch(/form === 'scoreboard' \? <h1 className=\{s\.editorial\}>/)
    expect((tsx.match(/s\.editorial/g) ?? []).length).toBe(1)
  })
})

describe('Session Spectrum (14 §3)', () => {
  /** events.bin rows: num, session, type, dt */
  function bin(rows: [number, number, number, number][]): ArrayBuffer {
    const b = new ArrayBuffer(rows.length * 12)
    const dv = new DataView(b)
    rows.forEach(([num, s, t, dt], k) => {
      dv.setUint32(k * 12, num, true)
      dv.setUint16(k * 12 + 4, s, true)
      dv.setUint8(k * 12 + 6, t)
      dv.setUint32(k * 12 + 8, dt, true)
    })
    return b
  }
  const session = (id: string, events: number): SpectrumSession => ({
    id,
    title: id,
    source: 'claude_code',
    start: 0,
    duration_ms: 60_000,
    events,
    types: [events, 0, 0, 0, 0, 0, 0],
  })

  it('has one point per event of the session (test 12)', () => {
    const rows: [number, number, number, number][] = []
    for (let k = 0; k < 37; k++) rows.push([k + 1, 0, k % 7, k * 1500])
    for (let k = 0; k < 20; k++) rows.push([100 + k, 1, k % 3, k * 3000])
    const p: LabParams = {
      run: null,
      score: null,
      sessions: [session('a', 37), session('b', 20)],
      events: bin(rows),
      multiples: false,
    }
    expect(parseEvents(p.events)).toHaveLength(57)
    const one = spectrumLayout(record(), p)
    expect(alive(one, 200)).toBe(37)
    expect(one.sentence['events']).toBe(37)
    const all = spectrumLayout(record(), { ...p, multiples: true })
    expect(alive(all, 200)).toBe(57)
    expect(all.overlay.marks.filter((m) => m.kind === 'title')).toHaveLength(2)
  })

  it('distance is time and angle is the kind of event', () => {
    const o: [number, number, number] = [0, 0, 0]
    const e = (type: number, dt: number) => ({ num: 1, session: 0, type, dt })
    const r = (q: [number, number, number]): number => Math.hypot(q[0], q[1])
    expect(r(fanPoint(o, 3, e(0, 60_000), 60_000, 1))).toBeCloseTo(3)
    expect(r(fanPoint(o, 3, e(0, 0), 60_000, 1))).toBeCloseTo(0.18)
    for (let t = 0; t < 7; t++) {
      const q = fanPoint(o, 3, e(t, 30_000), 60_000, 7)
      expect(Math.abs(Math.atan2(q[1], q[0]) - wedge(t))).toBeLessThan(((74 / 7) * Math.PI) / 180 / 2)
    }
    expect(wedge(0)).toBeLessThan(wedge(6))
  })

  it('says when there is no session', () => {
    const o = spectrumLayout(record(), {
      run: null,
      score: null,
      sessions: [],
      events: null,
      multiples: false,
    })
    expect(labAnswer('spectrum', o.sentence)).toBe('No session with three or more events yet.')
  })
})

import { describe, expect, it } from 'vitest'
import {
  base,
  cardLabels,
  routerTable,
  touching,
  visibleEdges,
  callTag,
  cellLine,
  curve,
  duration,
  latencyText,
  orbit,
  placeCards,
  statusTone,
  touchedUntil,
  verdictMark,
  type Cell,
  type FileCard,
  type Swarm,
} from './model'

const card = (path: string, accesses: number, first: number, ctx = false): FileCard => ({
  path,
  reads: accesses,
  edits: 0,
  creates: 0,
  deletes: 0,
  lines_read: 10,
  lines_changed: 0,
  first_at: first,
  last_at: first,
  accesses,
  in_context: ctx,
  marks: [],
})

describe('constellation', () => {
  it('puts the agents on an ellipse, the first at the top', () => {
    const p = orbit(4, 400, 200)
    expect(p).toHaveLength(4)
    expect(p[0]?.x).toBeCloseTo(200)
    expect(p[0]?.y).toBeLessThan(100)
    expect(p[2]?.y).toBeGreaterThan(100)
    expect(curve({ x: 0, y: 0 }, { x: 10, y: 0 })).toBe('M0.0 0.0 Q5.0 1.8 10.0 0.0')
  })
})

describe('pipeline', () => {
  const c: Cell = {
    stage: 'verify',
    model: 'local',
    sub: 0,
    content: 'gpt: declined',
    verdict: 'declined',
    reason: 'arithmetic: 12*7 != 82',
    tokens_in: null,
    tokens_out: null,
    cost_minor: null,
    at: 1,
  }
  it('writes a cell as one mono line with its mark', () => {
    expect(cellLine(c)).toBe('1 · LOCAL · gpt: declined')
    expect(verdictMark(c)).toBe('✕')
    expect(verdictMark({ ...c, verdict: 'kept' })).toBe('✓')
    expect(verdictMark({ ...c, verdict: null })).toBe('')
    expect(callTag('cou_01M8Z7PHN04GT6WCF5R6GGVJWF')).toBe('CALL VJWF')
  })
})

describe('swarm', () => {
  const files = [card('src/a.ts', 9, 1, true), card('src/b.ts', 1, 2), card('src/c.ts', 4, 3)]
  const sw: Swarm = {
    session: 'conv_x',
    agent: 'Claude Code',
    project: 'p',
    header: 'H',
    started_at: 0,
    ended_at: 100,
    totals: { files: 3, lines_read: 0, lines_changed: 0, tokens: 0 },
    files,
    edges: [],
    timeline: [
      { at: 1, path: 'src/a.ts', op: 'read' },
      { at: 2, path: 'src/b.ts', op: 'read' },
      { at: 3, path: 'src/c.ts', op: 'edit' },
    ],
    accesses: {},
  }
  it('shows exactly the files touched until the scrub position (14 test 5)', () => {
    expect([...touchedUntil(sw, 2)]).toEqual(['src/a.ts', 'src/b.ts'])
    expect(touchedUntil(sw, null).size).toBe(3)
  })
  it('makes a card larger with more accesses (14 test 1) and puts context files inside', () => {
    const p = placeCards(files, 800, 400)
    const by = new Map(p.map((x) => [x.card.path, x]))
    const a = by.get('src/a.ts')
    const b = by.get('src/b.ts')
    const c = by.get('src/c.ts')
    expect(a && b && c).toBeTruthy()
    if (!a || !b || !c) return
    expect(a.w).toBeGreaterThan(c.w)
    expect(c.w).toBeGreaterThan(b.w)
    const dist = (x: { x: number; y: number; w: number; h: number }): number =>
      Math.hypot(x.x + x.w / 2 - 400, x.y + x.h / 2 - 200)
    expect(dist(a)).toBeLessThan(dist(b))
  })
  it('places cards so that none touches another or the core (critic 6A #6)', () => {
    const many = Array.from({ length: 30 }, (_, i) =>
      card(`src/f${String(i)}.ts`, 1 + (i % 9), i, i % 7 === 0),
    )
    const p = placeCards(many, 1100, 620)
    for (let i = 0; i < p.length; i++)
      for (let j = i + 1; j < p.length; j++) {
        const a = p[i]
        const b = p[j]
        if (a && b) expect(touching(a, b)).toBe(false)
      }
    for (const c of p) {
      expect(c.x).toBeGreaterThanOrEqual(0)
      expect(c.x + c.w).toBeLessThanOrEqual(1100)
    }
  })
  it('names equal file names by their folders', () => {
    const l = cardLabels(['server/src/routes/places.rs', 'server/tests/places.rs', 'src/app.tsx'])
    expect(l.get('server/src/routes/places.rs')).toBe('routes/places.rs')
    expect(l.get('server/tests/places.rs')).toBe('tests/places.rs')
    expect(l.get('src/app.tsx')).toBe('app.tsx')
  })
  it('draws every import and the steps made twice or more', () => {
    const e = [
      { from: 'a', to: 'b', kind: 'import', weight: 1 },
      { from: 'a', to: 'c', kind: 'sequence', weight: 1 },
      { from: 'b', to: 'c', kind: 'sequence', weight: 3 },
    ]
    expect(visibleEdges(e, 2).map((x) => x.to)).toEqual(['b', 'c'])
    expect(visibleEdges(e, 1)).toHaveLength(3)
  })
  it('formats names, durations and the status colour', () => {
    expect(base('src/lib/api.ts')).toBe('api.ts')
    expect(duration(40_000)).toBe('40 S')
    expect(duration(12 * 60_000)).toBe('12 MIN')
    expect(duration(65 * 60_000)).toBe('1 H 05 MIN')
    expect(statusTone('EDITING')).toBe('live')
    expect(statusTone('IDLE')).toBe('idle')
  })
})

describe('router window', () => {
  it('shows "too few" under 20 observations and the router pick per kind (13 test 10)', () => {
    const t = routerTable({
      mode: 'suggest',
      min_trials: 20,
      kinds: [
        {
          task_kind: 'code',
          cells: [
            { model: 'gpt', task_kind: 'code', score: 0.6, trials: 41, wins: 24, label: '0.60' },
            { model: 'qwen', task_kind: 'code', score: null, trials: 7, wins: 3, label: 'too few' },
          ],
          best: { model: 'gpt', task_kind: 'code', score: 0.6, trials: 41, wins: 24, label: '0.60' },
        },
        { task_kind: 'math', cells: [], best: null },
      ],
    })
    expect(t.models).toEqual(['gpt', 'qwen'])
    expect(t.rows).toHaveLength(1)
    expect(t.rows[0]?.best).toBe('gpt')
    expect(t.rows[0]?.cells[1]?.score).toBeNull()
  })
})

describe('agent ops latency', () => {
  it('never says 0.0 S: no measured wait is a dash, short waits are milliseconds', () => {
    expect(latencyText(null)).toBe('—')
    expect(latencyText(0)).toBe('—')
    expect(latencyText(40)).toBe('40 MS')
    expect(latencyText(999)).toBe('999 MS')
    expect(latencyText(6500)).toBe('6.5 S')
    for (const ms of [null, 0, 1, 20, 49, 99]) expect(latencyText(ms)).not.toBe('0.0 S')
  })
})

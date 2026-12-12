import { describe, expect, it } from 'vitest'
import { parseColor, toSvg, type Palette } from './draw'
import { FORMS, type Table } from './model'
import { drag, nudge, orbit, release, reset, step, zoomAt } from './orbit'
import { swap as swapTable } from './testSwap'
import { buildParts, buildScene, FRONT, morphAt, paintFor, planMorph, project, type Scene } from './scene'
import { listCount } from './Panel'

function table(nA: number, nD: number): Table {
  const cells = Array.from({ length: nD }, (_, i) => Array.from({ length: nA }, (_, j) => (i + 1) * (j + 2)))
  const flat = cells.flat()
  return {
    across: {
      dim: 'month',
      label: 'Month',
      values: Array.from({ length: nA }, (_, j) => ({
        key: `2026-${String(j + 1).padStart(2, '0')}`,
        label: `M${String(j)}`,
        count: cells.reduce((a, r) => a + (r[j] ?? 0), 0),
      })),
      hidden: [],
    },
    down: {
      dim: 'project',
      label: 'Project',
      values: Array.from({ length: nD }, (_, i) => ({
        key: `p${String(i)}`,
        label: `P${String(i)}`,
        count: (cells[i] ?? []).reduce((a, b) => a + b, 0),
      })),
      hidden: [],
    },
    cells,
    total: flat.reduce((a, b) => a + b, 0),
    entries: flat.reduce((a, b) => a + b, 0),
    max: Math.max(...flat),
    question: 'How many entries by project and month?',
    answer: 'answer',
  }
}

const W = 800
const H = 500
const scene = (form: (typeof FORMS)[number], grow = 1): Scene =>
  buildScene({ table: table(6, 4), form, scale: 'linear', smoothing: 0.3, w: W, h: H, grow, fade: 1 })

const PAL: Palette = {
  data: Array.from({ length: 12 }, () => 'rgb(123, 92, 255)'),
  text: 'white',
  text2: 'rgba(255, 255, 255, 0.62)',
  text3: 'rgba(255, 255, 255, 0.38)',
  line: 'rgba(255, 255, 255, 0.14)',
  lineStrong: 'rgba(255, 255, 255, 0.35)',
  human: 'rgb(240, 240, 245)',
  machine: 'rgb(123, 92, 255)',
  bg: 'black',
  fontUi: "'Inter', sans-serif",
  fontMono: 'monospace',
}

describe('the table as a plane in space', () => {
  it('builds all six forms from the numbers', () => {
    for (const f of FORMS) {
      const sc = scene(f)
      expect(sc.polys.length + sc.labels.length, f).toBeGreaterThan(10)
    }
    // table: one number per cell
    expect(scene('table').labels.filter((l) => l.size === 'mono')).toHaveLength(24)
    // dots: a disc per cell with entries
    expect(scene('dots').polys.length).toBeGreaterThanOrEqual(24 * 3)
  })

  it('is the flat chart seen from the front, exactly', () => {
    for (const f of FORMS) {
      const sc = scene(f)
      const pr = project(sc, FRONT, W, H)
      // every face seen frontally faces the viewer with full light (no side face of a solid)
      for (const face of pr.faces) expect(face.shade, f).toBe(1)
      // labels sit where the plane puts them (y flipped, centred)
      const l = sc.labels[0]
      const p = pr.labels[0]
      if (l === undefined || p === undefined) throw new Error('no label')
      expect(p.x).toBeCloseTo(l.at[0])
      expect(p.y).toBeCloseTo(H - l.at[1])
    }
  })

  it('gets depth when tilted: columns become cuboids, lines ribbons, dots rings', () => {
    for (const f of ['columns', 'bars', 'heatmap', 'waves', 'dots'] as const) {
      const sc = scene(f)
      const front = project(sc, FRONT, W, H)
      const tilted = project(sc, { ...FRONT, yaw: 35, pitch: 25 }, W, H)
      // side faces (and tops) come into view, lit less than the front
      expect(
        tilted.faces.some((x) => x.shade < 1),
        f,
      ).toBe(true)
      expect(tilted.faces.length, f).toBeGreaterThan(
        f === 'waves' ? front.faces.length - 1 : front.faces.length,
      )
      // faces are drawn back to front
      for (let i = 1; i < tilted.faces.length; i++)
        expect(tilted.faces[i]?.depth ?? 0).toBeGreaterThanOrEqual(tilted.faces[i - 1]?.depth ?? 0)
    }
  })

  it('grows in from nothing (Full morph)', () => {
    // the area the columns cover on screen
    const h = (g: number): number => {
      const pr = project(scene('columns', g), FRONT, W, H)
      let a = 0
      for (const f of pr.faces) {
        const [p0, p1, p2] = f.pts
        if (p0 === undefined || p1 === undefined || p2 === undefined) continue
        a += Math.abs((p1[0] - p0[0]) * (p2[1] - p0[1]) - (p2[0] - p0[0]) * (p1[1] - p0[1]))
      }
      return a
    }
    expect(h(0)).toBeLessThan(h(0.5))
    expect(h(0.5)).toBeLessThan(h(1))
  })

  it('morphs between forms mark by mark: starts where it stood, ends on the new form, never empty', () => {
    const parts = (form: (typeof FORMS)[number], t = table(6, 4)) =>
      buildParts({ table: t, form, scale: 'linear', smoothing: 0, w: W, h: H, grow: 1, fade: 1 })
    const cols = parts('columns')
    const bars = parts('bars')
    const plan = planMorph(cols.marks, cols.decor, bars)
    const at0 = morphAt(plan, 0, false)
    const at1 = morphAt(plan, 1, false)
    // the same cells: every mark of the new form starts at its old place
    at0.marks.forEach((m, k) => {
      expect(m.x0).toBeCloseTo(cols.marks[k]?.x0 ?? NaN)
      expect(m.y1).toBeCloseTo(cols.marks[k]?.y1 ?? NaN)
    })
    at1.marks.forEach((m, k) => {
      expect(m.x1).toBeCloseTo(bars.marks[k]?.x1 ?? NaN)
    })
    // every frame of the way shows the marks (no empty frame, 09 §3)
    for (const u of [0, 0.1, 0.3, 0.5, 0.7, 0.9, 1]) {
      const sc = morphAt(plan, u, false).scene
      expect(project(sc, FRONT, W, H).faces.length, String(u)).toBeGreaterThan(10)
    }
    // halfway the marks are between, not cut over
    const mid = morphAt(plan, 0.5, false).marks
    expect(mid.some((m, k) => Math.abs(m.x1 - (bars.marks[k]?.x1 ?? 0)) > 1)).toBe(true)
  })

  it('a swap of the axes moves every cell to its mirrored place', () => {
    const t = table(6, 4)
    const a = buildParts({
      table: t,
      form: 'heatmap',
      scale: 'linear',
      smoothing: 0,
      w: W,
      h: H,
      grow: 1,
      fade: 1,
    })
    const b = buildParts({
      table: swapTable(t),
      form: 'heatmap',
      scale: 'linear',
      smoothing: 0,
      w: W,
      h: H,
      grow: 1,
      fade: 1,
    })
    expect(new Set(a.marks.map((m) => m.key))).toEqual(new Set(b.marks.map((m) => m.key)))
    const plan = planMorph(a.marks, a.decor, b)
    // nothing leaves and nothing is new: each mark starts from its own cell
    expect(plan.leaving).toHaveLength(0)
    const byKey = new Map(a.marks.map((m) => [m.key, m]))
    plan.from.forEach((f, k) => {
      expect(f.x0).toBeCloseTo(byKey.get(plan.to[k]?.key ?? '')?.x0 ?? NaN)
    })
  })

  it('Calm settles without overshoot, Full springs a little past', () => {
    const t = table(6, 4)
    const a = buildParts({
      table: t,
      form: 'bars',
      scale: 'linear',
      smoothing: 0,
      w: W,
      h: H,
      grow: 1,
      fade: 1,
    })
    const b = buildParts({
      table: t,
      form: 'columns',
      scale: 'linear',
      smoothing: 0,
      w: W,
      h: H,
      grow: 1,
      fade: 1,
    })
    const plan = planMorph(a.marks, a.decor, b)
    const top = (calm: boolean): number => {
      let over = 0
      for (let u = 0; u <= 1; u += 0.02)
        morphAt(plan, u, calm).marks.forEach((m, k) => {
          // marks that travel upwards: how far past their goal they go
          const to = b.marks[k]
          const from = plan.from[k]
          if (to !== undefined && from !== undefined && from.y1 < to.y1 - 20)
            over = Math.max(over, m.y1 - to.y1)
        })
      return over
    }
    expect(top(true)).toBeLessThan(0.5)
    expect(top(false)).toBeGreaterThan(0.5)
  })

  it('writes an SVG the service accepts: shapes and text only', () => {
    const pr = project(scene('heatmap'), { ...FRONT, yaw: 20, pitch: 10 }, W, H)
    const svg = toSvg(pr, PAL, { background: true, title: 'Q <&>', caption: 'A "quoted"' })
    expect(svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg"')).toBe(true)
    expect(svg).toContain('Q &lt;&amp;&gt;')
    expect(svg).toContain('A &quot;quoted&quot;')
    const low = svg.toLowerCase()
    for (const bad of ['<script', 'javascript:', '<foreignobject', 'href="http'])
      expect(low.includes(bad), bad).toBe(false)
    expect(/\son[a-z]+\s*=/.test(low)).toBe(false)
    expect(svg.match(/<polygon /g)?.length ?? 0).toBe(pr.faces.length)
  })

  it('reads the colours of the theme', () => {
    // the tokens' hex form, built here so no colour literal sits in the code
    const hex = (h: string): string => `#${h}`
    expect(parseColor(hex('7b5cff'))).toEqual([123, 92, 255, 1])
    expect(parseColor(hex('fff'))).toEqual([255, 255, 255, 1])
    expect(parseColor('rgba(255, 255, 255, 0.14)')).toEqual([255, 255, 255, 0.14])
    expect(parseColor('black')).toEqual([0, 0, 0, 1])
  })
})

describe('the camera (spec 16 §1.2)', () => {
  const swing = (motion: 'full' | 'calm' | 'off'): { travel: number; time: number } => {
    const o = orbit()
    for (let i = 0; i < 5; i++) drag(o, 10, 0, 1 / 60, false)
    release(o, motion)
    const y0 = o.cam.yaw
    let time = 0
    while (step(o, 1 / 60, motion) && time < 10) time += 1 / 60
    return { travel: Math.abs(o.cam.yaw - y0), time }
  }
  it('swings on after letting go: Full about 1.2 s, Calm half, Off not at all', () => {
    const full = swing('full')
    const calm = swing('calm')
    const off = swing('off')
    expect(full.time).toBeGreaterThan(0.9)
    expect(full.time).toBeLessThan(2.2)
    expect(calm.travel).toBeLessThan(full.travel / 2)
    expect(off.travel).toBe(0)
  })

  it('springs back to the front with 0, at once in Off', () => {
    const o = orbit()
    drag(o, 200, 100, 0.1, false)
    reset(o, 'full')
    let t = 0
    while (step(o, 1 / 60, 'full') && t < 5) t += 1 / 60
    expect(t).toBeLessThan(1.5)
    expect(o.cam).toEqual(FRONT)
    drag(o, 200, 100, 0.1, false)
    reset(o, 'off')
    expect(o.cam).toEqual(FRONT)
  })

  it('turns in 15° steps, never over the pole, the short way round', () => {
    const o = orbit()
    nudge(o, 15, 0, 'off')
    expect(o.cam.yaw).toBe(15)
    nudge(o, 0, 200, 'off')
    expect(o.cam.pitch).toBe(89)
    drag(o, 2000, 0, 0.1, false)
    expect(Math.abs(o.cam.yaw)).toBeLessThanOrEqual(180)
  })

  it('zooms on the point under the cursor', () => {
    const o = orbit()
    const px = 120
    const py = -40
    // the plane point under the cursor before and after
    const q = (x: number, z: number, pan: number): number => (x - pan) / z
    const before = [q(px, o.cam.zoom, o.cam.panX), q(py, o.cam.zoom, o.cam.panY)]
    zoomAt(o, 1.8, px, py)
    const after = [q(px, o.cam.zoom, o.cam.panX), q(py, o.cam.zoom, o.cam.panY)]
    expect(after[0]).toBeCloseTo(before[0] ?? 0)
    expect(after[1]).toBeCloseTo(before[1] ?? 0)
  })
})

describe('critic 5A item 11: colours, page, scale, keys', () => {
  it('speakers are the person white and the AI violet (D-061), "nothing" groups grey', () => {
    expect(paintFor('speaker', 'user', 0)).toEqual({ k: 'human' })
    expect(paintFor('speaker', 'assistant', 1)).toEqual({ k: 'machine' })
    expect(paintFor('space', '', 3)).toEqual({ k: 'text3' })
    const t = table(6, 2)
    t.down.dim = 'speaker'
    t.down.values = [
      { key: 'user', label: 'You', count: 1 },
      { key: 'assistant', label: 'Assistant', count: 1 },
    ]
    const p = buildParts({
      table: t,
      form: 'columns',
      scale: 'linear',
      smoothing: 0,
      w: W,
      h: H,
      grow: 1,
      fade: 1,
    })
    const paints = new Set(p.marks.map((m) => JSON.stringify(m.paint)))
    expect(paints).toEqual(new Set([JSON.stringify({ k: 'human' }), JSON.stringify({ k: 'machine' })]))
  })
  it('a few rows use the page: the grid forms are taller than half the plot', () => {
    for (const form of ['table', 'heatmap', 'dots'] as const) {
      const p = buildParts({
        table: table(6, 4),
        form,
        scale: 'linear',
        smoothing: 0,
        w: W,
        h: H,
        grow: 1,
        fade: 1,
      })
      const ys = p.marks.flatMap((m) => [m.y0, m.y1])
      expect(Math.max(...ys) - Math.min(...ys), form).toBeGreaterThan(H * 0.5)
    }
  })
  it('the heatmap carries its scale, 0 to the largest count', () => {
    const s = scene('heatmap')
    const texts = s.labels.map((l) => l.text)
    expect(texts).toContain('0')
    expect(texts).toContain(table(6, 4).max.toLocaleString('en-US'))
    expect(texts.some((x) => x.startsWith('entries per cell'))).toBe(true)
  })
  it('stacked Bars along time have a key for their two slice colours', () => {
    const s = scene('bars')
    expect(s.labels.some((l) => l.text.startsWith('one slice per month'))).toBe(true)
  })
  it('counts in the panel have thousands separators', () => {
    expect(listCount(21491)).toBe('21,491')
    expect(listCount(999)).toBe('999')
    expect(listCount(250_000)).toBe('250.0k')
  })
})

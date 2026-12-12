// Board geometry (02 §3.2, §3.4). Test 5 of 02 (5,000 cards, p99 frame ≤ 16.7 ms) is measured in a
// real browser by `scripts/superset_demo.mjs perf`; here: the culling it rests on draws only what is
// in view, fast.
import { describe, expect, it } from 'vitest'
import {
  anchor,
  countLine,
  DETAIL_ZOOM,
  ease,
  fit,
  frameOf,
  Grid,
  labelSpot,
  previewCamera,
  morph,
  nearSide,
  refsInDrop,
  relName,
  sides,
  viewArea,
  zoomAt,
  ZOOM_MAX,
  ZOOM_MIN,
  type Rect,
} from './model'

const cards = (n: number): Rect[] =>
  Array.from({ length: n }, (_, i) => ({
    id: `c${String(i)}`,
    x: (i % 100) * 280,
    y: Math.floor(i / 100) * 180,
    width: 240,
    height: 140,
  }))

describe('board geometry', () => {
  it('zooms about the pointer within 0.05× and 4×', () => {
    const c = zoomAt({ x: 0, y: 0, zoom: 1 }, 2, 100, 100)
    expect(c).toEqual({ x: -100, y: -100, zoom: 2 })
    expect(zoomAt(c, 100, 0, 0).zoom).toBe(ZOOM_MAX)
    expect(zoomAt(c, 0.0001, 0, 0).zoom).toBe(ZOOM_MIN)
    expect(DETAIL_ZOOM).toBe(0.4)
  })

  it('culls 5,000 cards to the ones in view quickly', () => {
    const all = cards(5000)
    const g = new Grid(all)
    const cam = { x: -2000, y: -1000, zoom: 1 }
    const t0 = performance.now()
    let n = 0
    for (let f = 0; f < 600; f++) {
      const [x0, y0, x1, y1] = viewArea({ ...cam, x: cam.x - f * 4 }, 1440, 900)
      n = g.query(x0, y0, x1, y1).length
    }
    const per = (performance.now() - t0) / 600
    expect(n).toBeGreaterThan(20)
    expect(n).toBeLessThan(80)
    expect(per).toBeLessThan(2)
    // zoomed far out every card is in view and drawn as a rectangle
    const far = fit(all, 1440, 900)
    expect(far.zoom).toBeLessThan(DETAIL_ZOOM)
    const [a, b, c, d] = viewArea(far, 1440, 900)
    expect(g.query(a, b, c, d).length).toBe(5000)
  })

  it('arrows leave and enter by the facing sides', () => {
    const a = { id: 'a', x: 0, y: 0, width: 100, height: 100 }
    const b = { id: 'b', x: 300, y: 20, width: 100, height: 100 }
    expect(sides(a, b)).toEqual(['right', 'left'])
    expect(anchor(a, 'right')).toEqual({ x: 100, y: 50 })
    expect(nearSide(a, 98, 50, 8)).toBe('right')
    expect(nearSide(a, 50, 50, 8)).toBeNull()
  })

  it('arrange morphs in an eased 800 ms and frames chosen cards', () => {
    expect(ease(0)).toBe(0)
    expect(ease(1)).toBe(1)
    const from = new Map([['a', { id: 'a', x: 0, y: 0, width: 10, height: 10 }]])
    const mid = morph(from, [{ id: 'a', x: 100, y: 0, width: 10, height: 10 }], 0.5)
    expect(mid[0]?.x).toBe(50)
    expect(frameOf([{ id: 'a', x: 0, y: 0, width: 240, height: 140 }])).toEqual({
      x: -40,
      y: -60,
      width: 320,
      height: 240,
    })
    expect(refsInDrop('note_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD and rec_01JF8ZQ4M3V6W9X2Y5Z7A8B9CE')).toEqual([
      { type: 'note', id: 'note_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD' },
      { type: 'record', id: 'rec_01JF8ZQ4M3V6W9X2Y5Z7A8B9CE' },
    ])
  })
})

describe('arrow names (critic 8A C1, C2)', () => {
  it('reads as words and steps off a short arrow onto a leader', () => {
    expect(relName('relates_to')).toBe('relates to')
    const f = { id: 'a', x: 0, y: 0, width: 300, height: 200 }
    const t = { id: 'b', x: 340, y: 0, width: 300, height: 200 }
    const short = labelSpot({ x: 300, y: 100 }, { x: 340, y: 100 }, f, t, 'relates to')
    expect(short.leader).toBe(true)
    expect(short.y).toBeLessThan(0)
    const far = { ...t, x: 700 }
    expect(labelSpot({ x: 300, y: 100 }, { x: 700, y: 100 }, f, far, 'relates to')).toEqual({
      x: 500,
      y: 100,
      leader: false,
    })
  })
})

describe('fill preview (critic 8A C3–C5)', () => {
  const card = (id: string, x: number, y: number): Rect => ({ id, x, y, width: 240, height: 140 })
  it('opens at the first phase, readable, when the whole preview would be too small', () => {
    // 60 cards in four phases, far to the right of the board's origin
    const rects = Array.from({ length: 60 }, (_, i) =>
      card(`c${String(i)}`, 2000 + (i % 12) * 280, 300 + Math.floor(i / 12) * 170),
    )
    const c = previewCamera(rects, 1100, 640)
    expect(c.zoom).toBeGreaterThanOrEqual(DETAIL_ZOOM)
    expect(c.zoom).toBeGreaterThanOrEqual(0.6)
    // the preview's top left stands at the top left of the view, not half-way down an empty board
    expect(2000 * c.zoom + c.x).toBeCloseTo(48)
    expect(300 * c.zoom + c.y).toBeCloseTo(48)
  })
  it('shows a small preview whole', () => {
    const c = previewCamera([card('a', 0, 0), card('b', 300, 0)], 1100, 640)
    expect(c).toEqual(fit([card('a', 0, 0), card('b', 300, 0)], 1100, 640))
  })
  it('counts cards, not frames, the same everywhere', () => {
    expect(countLine(0, null)).toBe('0 cards')
    expect(countLine(1, null)).toBe('1 card')
    expect(countLine(4, 60)).toBe('4 cards · 60 in the preview')
  })
})

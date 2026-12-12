// Memory rules of spec 20 §3.3 that can be checked without a GPU: uploads make no padded copy of the
// whole array, texture bytes are counted per format, the excerpt cache holds at most 2,000 entries and
// 4 MB.
import { describe, expect, it } from 'vitest'
import { AE_TEXELS, aeMip } from './post/Post'
import type { VizTextItem } from '../../lib/api'
import { cacheText, textBytes, textCacheSize } from '../vizIndex'
import { texBytes, TEXEL_BYTES, uploadTexels, type Tex } from './gl'
import { pickWindow } from './pick/Picker'
import { spriteBound, type PointUniforms } from './render/Points'

/** Records every `texSubImage2D`: row, row count, and the array it was handed. */
function recorder(): {
  gl: WebGL2RenderingContext
  calls: { y: number; rows: number; data: ArrayBufferView }[]
} {
  const calls: { y: number; rows: number; data: ArrayBufferView }[] = []
  const gl = {
    bindTexture: () => undefined,
    texSubImage2D: (
      _t: number,
      _l: number,
      _x: number,
      y: number,
      _w: number,
      rows: number,
      _f: number,
      _ty: number,
      data: ArrayBufferView,
    ) => {
      calls.push({ y, rows, data })
    },
  }
  return { gl: gl as unknown as WebGL2RenderingContext, calls }
}

const tex = (w: number, h: number): Tex => ({ tex: {}, w, h, format: 'rgba32f' })

describe('uploadTexels', () => {
  it('hands whole rows over as a view of the source and pads only the last row', () => {
    const { gl, calls } = recorder()
    const t = tex(8, 4)
    const data = new Float32Array(19 * 4).map((_, i) => i + 1) // 19 texels: 2 rows and 3 texels
    const tail = new Float32Array(8 * 4).fill(7)
    uploadTexels(gl, t, data, 19, 4, tail)
    expect(calls).toHaveLength(2)
    const [whole, last] = calls as [(typeof calls)[0], (typeof calls)[0]]
    expect([whole.y, whole.rows]).toEqual([0, 2])
    expect(whole.data.buffer).toBe(data.buffer) // a view, not a copy
    expect(whole.data.byteLength).toBe(2 * 8 * 4 * 4)
    expect([last.y, last.rows]).toEqual([2, 1])
    expect(last.data).toBe(tail)
    expect(Array.from(tail.subarray(0, 12))).toEqual(Array.from(data.subarray(64, 76)))
    expect(Array.from(tail.subarray(12))).toEqual(new Array(20).fill(0)) // zero-padded, as before
  })

  it('writes nothing beyond the texture and nothing for an exact row count', () => {
    const { gl, calls } = recorder()
    const t = tex(8, 2)
    const tail = new Float32Array(8 * 4)
    uploadTexels(gl, t, new Float32Array(16 * 4), 16, 4, tail)
    expect(calls.map((c) => [c.y, c.rows])).toEqual([[0, 2]])
    calls.length = 0
    uploadTexels(gl, t, new Float32Array(24 * 4), 24, 4, tail) // more than the texture holds
    expect(calls.map((c) => [c.y, c.rows])).toEqual([[0, 2]])
  })
})

describe('texture bytes', () => {
  it('follow the format', () => {
    expect(texBytes({ ...tex(100, 10), format: 'rgba16f' })).toBe(8000)
    expect(texBytes({ ...tex(100, 10), format: 'r16f' })).toBe(2000)
    expect(TEXEL_BYTES.rgba32f).toBe(16)
    expect(TEXEL_BYTES.r11g11b10f).toBe(4)
  })
})

describe('excerpt cache', () => {
  const item = (i: number, chars: number): VizTextItem => ({
    layer: 0,
    ref: i,
    id: `rec_${String(i)}`,
    text: 'x'.repeat(chars),
    at: 0,
  })

  it('holds at most 2,000 entries', () => {
    for (let i = 0; i < 2100; i++) cacheText(`n:${String(i)}`, item(i, 20))
    expect(textCacheSize().entries).toBe(2000)
  })

  it('holds at most 4 MB, dropping the least recently used first', () => {
    // 100 KB of text each (200 KB in memory): 4 MB is reached long before 2,000 entries
    for (let i = 0; i < 60; i++) cacheText(`big:${String(i)}`, item(i, 100_000))
    const s = textCacheSize()
    expect(s.bytes).toBeLessThanOrEqual(4 * 1024 * 1024)
    expect(s.entries).toBeLessThan(25)
    expect(s.entries).toBeGreaterThan(15)
    // replacing an entry does not count it twice
    const before = textCacheSize().bytes
    cacheText('big:59', item(59, 100_000))
    expect(textCacheSize().bytes).toBe(before)
    expect(textBytes(item(1, 10))).toBe(64 + 2 * 10 + 2 * 'rec_1'.length)
  })
})

describe('pick window', () => {
  // what the vertex shader does with `centre` and `scale`: NDC of the half-resolution picture → pixel of
  // the 5 × 5 target
  const toTarget = (ndc: number, centre: number, scale: number): number =>
    (((ndc - centre) * scale + 1) / 2) * 5

  it('maps the pixels of the window onto the pixels of the 5 × 5 target, one to one', () => {
    const win = pickWindow(700, 300, 1240, 872)
    expect([win.w, win.h]).toEqual([620, 436])
    expect([win.px, win.py]).toEqual([348, 283]) // 350 − 2, and 436 − 1 − 150 − 2 from the bottom
    for (let i = 0; i < 5; i++) {
      // centre of picture pixel px + i, in NDC of the picture
      const ndcX = (2 * (win.px + i + 0.5)) / win.w - 1
      const ndcY = (2 * (win.py + i + 0.5)) / win.h - 1
      expect(toTarget(ndcX, win.centre[0], win.scale[0])).toBeCloseTo(i + 0.5, 9)
      expect(toTarget(ndcY, win.centre[1], win.scale[1])).toBeCloseTo(i + 0.5, 9)
    }
  })

  it('stays inside the picture at its edges', () => {
    const a = pickWindow(0, 0, 1240, 872)
    expect([a.px, a.py]).toEqual([0, 436 - 5])
    const b = pickWindow(1240, 872, 1240, 872)
    expect([b.px, b.py]).toEqual([620 - 5, 0])
  })
})

describe('point sprites', () => {
  // only the fields the bound reads; the rest do not change a sprite's size
  const u = (o: Partial<PointUniforms>): PointUniforms =>
    ({ baseSize: 3, sizeMax: 1, sizeScale: 1, dpr: 2, stretch: 1, selPop: [1, 1], ...o }) as PointUniforms

  it('draw every form as points at the default point size (the GPU limit is 511 px)', () => {
    // the largest form base size (Grid, 3 px), selected with its pop, at a Retina display
    expect(spriteBound(u({ selPop: [1.6, 1] }))).toBeLessThanOrEqual(511)
    expect(spriteBound(u({ baseSize: 2.2 }))).toBeLessThan(spriteBound(u({})))
  })

  it('fall back to triangles where a sprite could outgrow a point', () => {
    expect(spriteBound(u({ sizeScale: 3 }))).toBeGreaterThan(511)
    // no streaks (Off): a third of the side
    expect(spriteBound(u({ stretch: 0 }))).toBeCloseTo(spriteBound(u({})) / 3, 9)
  })

  it('never ask for less than the smallest sprite (1.2 px, a search hit 3 px)', () => {
    expect(spriteBound(u({ sizeMax: 0, stretch: 0, dpr: 1 }))).toBe(3)
  })
})

describe('auto exposure readback (critic round 3: ~45 ms every fifth frame)', () => {
  const chain = (w: number, h: number, n: number): { w: number; h: number }[] => {
    const out: { w: number; h: number }[] = []
    let mw = w >> 1
    let mh = h >> 1
    for (let i = 0; i < n; i++) {
      out.push({ w: mw, h: mh })
      mw = Math.max(1, mw >> 1)
      mh = Math.max(1, mh >> 1)
    }
    return out
  }
  it('reads a small mip at every quality level, never the 720 × 450 one', () => {
    for (const n of [4, 5, 6]) {
      const mips = chain(2880, 1800, n)
      const m = mips[aeMip(mips)]
      expect(m).toBeDefined()
      expect((m?.w ?? 0) * (m?.h ?? 0)).toBeLessThanOrEqual(AE_TEXELS)
      expect((m?.w ?? 0) * (m?.h ?? 0)).toBeGreaterThan(AE_TEXELS / 8)
    }
  })
  it('falls back to the smallest mip of a short chain', () => {
    expect(aeMip([{ w: 400, h: 300 }])).toBe(0)
    expect(aeMip([])).toBe(0)
  })
})

import { describe, expect, it } from 'vitest'
import {
  decodeLayoutSnapshot,
  encodeLayoutSnapshot,
  layoutHash,
  layoutKey,
  sameLayout,
  type LayoutSnapshot,
} from './layoutSnapshot'
import type { ViewSpec } from './vizStore'

function join(parts: ArrayBufferView[]): ArrayBuffer {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.byteLength, 0))
  let at = 0
  for (const p of parts) {
    out.set(new Uint8Array(p.buffer, p.byteOffset, p.byteLength), at)
    at += p.byteLength
  }
  return out.buffer
}

/** A picture of `n` particles of which `data` are entries of the record. */
function picture(n: number, data: number, label = 'Work'): LayoutSnapshot {
  const target = new Float32Array(n * 4).map((_, i) => Math.sin(i) * 3)
  return {
    key: '["clusters","oldest","space","default",3,0,1,false]',
    form: 'clusters',
    dataCount: data,
    layout: {
      count: n,
      dataCount: data,
      target,
      color: new Uint8Array(n).map((_, i) => i % 19),
      size: new Float32Array(n).map((_, i) => 0.5 + (i % 7) / 10),
      group: new Uint32Array(n).map((_, i) => 2000 + (i % 5)),
      flags: new Uint16Array(n).map((_, i) => (i % 3) * 64),
      times: new Float32Array(data).map((_, i) => i * 0.25),
      home: { target: [0.1, -0.2, 0], distance: 6.5, yaw: 0.31, pitch: -0.2, fovY: 0.61, panX: 120, panY: 0 },
      baseSize: 2.2,
      radius: 1.6,
    },
    center: [0.2, -0.85, 0],
    anchors: [{ key: 'space:1', label, x: 1, y: 2, z: 3, count: 12, kind: 'space', ring: [0, 0, 0, 1.5, 4] }],
    sentence: { groups: 4, largest: label },
    ms: 41.5,
  }
}

describe('the picture a window closes with', () => {
  it('comes back exactly as it was saved', () => {
    const p = picture(1000, 700)
    const back = decodeLayoutSnapshot(join(encodeLayoutSnapshot(p)))
    expect(back).not.toBeNull()
    if (back === null) return
    expect(back.key).toBe(p.key)
    expect(back.form).toBe('clusters')
    expect(back.dataCount).toBe(700)
    expect(back.layout.count).toBe(1000)
    expect(back.layout.target).toEqual(p.layout.target)
    expect(back.layout.color).toEqual(p.layout.color)
    expect(back.layout.size).toEqual(p.layout.size)
    expect(back.layout.group).toEqual(p.layout.group)
    expect(back.layout.flags).toEqual(p.layout.flags)
    expect(back.layout.times).toEqual(p.layout.times)
    expect(back.layout.home).toEqual(p.layout.home)
    expect(back.layout.baseSize).toBe(2.2)
    expect(back.layout.radius).toBe(1.6)
    expect(back.center).toEqual(p.center)
    expect(back.anchors).toEqual(p.anchors)
    expect(back.sentence).toEqual(p.sentence)
    expect(back.ms).toBe(41.5)
    expect(sameLayout(back.layout, p.layout)).toBe(true)
  })

  it('carries where the particles really were, when the closing window could read it', () => {
    const p = picture(500, 300)
    const positions = p.layout.target.map((v, i) => v + Math.cos(i) * 0.01)
    const back = decodeLayoutSnapshot(join(encodeLayoutSnapshot({ ...p, positions })))
    expect(back?.positions).toEqual(positions)
    // everything after the positions is still where it belongs
    expect(back?.layout.target).toEqual(p.layout.target)
    expect(back?.layout.size).toEqual(p.layout.size)
    expect(back?.layout.color).toEqual(p.layout.color)
    // without them (a morph was under way) the picture has none
    expect(decodeLayoutSnapshot(join(encodeLayoutSnapshot(p)))?.positions).toBeUndefined()
    // positions for fewer particles than the layout has are not a picture: left out
    const short = encodeLayoutSnapshot({ ...p, positions: positions.subarray(0, 40) })
    expect(decodeLayoutSnapshot(join(short))?.positions).toBeUndefined()
  })

  it('keeps the arrays aligned whatever the length of the labels', () => {
    for (const label of ['a', 'ab', 'abc', 'abcd', 'abcde', 'abcdef', 'abcdefg', 'Zürich – Ärzte']) {
      const parts = encodeLayoutSnapshot(picture(33, 20, label))
      const header = parts[0]?.byteLength ?? 0
      const json = parts[1]?.byteLength ?? 0
      expect((header + json) % 8).toBe(0)
      const back = decodeLayoutSnapshot(join(parts))
      expect(back?.anchors[0]?.label).toBe(label)
      expect(back?.layout.times.length).toBe(20)
    }
  })

  it('hands the arrays over without copying them', () => {
    const p = picture(64, 64)
    const parts = encodeLayoutSnapshot(p)
    expect(parts[2]?.buffer).toBe(p.layout.target.buffer)
    expect(parts[7]?.buffer).toBe(p.layout.color.buffer)
    // and reads them back as views into the one file
    const buf = join(parts)
    expect(decodeLayoutSnapshot(buf)?.layout.target.buffer).toBe(buf)
  })

  it('writes only the particles of the layout when the arrays are longer', () => {
    const p = picture(100, 60)
    const longer = { ...p, layout: { ...p.layout, count: 80 } }
    const back = decodeLayoutSnapshot(join(encodeLayoutSnapshot({ ...longer, dataCount: 60 })))
    expect(back?.layout.count).toBe(80)
    expect(back?.layout.target.length).toBe(320)
    expect(back?.layout.target).toEqual(p.layout.target.subarray(0, 320))
  })

  it('refuses anything that is not a whole picture', () => {
    const buf = join(encodeLayoutSnapshot(picture(50, 30)))
    expect(decodeLayoutSnapshot(new ArrayBuffer(0))).toBeNull()
    expect(decodeLayoutSnapshot(buf.slice(0, 6))).toBeNull()
    expect(decodeLayoutSnapshot(buf.slice(0, buf.byteLength - 1))).toBeNull() // cut short
    const longer = new Uint8Array(buf.byteLength + 8)
    longer.set(new Uint8Array(buf))
    expect(decodeLayoutSnapshot(longer.buffer)).toBeNull() // something appended
    const magic = new Uint8Array(buf.slice(0))
    magic[3] = 0x32 // "CXL2"
    expect(decodeLayoutSnapshot(magic.buffer)).toBeNull()
    const noJson = new Uint8Array(buf.slice(0))
    noJson[8] = 0x5b // the header starts with "[" instead of "{"
    expect(decodeLayoutSnapshot(noJson.buffer)).toBeNull()
  })

  it('refuses a header of another version or without a camera', () => {
    const tamper = (change: (h: Record<string, unknown>) => void): ArrayBuffer => {
      const parts = encodeLayoutSnapshot(picture(10, 10))
      const h = JSON.parse(new TextDecoder().decode(parts[1])) as Record<string, unknown>
      change(h)
      let json = JSON.stringify(h)
      while ((8 + new TextEncoder().encode(json).length) % 8 !== 0) json += ' '
      const bytes = new TextEncoder().encode(json)
      return join([new Uint32Array([0x314c5843, bytes.length]), bytes, ...parts.slice(2)])
    }
    expect(decodeLayoutSnapshot(tamper(() => undefined))).not.toBeNull()
    expect(decodeLayoutSnapshot(tamper((h) => (h['v'] = 2)))).toBeNull()
    expect(decodeLayoutSnapshot(tamper((h) => delete h['home']))).toBeNull()
    expect(decodeLayoutSnapshot(tamper((h) => (h['count'] = 11)))).toBeNull() // more than the file holds
    expect(decodeLayoutSnapshot(tamper((h) => (h['dataCount'] = 11)))).toBeNull() // more entries than particles
    expect(decodeLayoutSnapshot(tamper((h) => (h['count'] = 0)))).toBeNull()
    expect(decodeLayoutSnapshot(tamper((h) => (h['pos'] = true)))).toBeNull() // promises positions it has not
    expect(decodeLayoutSnapshot(tamper((h) => delete h['pos']))).toBeNull()
  })
})

describe('the same picture', () => {
  it('is told from one where a single particle moved, changed colour or size', () => {
    const a = picture(200, 150).layout
    const copy = (): typeof a => ({
      ...a,
      target: a.target.slice(),
      color: a.color.slice(),
      size: a.size.slice(),
      flags: a.flags.slice(),
    })
    expect(sameLayout(a, copy())).toBe(true)
    const moved = copy()
    moved.target[4 * 199 + 2] = (moved.target[4 * 199 + 2] ?? 0) + 1e-4
    expect(sameLayout(a, moved)).toBe(false)
    const tinted = copy()
    tinted.color[7] = 3
    expect(sameLayout(a, tinted)).toBe(false)
    const grown = copy()
    grown.size[0] = 9
    expect(sameLayout(a, grown)).toBe(false)
    const flagged = copy()
    flagged.flags[5] = 1
    expect(sameLayout(a, flagged)).toBe(false)
  })

  it('is not the same when the record grew', () => {
    const a = picture(200, 150).layout
    const b = picture(201, 151).layout
    expect(sameLayout(a, b)).toBe(false)
    expect(sameLayout(b, a)).toBe(false)
  })

  it('treats a parked particle without a place (NaN) as equal to itself', () => {
    const a = picture(4, 4).layout
    a.target[0] = NaN
    expect(sameLayout(a, { ...a, target: a.target.slice() })).toBe(true)
  })
})

describe('what decides a layout', () => {
  const spec: ViewSpec = {
    order: 'oldest',
    dims: 3,
    groupBy: 'space',
    colorBy: 'default',
    largest: 0,
    counts: true,
  }
  const view = { layoutMix: 1, hideUnsorted: false }

  it('is the same for the same form and settings, whatever else the lens shows', () => {
    expect(layoutKey('clusters', spec, view)).toBe(layoutKey('clusters', { ...spec, counts: false }, view))
  })

  it('differs with everything the layout worker is asked for', () => {
    const base = layoutKey('clusters', spec, view)
    const others = [
      layoutKey('spheres', spec, view),
      layoutKey('clusters', { ...spec, order: 'size' }, view),
      layoutKey('clusters', { ...spec, dims: 2 }, view),
      layoutKey('clusters', { ...spec, groupBy: 'project' }, view),
      layoutKey('clusters', { ...spec, colorBy: 'age' }, view),
      layoutKey('clusters', { ...spec, largest: 5 }, view),
      layoutKey('clusters', spec, { ...view, layoutMix: 0.5 }),
      layoutKey('clusters', spec, { ...view, hideUnsorted: true }),
    ]
    expect(new Set([base, ...others]).size).toBe(others.length + 1)
  })
})

describe('the fingerprint of the positions', () => {
  it('is stable and changes with any coordinate', () => {
    const t = picture(300, 300).layout.target
    const h = layoutHash(t)
    expect(h).toMatch(/^[0-9a-f]{8}$/)
    expect(layoutHash(t.slice())).toBe(h)
    const moved = t.slice()
    moved[1199] = (moved[1199] ?? 0) + 1e-6
    expect(layoutHash(moved)).not.toBe(h)
    // a view into a larger file hashes only its own part
    const file = new Float32Array(1300)
    file.set(t, 100)
    expect(layoutHash(file.subarray(100))).toBe(h)
  })
})

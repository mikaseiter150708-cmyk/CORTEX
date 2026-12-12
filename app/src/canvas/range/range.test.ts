// The Range views of spec 19 on an invented record: test 2 (treemap areas within 1 % of the counts),
// the field column join, Fields × Time against a reference count (test 6 on the page's side), the
// bridges' evidence at its bridge, the transfer's gap, the lineage boxes by steps back, the plain-words
// answers, and test 9's "rotatable" (depth in 3D, flat in 2D).
import { describe, expect, it } from 'vitest'
import { LAYER, NONE16, type Columns, type VizMeta } from '../data/columns'
import {
  FIELD_PAD,
  TREEMAP,
  bridgesLayout,
  clipWords,
  fieldTime,
  joinFields,
  lineageLayout,
  matrixOf,
  monthOf,
  rangeTreemap,
  squarify,
  transfersLayout,
  type Rect,
} from './layouts'
import type { BridgeData, LineageData, RangeParams, TransferData } from './names'
import { monthName, rangeAnswer } from './text'

const DAY = 86_400_000
/** 1 January 2026, 00:00 UTC */
const T0 = Date.UTC(2026, 0, 1)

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
  t0: T0,
  count: 0,
  records: 0,
  conversations: 0,
  sources: [],
  spaces: [],
  projects: Array.from({ length: 30 }, (_, k) => ({ id: `prj_${String(k)}`, name: `Project ${String(k)}` })),
  speakers: [],
  authors: [],
  kinds: [],
  reactions: [],
  conversation_sizes: [],
}

/** An invented record: 12 fields with 5 … 115 entries each, projects inside, dates over 9 months,
 *  references (num) shuffled against the particle order, a few conversations and non-record layers. */
function world(fields = 12): { c: Columns; bin: ArrayBuffer; fieldOfNum: Map<number, number> } {
  const per = Array.from({ length: fields }, (_, f) => 5 + f * 10)
  const total = per.reduce((a, b) => a + b, 0)
  const n = total + 40 // 40 entries without a field, then 20 notes
  const c = columns(n + 20)
  const fieldOfNum = new Map<number, number>()
  let i = 0
  per.forEach((k, f) => {
    for (let j = 0; j < k; j++) {
      c.layer[i] = LAYER.record
      c.ref[i] = 1000 + ((i * 7919) % 5000) // unique, not in particle order
      c.t[i] = (j * 13 + f * 5) % 270 // nine months
      c.project[i] = j % 3 === 0 ? NONE16 : (f * 2 + (j % 2)) % 30
      c.conversation[i] = f * 100 + (j % 4)
      fieldOfNum.set(c.ref[i] ?? 0, f + 1)
      i++
    }
  })
  for (; i < n; i++) {
    c.layer[i] = LAYER.record
    c.ref[i] = 1000 + ((i * 7919) % 5000)
    c.t[i] = i % 200
  }
  for (; i < n + 20; i++) {
    c.layer[i] = LAYER.note
    c.ref[i] = 90_000 + i
  }
  const nums = [...fieldOfNum.keys()].sort((a, b) => a - b)
  const bin = new ArrayBuffer(nums.length * 8)
  const dv = new DataView(bin)
  nums.forEach((num, k) => {
    dv.setUint32(k * 8, num, true)
    dv.setUint8(k * 8 + 4, fieldOfNum.get(num) ?? 0)
    dv.setUint8(k * 8 + 5, 255)
  })
  return { c, bin, fieldOfNum }
}

const NAMES: Record<number, string> = Object.fromEntries(
  [
    'Software',
    'Finance',
    'Medicine',
    'Writing',
    'Design',
    'Music',
    'Law',
    'Physics',
    'Sport',
    'Gardening',
    'Travel',
    'History',
  ].map((n, k) => [k + 1, n]),
)

function params(p: Partial<RangeParams> = {}): RangeParams {
  return {
    bin: null,
    names: NAMES,
    summary: null,
    bridges: null,
    transfers: null,
    lineage: null,
    zoom: null,
    ...p,
  }
}

const area = (r: Rect): number => (r.x1 - r.x0) * (r.y1 - r.y0)

describe('Range: the treemap (19 test 2)', () => {
  it('squarify fills the rectangle and keeps every area within 1 % of its share', () => {
    const values = [500, 260, 140, 90, 33, 21, 8, 3, 1]
    const rs = squarify(values, TREEMAP)
    const total = values.reduce((a, b) => a + b, 0)
    const A = area(TREEMAP)
    rs.forEach((r, k) => {
      expect(Math.abs(area(r) / A - (values[k] ?? 0) / total)).toBeLessThan(0.01 * ((values[k] ?? 0) / total))
      expect(r.x0).toBeGreaterThanOrEqual(TREEMAP.x0 - 1e-9)
      expect(r.x1).toBeLessThanOrEqual(TREEMAP.x1 + 1e-9)
    })
    expect(rs.reduce((a, r) => a + area(r), 0)).toBeCloseTo(A, 9)
  })

  it('field rectangles ∝ entries, project rectangles ∝ entries inside their field, every entry in its box', () => {
    const { c, bin, fieldOfNum } = world()
    const fc = joinFields(c, bin)
    const out = rangeTreemap(c, META, params({ bin }), fc, false)
    const fields = out.overlay.rects.filter((r) => r.cls === 'field')
    expect(fields.length).toBe(12)
    // reference: count entries per field straight from the invented truth
    const ref = new Map<number, number>()
    for (const f of fieldOfNum.values()) ref.set(f, (ref.get(f) ?? 0) + 1)
    const N = [...ref.values()].reduce((a, b) => a + b, 0)
    const A = area(TREEMAP)
    for (const r of fields) {
      const [x0, y0, x1, y1] = r.r
      const share = (ref.get(r.field ?? 0) ?? 0) / N
      expect(Math.abs(((x1 - x0) * (y1 - y0)) / A - share) / share).toBeLessThan(0.01)
    }
    // inside each field: projects proportional to their entries within the field's inner box
    const groupOf = new Map<number, number[]>()
    for (let i = 0; i < c.n; i++) {
      if ((fc.field[i] ?? 0) === 0) continue
      const l = groupOf.get(fc.field[i] ?? 0) ?? []
      l.push(i)
      groupOf.set(fc.field[i] ?? 0, l)
    }
    for (const r of fields) {
      const [x0, y0, x1, y1] = r.r
      const inner = (x1 - x0 - 2 * FIELD_PAD) * (y1 - y0 - 4 * FIELD_PAD)
      const members = groupOf.get(r.field ?? 0) ?? []
      const projects = out.overlay.rects.filter(
        (q) =>
          q.cls === 'project' &&
          q.r[0] >= x0 - 1e-9 &&
          q.r[2] <= x1 + 1e-9 &&
          q.r[1] >= y0 - 1e-9 &&
          q.r[3] <= y1 + 1e-9,
      )
      const sum = projects.reduce((a, q) => a + (q.r[2] - q.r[0]) * (q.r[3] - q.r[1]), 0)
      expect(Math.abs(sum - inner) / inner).toBeLessThan(1e-6)
      // every member sits inside a project box of its field; counts per box ∝ box area
      for (const q of projects) {
        const inBox = members.filter((i) => {
          const x = out.target[i * 4] ?? 0
          const y = out.target[i * 4 + 1] ?? 0
          return x >= q.r[0] && x <= q.r[2] && y >= q.r[1] && y <= q.r[3]
        }).length
        const a = ((q.r[2] - q.r[0]) * (q.r[3] - q.r[1])) / inner
        expect(Math.abs(a - inBox / members.length)).toBeLessThan(0.01 * Math.max(a, 1e-9) + 1e-9)
      }
    }
    // anchors carry the counts of the reference; unfielded entries and notes are parked
    for (const a of out.anchors.filter((x) => x.kind === 'group'))
      expect(a.count).toBe(ref.get(Number(a.key.slice(1))))
    for (let i = 0; i < c.n; i++) if ((fc.field[i] ?? 0) === 0) expect(out.target[i * 4 + 3]).toBe(0)
  })

  it('names entries without a project once, not in every field (critic p5 item 9)', () => {
    const { c, bin } = world()
    const fc = joinFields(c, bin)
    const out = rangeTreemap(c, META, params({ bin }), fc, false)
    const none = out.anchors.filter((a) => a.label === 'No project')
    // every field holds projectless entries (j % 3 === 0), yet the label stands once
    expect(none.length).toBe(1)
    expect(new Set(out.anchors.map((a) => a.key)).size).toBe(out.anchors.length)
    // every field is named: on its own rectangle, or in the one "+N more" line
    const more = out.anchors.find((a) => a.key === 'more')?.label ?? ''
    for (const name of Object.values(NAMES)) {
      const own = out.anchors.some((a) => a.kind === 'group' && a.label === name)
      expect(own || more.includes(name), name).toBe(true)
    }
  })

  it('a click zooms into one field: its projects fill the picture', () => {
    const { c, bin } = world()
    const fc = joinFields(c, bin)
    const out = rangeTreemap(c, META, params({ bin, zoom: 12 }), fc, false)
    const top = out.overlay.rects.filter((r) => r.cls === 'field')
    const n12 = Array.from(fc.field).filter((f) => f === 12).length
    expect(top.reduce((a, r) => a + (r.r[2] - r.r[0]) * (r.r[3] - r.r[1]), 0)).toBeCloseTo(area(TREEMAP), 9)
    expect(out.anchors.filter((a) => a.kind === 'group').reduce((s, a) => s + a.count, 0)).toBe(n12)
    expect(out.sentence['z']).toBe('History')
  })

  it('3D gives the plane depth to turn; 2D lies flat', () => {
    const { c, bin } = world()
    const fc = joinFields(c, bin)
    const z = (o: ReturnType<typeof rangeTreemap>): number => {
      let m = 0
      for (let i = 0; i < c.n; i++)
        if ((o.target[i * 4 + 3] ?? 0) > 0) m = Math.max(m, Math.abs(o.target[i * 4 + 2] ?? 0))
      return m
    }
    expect(z(rangeTreemap(c, META, params({ bin }), fc, true))).toBeGreaterThan(0.05)
    expect(z(rangeTreemap(c, META, params({ bin }), fc, false))).toBe(0)
  })
})

describe('the field column', () => {
  it('joins records.bin to the particles by reference', () => {
    const { c, bin, fieldOfNum } = world()
    const fc = joinFields(c, bin)
    for (let i = 0; i < c.n; i++) {
      const want = c.layer[i] === LAYER.record ? (fieldOfNum.get(c.ref[i] ?? -1) ?? 0) : 0
      expect(fc.field[i]).toBe(want)
    }
    expect(Array.from(joinFields(c, null).field).every((f) => f === 0)).toBe(true)
  })
})

describe('Fields × Time (19 test 6)', () => {
  it('the matrix equals a reference count by calendar month, and every entry sits in its cell', () => {
    const { c, bin } = world()
    const fc = joinFields(c, bin)
    const mx = matrixOf(c, META, fc)
    expect(mx.unit).toBe('month')
    // reference: by Date, independently of the layout's helpers
    const ref = new Map<string, number>()
    for (let i = 0; i < c.n; i++) {
      const f = fc.field[i] ?? 0
      if (f === 0) continue
      const d = new Date(T0 + (c.t[i] ?? 0) * DAY)
      const k = `${String(f)}:${String(d.getUTCFullYear())}-${String(d.getUTCMonth())}`
      ref.set(k, (ref.get(k) ?? 0) + 1)
    }
    const got = new Map<string, number>()
    for (const r of mx.rows)
      r.counts.forEach((n, b) => {
        if (n === 0) return
        const m = mx.b0 + b
        got.set(`${String(r.field)}:${String(Math.floor(m / 12))}-${String(m % 12)}`, n)
      })
    expect(got).toEqual(ref)
    expect(mx.width).toBe(9)
    const out = fieldTime(c, META, params({ bin }), fc, false)
    expect(out.anchors.filter((a) => a.kind === 'row').map((a) => a.count)).toEqual(
      mx.rows.map((r) => r.total),
    )
    // the busiest cell of the sentence is the reference's maximum
    expect(out.sentence['n']).toBe(Math.max(...ref.values()))
    expect(monthOf(META, 59.5)).toBe(2026 * 12 + 2)
  })

  it('with more fields than rows: counts every field and names the rest below the month labels', () => {
    // the 50,000-entry demo record has 26 fields: the sentence said "16 fields" (the rows shown) while
    // Range said 26, and the "+N more" line met the month labels and was dropped (agent S)
    const { c, bin } = world(20)
    const names = Object.fromEntries(Array.from({ length: 20 }, (_, k) => [k + 1, `Field ${String(k + 1)}`]))
    const fc = joinFields(c, bin)
    const out = fieldTime(c, META, params({ bin, names }), fc, false)
    expect(out.anchors.filter((a) => a.kind === 'row').length).toBe(16)
    expect(out.sentence['rows']).toBe(20)
    const more = out.anchors.find((a) => a.key === 'more')
    expect(more?.label.startsWith('+4 more: ')).toBe(true)
    const months = out.anchors.filter((a) => a.kind !== 'row' && a.key !== 'more' && a.key !== 'bridge-key')
    expect(months.length).toBeGreaterThan(0)
    for (const m of months) expect((more?.y ?? 0) < m.y - 0.15).toBe(true)
    expect(rangeAnswer('fieldtime', out.sentence)).toContain('; 20 fields over ')
  })

  it('marks a bridge between its two rows in its month', () => {
    const { c, bin } = world()
    const fc = joinFields(c, bin)
    const b = bridge(1, 2, Date.UTC(2026, 2, 10))
    const out = fieldTime(c, META, params({ bin, bridges: [b] }), fc, false)
    expect(out.overlay.paths.filter((p) => p.cls === 'marker').length).toBe(1)
    expect(out.overlay.dots.length).toBe(2)
    // the white marker has a key (critic p5 item 9); without bridges there is none
    expect(out.anchors.find((a) => a.key === 'bridge-key')?.label).toBe(
      'White line: a bridge between two fields, in its first month',
    )
    expect(fieldTime(c, META, params({ bin }), fc, false).anchors.some((a) => a.key === 'bridge-key')).toBe(
      false,
    )
  })
})

function ev(num: number, field: number, at: number, text: string) {
  return { record_id: `rec_${String(num)}`, num, field, field_name: NAMES[field] ?? null, text, at }
}

function bridge(fa: number, fb: number, at: number, nums: [number, number] = [1000, 1007]): BridgeData {
  return {
    id: `brg_${String(fa)}_${String(fb)}`,
    object_type: 'note',
    object_id: 'note_x',
    label: `${NAMES[fa] ?? ''} meets ${NAMES[fb] ?? ''}`,
    fields: [fa, fb],
    field_names: [NAMES[fa] ?? '', NAMES[fb] ?? ''],
    strength: 0.8,
    first_at: at,
    evidence: [
      ev(nums[0], fa, at, 'from the first field'),
      ev(nums[1], fb, at + DAY, 'from the second field'),
    ],
  }
}

describe('Bridges', () => {
  it('fields left, bundled lines to the bridges right, evidence at its bridge, sentence from the data', () => {
    const { c, bin } = world()
    const fc = joinFields(c, bin)
    const nums = Array.from(c.ref).filter((_, i) => (fc.field[i] ?? 0) > 0)
    const bs = [
      bridge(8, 2, T0, [nums[0] ?? 0, nums[1] ?? 0]),
      bridge(1, 4, T0 + DAY, [nums[2] ?? 0, nums[3] ?? 0]),
    ]
    bs[1] = { ...(bs[1] as BridgeData), strength: 0.4 }
    const out = bridgesLayout(c, params({ bin, bridges: bs }), fc, false)
    expect(out.anchors.filter((a) => a.kind === 'row').length).toBe(4)
    expect(out.anchors.filter((a) => a.kind === 'bridge').length).toBe(2)
    // one line per field end of every bridge
    expect(out.overlay.paths.filter((p) => p.cls === 'bundle').length).toBe(4)
    const at = out.overlay.dots.find((d) => d.bridge === 0)
    const first = out.overlay.bridges?.[0]
    for (const e of first?.evidence ?? []) {
      const i = Array.from(c.ref).indexOf(e.num)
      expect(
        Math.hypot((out.target[i * 4] ?? 0) - (at?.x ?? 0), (out.target[i * 4 + 1] ?? 0) - (at?.y ?? 0)),
      ).toBeLessThan(0.05)
    }
    expect(rangeAnswer('bridges', out.sentence)).toBe(
      '2 bridges join 4 fields. The strongest, “Physics meets Finance”, links Physics and Finance.',
    )
  })
})

describe('Transfers', () => {
  it('an arc from the early field to the later one, labelled with the gap', () => {
    const { c, bin } = world()
    const fc = joinFields(c, bin)
    const t: TransferData = {
      id: 'trf_1',
      from_field: 8,
      from_name: 'Physics',
      to_field: 2,
      to_name: 'Finance',
      from: ev(c.ref[0] ?? 0, 8, Date.UTC(2026, 0, 15), 'a'),
      to: ev(c.ref[1] ?? 0, 2, Date.UTC(2026, 4, 15), 'b'),
      similarity: 0.86,
      gap_days: 120,
      months: 4,
    }
    const out = transfersLayout(c, META, params({ bin, transfers: [t] }), fc, false)
    expect(out.overlay.paths.filter((p) => p.cls === 'arc').length).toBe(1)
    expect(out.anchors.find((a) => a.key.startsWith('atrf'))?.label).toBe('Physics → Finance · 4 months')
    expect(rangeAnswer('transfers', out.sentence)).toBe(
      'Carried from Physics to Finance after 4 months; 1 transfer, 4.0 months apart on average.',
    )
  })
})

describe('Lineage (19 test 7 on the page)', () => {
  it('boxes right to left by steps back, a link per predecessor, the idea in the column', () => {
    const { c } = world()
    const node = (key: string, depth: number, parents: string[], field: number, num: number | null) => ({
      key,
      kind: key.split(':')[0] ?? 'record',
      label: key,
      text: `text of ${key}`,
      field,
      at: T0 + depth * DAY,
      num,
      depth,
      parents,
    })
    const l: LineageData = {
      root: 'direction:d',
      depth: 3,
      fields: 4,
      nodes: [
        node('direction:d', 0, ['record:c'], 2, null),
        node('record:c', 1, ['record:b'], 2, c.ref[0] ?? null),
        node('record:b', 2, ['record:a'], 3, c.ref[20] ?? null),
        node('record:a', 3, [], 28, c.ref[40] ?? null),
      ],
    }
    const out = lineageLayout(c, params({ lineage: l }), false)
    const boxes = out.overlay.rects
    expect(boxes.map((b) => b.cls)).toEqual(['root', 'box', 'box', 'box'])
    const xs = boxes.map((b) => b.r[0])
    expect(xs).toEqual([...xs].sort((a, b) => b - a)) // older steps further left
    expect(out.overlay.paths.filter((p) => p.cls === 'link').length).toBe(3)
    expect(out.overlay.idea?.text).toBe('text of direction:d')
    expect(out.sentence['d']).toBe(3)
  })
})

describe('plain words', () => {
  it('answer each view', () => {
    expect(monthName('2026-03')).toBe('March 2026')
    expect(rangeAnswer('range', { n: 14, k: 14, z: '', widest: '2026-03' })).toBe(
      'You think across 14 fields. The widest month was March 2026.',
    )
    // Range counts active fields, Fields × Time every field: the difference is said (critic 5A item 7)
    expect(rangeAnswer('range', { n: 15, all: 16, k: 16, z: '', widest: '2026-03' })).toBe(
      'You think across 15 fields (16 with the ones you touch only now and then). The widest month was March 2026.',
    )
    // a quoted title never adds a sentence nor ends the answer in a closing quote and a full stop
    const br = rangeAnswer('bridges', {
      b: 11,
      f: 9,
      fa: 'Software',
      fb: 'Health',
      top: 'Sleep data in the SQLite schema. Then the pager.',
    })
    expect(br).toBe(
      '11 bridges join 9 fields. The strongest, “Sleep data in the SQLite schema”, links Software and Health.',
    )
    const lin = rangeAnswer('lineage', { d: 3, f: 2, root: 'x', first: 'A note. With two sentences!', at: 0 })
    for (const t of [br, lin]) {
      expect(t.endsWith('”.')).toBe(false)
      expect(t.split(/(?<=[.!?])\s/).length).toBeLessThanOrEqual(2)
    }
    expect(rangeAnswer('range', { n: 0 })).toBe(
      'No fields yet. They appear once CORTEX has read your entries.',
    )
    expect(rangeAnswer('bridges', { b: 0 })).toBe(
      'No bridges between fields yet. They appear when one note draws on two fields.',
    )
    expect(
      rangeAnswer('fieldtime', {
        top: 'Software',
        when: 'Mar 2026',
        n: 1234,
        rows: 14,
        cols: 9,
        unit: 'month',
      }),
    ).toBe('Software was busiest in Mar 2026, 1,234 entries; 14 fields over 9 months.')
  })
})

describe('labels as written (critic p5 item 9)', () => {
  it('a long bridge name is cut between words, never inside one', () => {
    const t = 'What did we learn about the SQLite write lock and the queue'
    const c = clipWords(t, 46)
    expect(c.length).toBeLessThanOrEqual(46)
    expect(c.endsWith('…')).toBe(true)
    expect(t.startsWith(c.slice(0, -1))).toBe(true)
    expect(t.charAt(c.length - 1)).toBe(' ')
    expect(clipWords('Short name', 46)).toBe('Short name')
  })
})

describe('spec 19 test 9: every Range view turns with depth (spec 16), lies flat in 2D', () => {
  it('Range, Bridges, Fields × Time, Transfers and Lineage get depth in 3D and none in 2D', () => {
    const { c, bin } = world()
    const fc = joinFields(c, bin)
    const nums = Array.from(c.ref).filter((_, i) => (fc.field[i] ?? 0) > 0)
    const bridges = [
      bridge(8, 2, T0, [nums[0] ?? 0, nums[1] ?? 0]),
      bridge(1, 4, T0 + DAY, [nums[2] ?? 0, nums[3] ?? 0]),
    ]
    const transfers: TransferData[] = [
      {
        id: 'trf_1',
        from_field: 8,
        from_name: 'Physics',
        to_field: 2,
        to_name: 'Finance',
        from: ev(c.ref[0] ?? 0, 8, Date.UTC(2026, 0, 15), 'a'),
        to: ev(c.ref[1] ?? 0, 2, Date.UTC(2026, 4, 15), 'b'),
        similarity: 0.86,
        gap_days: 120,
        months: 4,
      },
    ]
    const node = (key: string, depth: number, parents: string[], field: number, num: number | null) => ({
      key,
      kind: key.split(':')[0] ?? 'record',
      label: key,
      text: key,
      field,
      at: T0 + depth * DAY,
      num,
      depth,
      parents,
    })
    const lineage: LineageData = {
      root: 'direction:d',
      depth: 2,
      fields: 2,
      nodes: [
        node('direction:d', 0, ['record:b'], 2, null),
        node('record:b', 1, ['record:a'], 3, c.ref[20] ?? null),
        node('record:a', 2, [], 4, c.ref[40] ?? null),
      ],
    }
    // the deepest point of the picture: particles that are shown and the overlay's marks
    const depth = (o: {
      target: Float32Array
      overlay: { rects: { r: number[] }[]; paths: { pts: number[] }[] }
    }) => {
      let m = 0
      for (let i = 0; i < c.n; i++)
        if ((o.target[i * 4 + 3] ?? 0) > 0.01) m = Math.max(m, Math.abs(o.target[i * 4 + 2] ?? 0))
      for (const p of o.overlay.paths)
        for (let k = 2; k < p.pts.length; k += 3) m = Math.max(m, Math.abs(p.pts[k] ?? 0))
      for (const r of o.overlay.rects) m = Math.max(m, Math.abs(r.r[4] ?? 0))
      return m
    }
    const views = {
      range: (d: boolean) => rangeTreemap(c, META, params({ bin }), fc, d),
      bridges: (d: boolean) => bridgesLayout(c, params({ bin, bridges }), fc, d),
      fieldtime: (d: boolean) => fieldTime(c, META, params({ bin, bridges }), fc, d),
      transfers: (d: boolean) => transfersLayout(c, META, params({ bin, transfers }), fc, d),
      lineage: (d: boolean) => lineageLayout(c, params({ lineage }), d),
    }
    for (const [name, make] of Object.entries(views)) {
      expect(depth(make(true)), name).toBeGreaterThan(0.02)
      expect(depth(make(false)), name).toBe(0)
    }
  })
})

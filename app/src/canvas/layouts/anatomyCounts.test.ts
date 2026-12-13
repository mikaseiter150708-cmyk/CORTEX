// The brain's region labels count entries, the number Numbers shows (critic 7A round 2: the brain said
// "ATLAS 5" — its five conversations — while Numbers said "atlas 19"; D-119).
import { describe, expect, it } from 'vitest'
import { anatomy, sampleCrown } from './anatomy'
import { LAYER, NONE16, type Columns, type VizMeta } from '../data/columns'

/** 19 originals in project 0 (atlas) from 5 conversations, 6 in project 1 from 1, 2 with no project. */
function record(): { c: Columns; meta: VizMeta } {
  const rows: { layer: number; project: number }[] = [
    ...Array.from({ length: 19 }, () => ({ layer: LAYER.record, project: 0 })),
    ...Array.from({ length: 6 }, () => ({ layer: LAYER.record, project: 1 })),
    ...Array.from({ length: 2 }, () => ({ layer: LAYER.record, project: NONE16 })),
    ...Array.from({ length: 5 }, () => ({ layer: LAYER.conversation, project: 0 })),
    { layer: LAYER.conversation, project: 1 },
    { layer: LAYER.conversation, project: NONE16 },
  ]
  const n = rows.length
  const u16 = (): Uint16Array => new Uint16Array(n).fill(NONE16)
  const c: Columns = {
    n,
    ref: new Float64Array(n),
    layer: Uint8Array.from(rows.map((r) => r.layer)),
    t: Float32Array.from({ length: n }, (_, i) => i),
    hour: new Uint8Array(n),
    weekday: new Uint8Array(n),
    space: u16(),
    project: Uint16Array.from(rows.map((r) => r.project)),
    folder: u16(),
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
    lens: new Float32Array(n * 3).fill(Number.NaN),
    cluster: new Uint16Array(n),
  }
  const meta = {
    version: 1,
    t0: 0,
    count: n,
    records: 27,
    conversations: 7,
    sources: [{ id: 's0', kind: 'claude_code', label: 'Claude Code' }],
    spaces: [],
    projects: [
      { id: 'p0', name: 'atlas' },
      { id: 'p1', name: 'garden-planner' },
    ],
    speakers: [],
    authors: [],
    kinds: [],
    reactions: [],
    conversation_sizes: [],
  } as unknown as VizMeta
  return { c, meta }
}

describe('brain labels count entries (D-119)', () => {
  it('a region says how many originals it holds, as Numbers does, not how many conversations', () => {
    const { c, meta } = record()
    const a = anatomy(c, meta, sampleCrown(256))
    const regions = new Map(a.anchors.filter((x) => x.kind === 'region').map((x) => [x.label, x.count]))
    expect(regions.get('atlas')).toBe(19)
    expect(regions.get('garden-planner')).toBe(6)
    // the conversations with no project: named by their source, without the word "chats"
    expect(regions.get('Claude Code · no project')).toBe(2)
    // the branch counts every original of its source
    expect(a.anchors.find((x) => x.kind === 'branch')?.count).toBe(27)
  })

  it('names the region of every original for the time window (entryGroup), crown points none', () => {
    const { c, meta } = record()
    const a = anatomy(c, meta, sampleCrown(256))
    const eg = a.entryGroup
    expect(eg).toBeDefined()
    const atlas = a.anchors.find((x) => x.label === 'atlas')?.g
    let inAtlas = 0
    for (let i = 0; i < c.n; i++) {
      if (c.layer[i] !== LAYER.record) expect(eg?.[i]).toBe(0xffffffff)
      else if (eg?.[i] === atlas) inAtlas++
    }
    expect(inAtlas).toBe(19)
  })
})

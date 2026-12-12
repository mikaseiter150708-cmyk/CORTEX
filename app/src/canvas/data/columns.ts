// Columnar store of all canvas objects (09 §1.3): parsed from the CXV1 snapshot of the service.
// No text lives here; names of groups come from the dictionary, excerpts on demand.

export interface VizMeta {
  version: number
  t0: number
  count: number
  records: number
  conversations: number
  sources: { id: string; kind: string | null; label: string }[]
  spaces: { id: string; name: string; color: string }[]
  projects: { id: string; name: string }[]
  /** folders the records are filed in (index = the `folder` column); older snapshots have none */
  folders?: { id: string; name: string }[]
  speakers: string[]
  authors: string[]
  kinds: string[]
  reactions: string[]
  conversation_sizes: number[]
}

export interface Columns {
  n: number
  ref: Float64Array // u64 database reference (safe below 2^53)
  layer: Uint8Array
  t: Float32Array // days since t0
  hour: Uint8Array
  weekday: Uint8Array
  space: Uint16Array
  project: Uint16Array
  folder: Uint16Array
  conversation: Uint32Array
  source: Uint8Array
  speaker: Uint8Array
  kind: Uint8Array
  author: Uint8Array
  reaction: Uint8Array
  seal: Uint8Array
  tokens: Uint16Array
  hub: Uint16Array
  strength: Uint16Array
  lens: Float32Array // 3 per object, NaN = not yet computed
  cluster: Uint16Array
}

export const LAYER = { record: 0, fact: 2, note: 3, lesson: 4, entity: 7, conversation: 10 } as const
export const NONE16 = 0xffff

const WIDTHS = [4, 8, 1, 4, 1, 1, 2, 2, 2, 4, 1, 1, 1, 1, 1, 1, 2, 2, 2, 12, 2]

function empty(n: number): Columns {
  return {
    n,
    ref: new Float64Array(n),
    layer: new Uint8Array(n),
    t: new Float32Array(n),
    hour: new Uint8Array(n),
    weekday: new Uint8Array(n),
    space: new Uint16Array(n),
    project: new Uint16Array(n),
    folder: new Uint16Array(n),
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

/** Parse `u32 len | meta JSON | CXV1 blocks…` into one columnar store. Each column's bytes are copied
 *  straight into their place (no aligned copy of every column first: that was a second snapshot of
 *  garbage in the worker's heap, spec 20 §3.3). */
export function parseSnapshot(buf: ArrayBuffer): { meta: VizMeta; cols: Columns } {
  const dv = new DataView(buf)
  const metaLen = dv.getUint32(0, true)
  const meta = JSON.parse(new TextDecoder().decode(new Uint8Array(buf, 4, metaLen))) as VizMeta
  const cols = empty(meta.count)
  // the columns in the order of WIDTHS (0: oid = index, 1: the u64 reference, read below)
  const dest: (ArrayBufferView | null)[] = [
    null,
    null,
    cols.layer,
    cols.t,
    cols.hour,
    cols.weekday,
    cols.space,
    cols.project,
    cols.folder,
    cols.conversation,
    cols.source,
    cols.speaker,
    cols.kind,
    cols.author,
    cols.reaction,
    cols.seal,
    cols.tokens,
    cols.hub,
    cols.strength,
    cols.lens,
    cols.cluster,
  ]
  let off = 4 + metaLen
  while (off + 32 <= buf.byteLength) {
    const magic = String.fromCharCode(
      dv.getUint8(off),
      dv.getUint8(off + 1),
      dv.getUint8(off + 2),
      dv.getUint8(off + 3),
    )
    if (magic !== 'CXV1') throw new Error('bad canvas block')
    const rows = dv.getUint32(off + 8, true)
    const start = dv.getUint32(off + 12, true)
    let p = off + 32
    WIDTHS.forEach((w, ci) => {
      const len = w * rows
      if (ci === 1) {
        // u64 database reference, exact below 2^53 (as Number(BigInt) gives it)
        for (let i = 0; i < rows; i++)
          cols.ref[start + i] = dv.getUint32(p + i * 8 + 4, true) * 4294967296 + dv.getUint32(p + i * 8, true)
      } else {
        const d = dest[ci]
        // every column's element is `w` bytes wide (the lens: three floats), so row `start` begins at
        // byte `start * w` of its array; the bytes are little-endian like the arrays on this machine
        if (d !== null && d !== undefined)
          new Uint8Array(d.buffer, d.byteOffset + start * w, len).set(new Uint8Array(buf, p, len))
      }
      p += Math.ceil(len / 8) * 8
    })
    off = p
  }
  return { meta, cols }
}

import { describe, expect, it } from 'vitest'
import { parseSnapshot } from './columns'

const WIDTHS = [4, 8, 1, 4, 1, 1, 2, 2, 2, 4, 1, 1, 1, 1, 1, 1, 2, 2, 2, 12, 2]

/** A snapshot of `n` rows in blocks of `per` rows, every column's bytes a known pattern. */
function snapshot(n: number, per: number, metaPad: number): ArrayBuffer {
  const meta = new TextEncoder().encode(JSON.stringify({ count: n, pad: 'x'.repeat(metaPad) }))
  const parts: Uint8Array[] = []
  const head = new Uint8Array(4)
  new DataView(head.buffer).setUint32(0, meta.length, true)
  parts.push(head, meta)
  for (let start = 0; start < n; start += per) {
    const rows = Math.min(per, n - start)
    const bh = new Uint8Array(32)
    bh.set([67, 88, 86, 49]) // CXV1
    new DataView(bh.buffer).setUint32(8, rows, true)
    new DataView(bh.buffer).setUint32(12, start, true)
    parts.push(bh)
    WIDTHS.forEach((w, ci) => {
      const col = new Uint8Array(Math.ceil((w * rows) / 8) * 8)
      const dv = new DataView(col.buffer)
      for (let i = 0; i < rows; i++) {
        const r = start + i
        if (ci === 1) {
          dv.setUint32(i * 8, (r * 2654435761) >>> 0, true)
          dv.setUint32(i * 8 + 4, r % 2048, true)
        } else if (ci === 3) dv.setFloat32(i * 4, r / 7, true)
        else if (ci === 19) for (let k = 0; k < 3; k++) dv.setFloat32(i * 12 + k * 4, r + k / 4, true)
        else for (let b = 0; b < w; b++) col[i * w + b] = (r * 31 + ci * 7 + b) & 255
      }
      parts.push(col)
    })
  }
  const total = parts.reduce((s, p) => s + p.length, 0)
  const out = new Uint8Array(total)
  let o = 0
  for (const p of parts) {
    out.set(p, o)
    o += p.length
  }
  return out.buffer
}

describe('parseSnapshot', () => {
  it('reads every column of every block, whatever the alignment of the meta', () => {
    for (const pad of [0, 1, 2, 3, 5]) {
      const { meta, cols } = parseSnapshot(snapshot(37, 16, pad))
      expect(meta.count).toBe(37)
      for (let r = 0; r < 37; r++) {
        expect(cols.ref[r]).toBe((r % 2048) * 4294967296 + ((r * 2654435761) >>> 0))
        expect(cols.t[r]).toBe(Math.fround(r / 7))
        expect(cols.lens[r * 3 + 2]).toBe(r + 0.5)
        expect(cols.layer[r]).toBe((r * 31 + 2 * 7) & 255)
        expect(cols.seal[r]).toBe((r * 31 + 15 * 7) & 255)
        const sp = (r * 31 + 6 * 7) & 255
        expect(cols.space[r]).toBe(sp | (((sp + 1) & 255) << 8))
        const cv = (r * 31 + 9 * 7) & 255
        expect(cols.conversation[r]).toBe(
          (cv | (((cv + 1) & 255) << 8) | (((cv + 2) & 255) << 16) | (((cv + 3) & 255) << 24)) >>> 0,
        )
      }
    }
  })
})

import { describe, expect, it } from 'vitest'
import { clozeFront, labelBox, placeLabels, radial, type MindNode } from './model'

const node = (id: string, label: string, children: MindNode[] = []): MindNode => ({
  id,
  label,
  weight: 4,
  refs: [1],
  question: `What about ${label}?`,
  children,
})

describe('mind map labels (critic round 2 G6)', () => {
  it('a long label never lies over its own dot (agent S, round 3)', () => {
    // the model's map of the demo notebook: seven long topics around the centre
    const labels = [
      'Vector clock synchronization',
      'Conflict resolution strategy',
      'SQLite log optimization',
      'Replay transaction batching',
      'Attachment sync limitations',
      'Tauri framework migration',
      'Disk I/O performance',
    ]
    const root = node(
      'root',
      'Atlas sync engine',
      labels.map((l, i) => node(`t${String(i)}`, l)),
    )
    const size = 520
    const placed = radial(root, size)
    const where = placeLabels(placed, size)
    placed.forEach((p, i) => {
      const l = where[i]
      if (l === undefined) throw new Error('a label without a place')
      const b = labelBox(l, p.node.label, 6.6, 14)
      const inside = p.x >= b.x0 - l.r && p.x <= b.x1 + l.r && p.y >= b.y0 - l.r && p.y <= b.y1 + l.r
      expect(inside, `${p.node.label} over its dot`).toBe(false)
      expect(b.x0).toBeGreaterThanOrEqual(0)
      expect(b.x1).toBeLessThanOrEqual(size)
    })
  })

  it('never lie on top of each other and stay inside the drawing', () => {
    // a crowded map like the Studio one: nine topics with four sub-topics each
    const topics = Array.from({ length: 9 }, (_, i) =>
      node(
        `t${String(i)}`,
        [
          'local-first',
          'devices',
          'fieldnotes',
          'example',
          'sync server',
          'merge queue',
          'tombstones',
          'relay',
          'Tauri 2',
        ][i] ?? 'x',
        Array.from({ length: 4 }, (_, j) =>
          node(`t${String(i)}-${String(j)}`, `sub-topic ${String(i)}.${String(j)}`),
        ),
      ),
    )
    const root = node('root', 'Fieldbook', topics)
    const size = 520
    const placed = radial(root, size)
    const where = placeLabels(placed, size)
    const boxes = placed.map((p, i) => {
      const l = where[i]
      if (l === undefined) throw new Error('a label without a place')
      return labelBox(l, p.node.label, 6.6, 14)
    })
    for (let a = 0; a < boxes.length; a++) {
      const x = boxes[a]
      if (x === undefined) continue
      expect(x.x0).toBeGreaterThanOrEqual(0)
      expect(x.x1).toBeLessThanOrEqual(size)
      for (let b = a + 1; b < boxes.length; b++) {
        const y = boxes[b]
        if (y === undefined) continue
        const hit = x.x0 < y.x1 && y.x0 < x.x1 && x.y0 < y.y1 && y.y0 < x.y1
        expect(hit, `${placed[a]?.node.label ?? ''} on ${placed[b]?.node.label ?? ''}`).toBe(false)
      }
    }
  })
})

describe('card fronts (critic round 2 G2)', () => {
  it('show no raw cloze marks', () => {
    expect(clozeFront('The installer is {{c1::148 MB}}, and most of it is the browser engine.')).toBe(
      'The installer is […], and most of it is the browser engine.',
    )
    expect(clozeFront('Keep a {{c1::tombstone::a row}} per deleted note.')).toBe(
      'Keep a [a row] per deleted note.',
    )
    expect(clozeFront('What is the relay?')).toBe('What is the relay?')
  })
})

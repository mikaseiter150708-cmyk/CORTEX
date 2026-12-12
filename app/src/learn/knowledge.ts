// The forgetting map in the brain (spec/15 A6, 09): "WHAT SHOWS → Colour → Knowledge" colours every
// point of the record by how well the cards made from it are remembered — the mean FSRS recall
// probability now (`GET /api/learn/stability`). Points the person is forgetting go dark. Read in the
// canvas worker; columns are aligned with the snapshot by `records.num`, as answers/data.ts does.
import { LAYER, type Columns } from '../canvas/data/columns'
import { knowledgeColor } from './cards'

export interface StabilityBody {
  num?: number[]
  stability?: number[]
  retrievability?: number[]
}

/** Recall probability per column index (NaN: no card rests on that point). */
export function parseKnowledge(body: StabilityBody, c: Columns): Float32Array {
  const out = new Float32Array(c.n).fill(Number.NaN)
  const byNum = new Map<number, number>()
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record) byNum.set(c.ref[i] ?? 0, i)
  const nums = body.num ?? []
  const r = body.retrievability ?? []
  for (let k = 0; k < nums.length; k++) {
    const i = byNum.get(nums[k] ?? -1)
    if (i !== undefined) out[i] = r[k] ?? Number.NaN
  }
  return out
}

/** The palette index of every column from its recall probability. */
export function knowledgeColors(r: Float32Array): Uint8Array {
  const out = new Uint8Array(r.length)
  for (let i = 0; i < r.length; i++) out[i] = knowledgeColor(r[i] ?? Number.NaN)
  return out
}

export async function loadKnowledge(
  api: { url: string; token: string | null },
  c: Columns,
): Promise<Float32Array | null> {
  try {
    const h: Record<string, string> = {}
    if (api.token !== null) h['x-cortex-token'] = api.token
    const r = await fetch(`${api.url}/api/learn/stability`, { headers: h })
    if (!r.ok) return null
    return parseKnowledge((await r.json()) as StabilityBody, c)
  } catch {
    return null
  }
}

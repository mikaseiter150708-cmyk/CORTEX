// What the views 6.1–6.9 read from the service besides the snapshot (cortex_core::answers): the local
// day of every entry (`GET /api/answers/days`) and the Returns topics (`GET /api/answers/returns`).
// Parsed in the worker into columns aligned with the snapshot (numbers only, no text but the topic
// names); without them the views count in UTC days and use projects as topics.
import { LAYER, type Columns } from '../data/columns'
import { NO_DAY, type ReturnsTopics } from './common'

/** `"CXD1" | u32 count | count × (u32 num, i32 day)` → a day per column index (NO_DAY: unknown). */
export function parseDays(buf: ArrayBuffer, c: Columns): Int32Array {
  const out = new Int32Array(c.n).fill(NO_DAY)
  const dv = new DataView(buf)
  if (buf.byteLength < 8 || dv.getUint32(0, true) !== 0x31445843) return out
  const n = dv.getUint32(4, true)
  const byNum = numIndex(c)
  for (let k = 0; k < n && 8 + k * 8 + 8 <= buf.byteLength; k++) {
    const num = dv.getUint32(8 + k * 8, true)
    const i = byNum.get(num)
    if (i !== undefined) out[i] = dv.getInt32(8 + k * 8 + 4, true)
  }
  return out
}

/** records.num → column index (records only; conversations carry their own rowid). */
function numIndex(c: Columns): Map<number, number> {
  const m = new Map<number, number>()
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record) m.set(c.ref[i] ?? 0, i)
  return m
}

interface ReturnsBody {
  source?: string
  topics?: { name?: string; nums?: number[] }[]
}

export function parseReturns(body: unknown, c: Columns): ReturnsTopics {
  const b = (body ?? {}) as ReturnsBody
  const byNum = numIndex(c)
  const topics = (b.topics ?? []).map((t) => ({
    name: t.name ?? '',
    members: (t.nums ?? []).map((x) => byNum.get(x) ?? -1).filter((i) => i >= 0),
  }))
  return { source: b.source === 'entities' && topics.length > 0 ? 'entities' : 'none', topics }
}

/** Where the service is, as the page knows it (the worker has no window). */
export interface ApiAccess {
  url: string
  token: string | null
}

async function get(api: ApiAccess, path: string): Promise<Response | null> {
  try {
    const h: Record<string, string> = {}
    if (api.token !== null) h['x-cortex-token'] = api.token
    const r = await fetch(`${api.url}${path}`, { headers: h })
    return r.ok ? r : null
  } catch {
    return null
  }
}

export async function loadDays(api: ApiAccess, c: Columns): Promise<Int32Array | null> {
  const r = await get(api, '/api/answers/days')
  return r === null ? null : parseDays(await r.arrayBuffer(), c)
}

export async function loadReturns(api: ApiAccess, c: Columns): Promise<ReturnsTopics | null> {
  const r = await get(api, '/api/answers/returns')
  return r === null ? null : parseReturns(await r.json(), c)
}

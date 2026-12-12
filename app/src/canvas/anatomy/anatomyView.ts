// The anatomy polish on the page side (spec 16 §2.3–2.5, phase 6): the region card of a node (hover
// and click), where a point stands with the explosion, and recall firing along the brain's net of real
// paths (boot/brain_paths.bin, the start film's contours of the same atlas brain).
import pathsUrl from '../../boot/brain_paths.bin?url'
import { parseBrainPaths, type BrainPaths } from '../../boot/filmPlan'
import {
  explodeOffset,
  netRoute,
  polyFrom,
  polyJoin,
  polyReverse,
  type StreamPath,
  type V3,
} from '../layouts/anatomyFx'
import { LAYER } from '../data/columns'
import { vizIndex } from '../vizIndex'
import { useViz } from '../vizStore'
import type { RegionCard } from './anatStore'

/** The region or nerve card of particle `oid` in the Anatomy form, or null. */
export function cardFor(oid: number): RegionCard | null {
  const st = useViz.getState()
  const l = vizIndex.layout
  if (st.form !== 'anatomy' || l === null || oid < 0 || oid >= (l.dataCount ?? l.count)) return null
  const g = l.group?.[oid]
  if (g === undefined) return null
  if (g === 1000) {
    let n = 0
    for (let i = 0; i < (l.dataCount ?? 0); i++) if (l.group?.[i] === 1000) n++
    return { anat: 'Spinal cord · C1–Co1', label: 'Newest entries', count: n, unit: 'entries' }
  }
  const a = st.anchors.find((x) => x.g === g)
  if (a === undefined) return null
  // what the region holds, by the hovered entry's kind (before notes exist the crown holds
  // conversations, 09 §5.1.6)
  const layer = vizIndex.layers[oid]
  const unit =
    a.kind === 'branch'
      ? 'records'
      : layer === LAYER.conversation
        ? 'conversations'
        : layer === LAYER.note
          ? 'notes'
          : 'entries'
  return { anat: a.anat ?? '', label: a.label, count: a.count, unit }
}

/** Part and rest z of particle `oid` from the anatomy's node bytes. */
function partOf(oid: number): number {
  const aux = vizIndex.aux
  if (aux === null) return 0
  return (aux[oid * 4 + 2] ?? 0) & 15
}

/** Where `oid` stands on screen-space terms: its rest target plus the explosion offset. */
export function shownAt(oid: number, x: number, y: number, z: number): V3 {
  const e = vizIndex.engine
  const k = e?.explodeNow ?? 0
  if (k <= 1e-4 || useViz.getState().form !== 'anatomy') return [x, y, z]
  const o = explodeOffset(partOf(oid), z, k)
  return [x + o[0], y + o[1], z + o[2]]
}

/** An anchor with the explosion offset of its part. */
export function anchorAt(a: { x: number; y: number; z: number; part?: number }): V3 {
  const e = vizIndex.engine
  const k = e?.explodeNow ?? 0
  if (k <= 1e-4 || a.part === undefined) return [a.x, a.y, a.z]
  const o = explodeOffset(a.part, a.z, k)
  return [a.x + o[0], a.y + o[1], a.z + o[2]]
}

let net: BrainPaths | null = null
let netLoad: Promise<BrainPaths | null> | null = null

/** The brain's net of real paths in the page's frame (loaded once, after the first anatomy). */
export function brainNet(): Promise<BrainPaths | null> {
  if (net !== null) return Promise.resolve(net)
  const fx = vizIndex.anatomyFx
  if (fx === null) return Promise.resolve(null)
  netLoad ??= fetch(pathsUrl)
    .then((r) => r.arrayBuffer())
    .then((b) => {
      net = parseBrainPaths(b, fx.fit)
      return net
    })
    .catch(() => null)
  return netLoad
}

/** From point `q` of layout group `g` up the real paths to the top of the brainstem (the hub where
 *  cord and brain meet): along its nerve branch to the cord, up the cord; a crown point along the
 *  brain's net. x y z per point, `q` first. */
export function upToHub(g: number, q: V3, streams: StreamPath[], b: BrainPaths | null): Float32Array | null {
  const cord = streams.find((p) => p.g === 1000)
  if (cord === undefined) return null
  const top: V3 = [
    cord.poly[cord.poly.length - 3] ?? 0,
    cord.poly[cord.poly.length - 2] ?? 0,
    cord.poly[cord.poly.length - 1] ?? 0,
  ]
  if (g < 1000) return b === null ? null : netRoute(b, q, top)
  if (g === 1000) return polyFrom(cord.poly, q)
  // the branch's leaf chain nearest the point, then the cord from the branch's root upwards
  let best: StreamPath | null = null
  let bd = Infinity
  for (const p of streams) {
    if (p.g !== g) continue
    for (let i = 0; i < p.poly.length; i += 3) {
      const d =
        ((p.poly[i] ?? 0) - q[0]) ** 2 +
        ((p.poly[i + 1] ?? 0) - q[1]) ** 2 +
        ((p.poly[i + 2] ?? 0) - q[2]) ** 2
      if (d < bd) {
        bd = d
        best = p
      }
    }
  }
  if (best === null) return null
  const leaf = polyFrom(best.poly, q)
  const root: V3 = [leaf[leaf.length - 3] ?? 0, leaf[leaf.length - 2] ?? 0, leaf[leaf.length - 1] ?? 0]
  return polyJoin(leaf, polyFrom(cord.poly, root))
}

/** The route between two points of the anatomy along the real paths (16 test 15): crown to crown
 *  along the brain's net; otherwise up from each to the hub and down to the other. */
export function routeBetween(
  ga: number,
  a: V3,
  gb: number,
  bq: V3,
  streams: StreamPath[],
  b: BrainPaths | null,
): Float32Array | null {
  if (ga < 1000 && gb < 1000) return b === null ? null : netRoute(b, a, bq)
  const up = upToHub(ga, a, streams, b)
  const down = upToHub(gb, bq, streams, b)
  if (up === null || down === null) return null
  return polyJoin(up, polyReverse(down))
}

/** Recall firing (16 §2.3, test 15): pulses run along the real paths between the regions the hits
 *  lie in (crown regions, nerve branches, the cord) — from the one with the most hits to each other
 *  one, one after another. Returns the routes. */
export async function fireRecall(oids: readonly number[]): Promise<Float32Array[]> {
  const e = vizIndex.engine
  const l = vizIndex.layout
  const fx = vizIndex.anatomyFx
  if (e === null || l === null || fx === null || useViz.getState().form !== 'anatomy') return []
  const b = await brainNet()
  // per group: how many hits and the first hit's place
  const hits = new Map<number, { n: number; at: V3 }>()
  for (const o of oids) {
    const g = l.group?.[o]
    if (g === undefined || g >= 2000) continue
    const h = hits.get(g)
    if (h !== undefined) h.n++
    else hits.set(g, { n: 1, at: [l.target[o * 4] ?? 0, l.target[o * 4 + 1] ?? 0, l.target[o * 4 + 2] ?? 0] })
  }
  const groups = [...hits.entries()].sort((x, y) => y[1].n - x[1].n)
  const first = groups[0]
  if (first === undefined) return []
  const routes: Float32Array[] = []
  const others = groups.slice(1, 7)
  // a single region: the pulse runs from it to the brain (the hub), as recall reaches the mind
  const targets: [number, V3][] =
    others.length > 0 ? others.map(([g, h]) => [g, h.at]) : first[0] < 1000 ? [] : [[-1, [0, 0, 0]]]
  targets.forEach(([g, at], k) => {
    const r =
      g < 0
        ? upToHub(first[0], first[1].at, fx.streams, b)
        : routeBetween(first[0], first[1].at, g, at, fx.streams, b)
    if (r !== null && r.length >= 6) {
      routes.push(r)
      e.fire(r, k * 0.25)
    }
  })
  return routes
}

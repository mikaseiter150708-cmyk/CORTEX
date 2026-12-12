// Birth of the brain (09 §9.2) on the real anatomy, made only of nodes: phase A — the cord fills from
// its lowest point upwards (entries and cord structure rise like bioluminescence), the nerves grow from
// the cord outwards to their tips once the front has passed their height (900 ms each); phase B — the
// youngest entries fill the brainstem (1.9–3.5 s, overlapping A); phase C — the crown and the brain's
// structure spread from the head of the brainstem like a slow firework (3.4–6.8 s). Nodes stay invisible until their delay.
import type { Layout } from '../engine/Engine'

/** group codes of the layout: 1001+ cord entries per source, 2000+g structure (g: 0 cortex,
 *  1 cerebellum, 2 brainstem, 3 cord, 4 nerve, 5 vertebra), below 1000 crown groups */
type Part = 'crown' | 'cord' | 'nerve' | 'stem'

function partOf(group: number, layer: number | undefined): Part {
  if (group >= 2000) {
    const g = group - 2000
    // the vertebrae (5) grow with the cord, bottom-up
    return g <= 1 ? 'crown' : g === 2 ? 'stem' : g === 3 || g === 5 ? 'cord' : 'nerve'
  }
  if (layer !== undefined && layer !== 0) return 'crown'
  // branch entries grow out from the cord, stem/cord entries rise along it
  if (group >= 1001) return 'nerve'
  return 'cord'
}

export function birthPlan(
  l: Layout,
  layers: Uint8Array,
  t: Float32Array,
): { from: Float32Array; delays: Float32Array } {
  const n = l.count
  const tg = l.target
  const from = new Float32Array(n * 4)
  const delays = new Float32Array(n)
  const parts: Record<Part, number[]> = { crown: [], cord: [], nerve: [], stem: [] }
  for (let i = 0; i < n; i++) parts[partOf(l.group?.[i] ?? 0, layers[i])].push(i)
  const y = (i: number): number => tg[i * 4 + 1] ?? 0
  // the youngest entries of the cord go to phase B (brainstem), as in 09 §9.2
  const cordEntries = parts.cord.filter((i) => i < layers.length)
  cordEntries.sort((a, b) => (t[a] ?? 0) - (t[b] ?? 0))
  const young = new Set(cordEntries.slice(Math.floor(cordEntries.length * 0.65)))
  const cord = parts.cord.filter((i) => !young.has(i)).sort((a, b) => y(a) - y(b))
  const stem = [...parts.stem, ...young]

  // anchors from the anatomy itself: the lowest cord node and the head of the brainstem
  const tip = cord[0] ?? 0
  const tipP: [number, number, number] = [tg[tip * 4] ?? 0, y(tip), tg[tip * 4 + 2] ?? 0]
  // the head of the brainstem: the highest point of what fills it (the youngest entries; the original
  // layout has no stem structure nodes, so taking only those left the head at the origin, mid-brain —
  // critic round 9: the crown started 120 px above the stem)
  let hx = 0
  let hy = -Infinity
  let hz = 0
  for (const i of stem) {
    if (y(i) > hy) {
      hy = y(i)
      hx = tg[i * 4] ?? 0
      hz = tg[i * 4 + 2] ?? 0
    }
  }
  if (!Number.isFinite(hy)) hy = 0
  const head: [number, number, number] = [hx, hy, hz]

  // phase A: the cord, bottom-up, each node rising along the cord from the tip
  const cordY = cord.map(y)
  stem.sort((a, b) => y(a) - y(b))
  const stemY = stem.map(y)
  cord.forEach((i, k) => {
    from.set([tipP[0], tipP[1], tipP[2], 0], i * 4)
    delays[i] = 0.2 + (2.3 * k) / Math.max(1, cord.length)
  })
  const frontAt = (yy: number): number => {
    let lo = 0
    let hi = cordY.length
    while (lo < hi) {
      const mid = (lo + hi) >> 1
      if ((cordY[mid] ?? 0) < yy) lo = mid + 1
      else hi = mid
    }
    if (lo < cordY.length || stemY.length === 0) return 0.2 + (2.3 * lo) / Math.max(1, cordY.length)
    // above the cord the brainstem fills from 2.5 s to 3.4 s: a branch that leaves up there waits for it
    // (it started at 2.5 s and stood as a separate blob above the growing stem; critic round 9)
    let a = 0
    let b = stemY.length
    while (a < b) {
      const mid = (a + b) >> 1
      if ((stemY[mid] ?? 0) < yy) a = mid + 1
      else b = mid
    }
    return 2.5 + (0.9 * a) / Math.max(1, stemY.length)
  }
  // nerves: each node starts at the cord at its own height and grows outwards once the front passed;
  // distance from the body's axis orders it from root to tip within 900 ms
  let maxD = 1e-6
  const axial = (i: number): number => Math.hypot((tg[i * 4] ?? 0) - tipP[0], (tg[i * 4 + 2] ?? 0) - tipP[2])
  for (const i of parts.nerve) maxD = Math.max(maxD, axial(i))
  for (const i of parts.nerve) {
    from.set([tipP[0], y(i), tipP[2], 0], i * 4)
    delays[i] = frontAt(y(i)) + (0.9 * axial(i)) / maxD
  }
  // phase B: the brainstem fills upwards
  // they rise the last short stretch behind the front, overlapping phase A, so no gap opens between
  // the top of the cord and the branch junction (critic, phase 2)
  stem.forEach((i, k) => {
    from.set([tg[i * 4] ?? 0, y(i) - 0.35, tg[i * 4 + 2] ?? 0, 0], i * 4)
    // the brainstem starts when the cord's front has reached its top (2.5 s) and is full when the crown
    // launches (3.4 s): one unbroken growth from the bottom up (critic round 9: the cord in two pieces)
    delays[i] = 2.5 + (0.9 * k) / Math.max(1, stem.length)
  })
  // phase C: crown and brain structure from the head of the stem, outward by distance
  const dist = (i: number): number =>
    Math.hypot((tg[i * 4] ?? 0) - head[0], y(i) - head[1], (tg[i * 4 + 2] ?? 0) - head[2])
  // a slow firework (09 §9.2 C): the crown's entries launch from the head of the brainstem and fly out
  // radially, near ones first, fast enough to streak; the brain's structure nodes do not fly — they
  // light up in place just behind the front (critic round 7: a fog fade, not a firework)
  const crown = parts.crown.sort((a, b) => dist(a) - dist(b))
  const jit = (i: number): number => (((i * 2654435761) >>> 0) / 4294967296 - 0.5) * 0.5
  // 4 s for the crown (09 §9.2 C)
  const front = (k: number): number => 3.4 + 4.0 * Math.pow(k / Math.max(1, crown.length), 0.85)
  crown.forEach((i, k) => {
    const tx = tg[i * 4] ?? 0
    const ty = y(i)
    const tz = tg[i * 4 + 2] ?? 0
    if ((l.group?.[i] ?? 0) >= 2000) {
      from.set([tx, ty, tz, 0], i * 4)
      delays[i] = front(k) + 0.25 + Math.abs(jit(i)) * 0.3
      return
    }
    const r = 0.04 * (jit(i * 7 + 1) + 0.25)
    from.set([head[0] + r, head[1] + r * 0.5, head[2] - r, 0], i * 4)
    delays[i] = Math.max(3.3, front(k) + jit(i) * 0.6)
  })
  return { from, delays }
}

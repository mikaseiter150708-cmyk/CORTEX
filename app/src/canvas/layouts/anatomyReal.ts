// Anatomy on the real atlas (spec 16 §2.3 "Mind" layer, replaces the stylised SDF brain of 09 §5.1):
// - crown objects (conversations, notes …) sit on the cortex surface, along the gyri: each group gets an
//   anatomical unit — a lobe of one hemisphere, or single gyri when there are more groups than lobes —
//   assigned by size, stable for the same groups;
// - originals run inside the brainstem and spinal cord, one stretch per source (largest first, from the
//   top), newest at the top of each stretch; roots, sympathetic trunk and vertebrae are structure only
//   (only brain, cord, spinal nerves and the vertebral column are shown, owner 2026-12-03).
import { LAYER, NONE16, type Columns, type VizMeta } from '../data/columns'
import { atlasMeta, type AtlasRegion, type AtlasSamples } from './atlas'
import { sourceName, type AnatomyResult } from './anatomy'
import { put4 } from './put4'

type V3 = [number, number, number]

const LOBES: [string, RegExp][] = [
  [
    'Frontal lobe',
    /frontal|precentral|orbital|rectus|frontopolar|olfactory|paracentral|opercular|triangular|lat_fis-ant/i,
  ],
  ['Parietal lobe', /parietal|postcentral|supramarginal|angular|precuneus|subparietal|intraparietal|jensen/i],
  ['Temporal lobe', /temporal|lat_fis-post|occipitotemporal|collateral/i],
  ['Occipital lobe', /occipital|cuneus|lingual|calcarine|lunate|parieto-occipital/i],
  ['Limbic lobe', /cingulate|parahippocampal|limbic/i],
  ['Insula', /insula/i],
]

function lobeOf(r: AtlasRegion): string {
  for (const [name, re] of LOBES) if (re.test(r.name)) return name
  return 'Frontal lobe'
}

function regionOf(c: Columns, i: number): string {
  if (c.folder[i] !== NONE16) return `f${String(c.folder[i])}`
  if (c.space[i] !== NONE16) return `s${String(c.space[i])}`
  if (c.project[i] !== NONE16) return `p${String(c.project[i])}`
  return `src${String(c.source[i])}`
}

function regionLabel(meta: VizMeta, key: string): string {
  const n = Number(key.replace(/^\D+/, ''))
  if (key.startsWith('src')) return sourceName(meta, n)
  if (key.startsWith('s')) return meta.spaces[n]?.name ?? 'Space'
  if (key.startsWith('p')) return meta.projects[n]?.name ?? 'Project'
  // the snapshot names its folders since round 3 (before, no record carried one)
  return meta.folders?.[n]?.name ?? 'Folder'
}

interface Unit {
  name: string
  slots: number[]
}

export function anatomyReal(
  c: Columns,
  meta: VizMeta,
  s: AtlasSamples,
  order: 'oldest' | 'newest' | 'size' = 'oldest',
  stored: Record<string, string> = {},
): AnatomyResult & { unitOf: Map<string, string>; assignments: [string, string, string][] } {
  const n = c.n
  const target = new Float32Array(n * 4)
  const color = new Uint8Array(n)
  const size = new Float32Array(n)
  const group = new Uint32Array(n)
  const flags = new Uint16Array(n)
  const anchors: AnatomyResult['anchors'] = []
  const regions = atlasMeta.regions
  const P = s.positions
  const pos = (k: number): V3 => [P[k * 3] ?? 0, P[k * 3 + 1] ?? 0, P[k * 3 + 2] ?? 0]

  // ----- anatomical units on the cortex: lobes per hemisphere, ordered by area (slot count) -----
  const set = (g: string): { start: number; count: number } =>
    atlasMeta.samples.sets.find((x) => x.group === g) ?? { start: 0, count: 0 }
  const cx = set('cortex')
  const lobeUnits = new Map<string, Unit>()
  const gyrusUnits = new Map<string, Unit>()
  for (let k = cx.start; k < cx.start + cx.count; k++) {
    const r = regions[s.region[k] ?? 0]
    if (r === undefined) continue
    const side = r.side === 'r' ? 'right' : 'left'
    const lobe = `${lobeOf(r)} · ${side}`
    const gy = `${r.name} · ${side}`
    const lu = lobeUnits.get(lobe) ?? { name: lobe, slots: [] }
    lu.slots.push(k)
    lobeUnits.set(lobe, lu)
    const gu = gyrusUnits.get(gy) ?? { name: gy, slots: [] }
    gu.slots.push(k)
    gyrusUnits.set(gy, gu)
  }

  const crown: number[] = []
  const records: number[] = []
  for (let i = 0; i < n; i++) (c.layer[i] === LAYER.record ? records : crown).push(i)
  const groups = new Map<string, number[]>()
  for (const i of crown) {
    const k = regionOf(c, i)
    const l = groups.get(k)
    if (l === undefined) groups.set(k, [i])
    else l.push(i)
  }
  // larger groups get larger units; equal sizes by label (stable over restarts for the same groups)
  const gKeys = [...groups.keys()].sort(
    (a, b) =>
      (groups.get(b)?.length ?? 0) - (groups.get(a)?.length ?? 0) ||
      regionLabel(meta, a).localeCompare(regionLabel(meta, b)),
  )
  const pool = [...(gKeys.length <= lobeUnits.size ? lobeUnits.values() : gyrusUnits.values())].sort(
    (a, b) => b.slots.length - a.slots.length || a.name.localeCompare(b.name),
  )
  // stable keys for the stored assignment (folders have no stable id yet: they are not stored)
  const stableKey = (key: string): [string, string] | null => {
    const n = Number(key.replace(/^\D+/, ''))
    if (key.startsWith('src')) return ['source', meta.sources[n]?.id ?? '']
    if (key.startsWith('s')) return ['space', meta.spaces[n]?.id ?? '']
    if (key.startsWith('p')) return ['project', meta.projects[n]?.id ?? '']
    return null
  }
  const byName = new Map(pool.map((u) => [u.name, u]))
  const taken = new Set<string>()
  const chosen = new Map<string, Unit>()
  // stored first (pinned or earlier choices), then the rest by size onto free units
  for (const key of gKeys) {
    const sk = stableKey(key)
    const name = sk === null ? undefined : stored[`${sk[0]}:${sk[1]}`]
    const u = name === undefined ? undefined : byName.get(name)
    if (u !== undefined && !taken.has(u.name)) {
      chosen.set(key, u)
      taken.add(u.name)
    }
  }
  let free = 0
  for (const key of gKeys) {
    if (chosen.has(key)) continue
    while (free < pool.length && taken.has(pool[free]?.name ?? '')) free++
    const u = pool[free] ?? pool[gKeys.indexOf(key) % Math.max(1, pool.length)]
    if (u === undefined) continue
    chosen.set(key, u)
    taken.add(u.name)
  }
  const assignments: [string, string, string][] = []
  const unitOf = new Map<string, string>()
  let crx = 0
  let cry = 0
  let crz = 0
  gKeys.forEach((key, gi) => {
    const unit = chosen.get(key)
    const members = (groups.get(key) ?? []).sort((a, b) => (c.t[a] ?? 0) - (c.t[b] ?? 0))
    if (unit === undefined) return
    unitOf.set(key, unit.name)
    const sk = stableKey(key)
    if (sk !== null && sk[1] !== '') assignments.push([sk[0], sk[1], unit.name])
    // spread members evenly over the unit's slots (the slots are already area-random)
    const stride = unit.slots.length / Math.max(1, members.length)
    let ax = 0
    let ay = 0
    let az = 0
    members.forEach((i, j) => {
      const slot = unit.slots[Math.floor(j * stride) % unit.slots.length] ?? 0
      const p = pos(slot)
      // just above the surface along its normal, so the tissue's depth never hides its own notes
      const lift = 0.03 / 127
      p[0] += (s.normals[slot * 4] ?? 0) * lift
      p[1] += (s.normals[slot * 4 + 1] ?? 0) * lift
      p[2] += (s.normals[slot * 4 + 2] ?? 0) * lift
      put4(target, i * 4, p[0], p[1], p[2], 1)
      color[i] = gi % 12
      size[i] = 1
      group[i] = gi
      ax += p[0]
      ay += p[1]
      az += p[2]
    })
    const cnt = Math.max(1, members.length)
    crx += ax
    cry += ay
    crz += az
    anchors.push({
      key,
      label: regionLabel(meta, key),
      x: ax / cnt,
      y: ay / cnt,
      z: az / cnt,
      count: members.length,
      kind: 'region',
    })
  })
  // two groups with the same name (a space and a project both called "Quick capture"): say which is which
  const seen = new Map<string, number>()
  for (const an of anchors) seen.set(an.label, (seen.get(an.label) ?? 0) + 1)
  for (const an of anchors) {
    if ((seen.get(an.label) ?? 0) < 2) continue
    const kind = an.key.startsWith('src')
      ? 'source'
      : an.key.startsWith('s')
        ? 'space'
        : an.key.startsWith('p')
          ? 'project'
          : 'folder'
    an.label = `${an.label} · ${kind}`
  }
  const crownCenter: V3 =
    crown.length > 0 ? [crx / crown.length, cry / crown.length, crz / crown.length] : [0, 0, 0]
  // labels just outside the cortex, away from the centre of the brain
  for (const an of anchors) {
    const l = Math.hypot(an.x, an.y, an.z) || 1
    an.x += (an.x / l) * 0.35
    an.y += (an.y / l) * 0.35
    an.z += (an.z / l) * 0.35
  }

  // ----- originals: inside the spinal cord, one stretch per source (largest first, from the top) -----
  // the brainstem takes the newest entries; each source then fills its own stretch of the cord, newest at
  // the top of the stretch, so time runs down the spine and every source has a readable place
  const cordSlots: number[] = []
  for (const g of ['brainstem', 'cord']) {
    const st = set(g)
    for (let k = st.start; k < st.start + st.count; k++) cordSlots.push(k)
  }
  cordSlots.sort((a, b) => (s.depth[a] ?? 0) - (s.depth[b] ?? 0))
  const bySource = new Map<number, number[]>()
  for (const i of records) {
    const sr = c.source[i] ?? 0
    const l = bySource.get(sr)
    if (l === undefined) bySource.set(sr, [i])
    else l.push(i)
  }
  const sources = [...bySource.entries()].sort((a, b) => b[1].length - a[1].length || a[0] - b[0])
  const nRec = Math.max(1, records.length)
  let used = 0
  sources.forEach(([sr, list], si) => {
    const from = Math.floor((used / nRec) * cordSlots.length)
    used += list.length
    const to = Math.max(from + 1, Math.floor((used / nRec) * cordSlots.length))
    const span = to - from
    const recs = [...list].sort((a, b) =>
      order === 'newest' ? (c.t[a] ?? 0) - (c.t[b] ?? 0) : (c.t[b] ?? 0) - (c.t[a] ?? 0),
    )
    let mx = 0
    let my = 0
    let mz = 0
    recs.forEach((i, j) => {
      const slot = cordSlots[from + Math.floor((j * span) / recs.length)] ?? 0
      const p = pos(slot)
      put4(target, i * 4, p[0], p[1], p[2], 0.8)
      color[i] = 12
      size[i] = 0.55
      group[i] = 1001 + si
      mx += p[0]
      my += p[1]
      mz += p[2]
    })
    const cnt = Math.max(1, recs.length)
    // the label sits beside the cord, behind it (posterior +x), at the middle of the stretch
    anchors.push({
      key: `branch${String(sr)}`,
      label: sourceName(meta, sr),
      x: mx / cnt + 0.9,
      y: my / cnt,
      z: mz / cnt,
      count: list.length,
      kind: 'branch',
    })
  })

  const largest = anchors.filter((a) => a.kind === 'region').sort((a, b) => b.count - a.count)[0]
  return {
    target,
    color,
    size,
    group,
    flags,
    anchors,
    crownCenter,
    unitOf,
    assignments,
    sentence: {
      records: records.length,
      sources: bySource.size,
      region: largest?.label ?? '',
      regionCount: largest?.count ?? 0,
    },
  }
}

// 6.2 Flow – "Where do my topics go?" (09 §6.2): a Sankey Space → Project → Kind. Three columns,
// node heights by count with 6-px gaps, node order by barycenter (6 sweeps), ribbons between them;
// projects under 1.5 % fold into "Other"; without projects two stages Space → Kind. Every entry runs
// its own path (flowPath.ts): the page moves it along, the worker places it where it rests.
import { NONE16, type Columns, type VizMeta } from '../data/columns'
import type { Anchor, FormOut } from '../layouts/forms'
import { along, rest, type FlowStations } from './flowPath'
import { argmaxBy, emptyOut, line, parkOthers, records, room, type AnswerInput } from './common'
import { spaceColour } from './colour'

const XS = [-1.4, 0, 1.4]
const H = 1.7
const GAP = 0.025

interface Node {
  col: number
  key: number
  label: string
  n: number
  y0: number
  y1: number
  pos: number
}

export const KIND_PLURAL: Record<string, string> = {
  none: 'unsorted entries',
  question: 'questions',
  answer: 'answers',
  code: 'code',
  error: 'errors',
  decision: 'decisions',
  idea: 'ideas',
  fact: 'facts',
  plan: 'plans',
  correction: 'corrections',
  praise: 'praise',
  file: 'files',
  log: 'logs',
}

export function flow(c: Columns, meta: VizMeta, inp: AnswerInput): FormOut {
  const out = emptyOut(c.n)
  const recs = records(c)
  const N = recs.length
  // project share for the "Other" fold
  const pCount = new Map<number, number>()
  for (const i of recs) {
    const p = c.project[i] ?? NONE16
    if (p !== NONE16) pCount.set(p, (pCount.get(p) ?? 0) + 1)
  }
  const twoStage = pCount.size === 0
  const OTHER = 0xfffe
  const projKey = (i: number): number => {
    const p = c.project[i] ?? NONE16
    if (p === NONE16) return NONE16
    return (pCount.get(p) ?? 0) / Math.max(1, N) < 0.015 ? OTHER : p
  }
  const keyOf = [(i: number): number => c.space[i] ?? NONE16, projKey, (i: number): number => c.kind[i] ?? 0]
  const labelOf = [
    (k: number): string => (k === NONE16 ? 'Not in a space' : (meta.spaces[k]?.name ?? 'Space')),
    (k: number): string =>
      k === NONE16 ? 'No project' : k === OTHER ? 'Other' : (meta.projects[k]?.name ?? 'Project'),
    (k: number): string => {
      const name = meta.kinds[k] ?? 'none'
      return name === 'none' ? 'Unsorted' : name.charAt(0).toUpperCase() + name.slice(1)
    },
  ]
  const cols = twoStage ? [0, 2] : [0, 1, 2]
  // nodes per column
  const nodes: Node[][] = [[], [], []]
  const nodeIx = [new Map<number, number>(), new Map<number, number>(), new Map<number, number>()]
  for (const i of recs)
    for (const col of cols) {
      const k = keyOf[col]?.(i) ?? 0
      const m = nodeIx[col]
      const list = nodes[col]
      if (m === undefined || list === undefined) continue
      let ix = m.get(k)
      if (ix === undefined) {
        ix = list.length
        m.set(k, ix)
        list.push({ col, key: k, label: labelOf[col]?.(k) ?? '', n: 0, y0: 0, y1: 0, pos: 0 })
      }
      const nd = list[ix]
      if (nd !== undefined) nd.n++
    }
  // links between neighbouring columns
  const linkW = new Map<string, number>()
  const lk = (a: number, ai: number, b: number, bi: number): string =>
    `${String(a)}:${String(ai)}>${String(b)}:${String(bi)}`
  for (const i of recs)
    for (let s = 0; s + 1 < cols.length; s++) {
      const a = cols[s] ?? 0
      const b = cols[s + 1] ?? 0
      const ai = nodeIx[a]?.get(keyOf[a]?.(i) ?? 0) ?? 0
      const bi = nodeIx[b]?.get(keyOf[b]?.(i) ?? 0) ?? 0
      const key = lk(a, ai, b, bi)
      linkW.set(key, (linkW.get(key) ?? 0) + 1)
    }
  // order: by size first, then barycenter sweeps (6 iterations, alternating)
  for (const col of cols) {
    const list = nodes[col] ?? []
    const ord = list.map((_, ix) => ix).sort((a, b) => (list[b]?.n ?? 0) - (list[a]?.n ?? 0))
    ord.forEach((ix, p) => {
      const nd = list[ix]
      if (nd !== undefined) nd.pos = p
    })
  }
  const links = [...linkW.entries()].map(([k, w]) => {
    const [a, b] = k.split('>')
    const [ac, ai] = (a ?? '0:0').split(':').map(Number)
    const [bc, bi] = (b ?? '0:0').split(':').map(Number)
    return { ac: ac ?? 0, ai: ai ?? 0, bc: bc ?? 0, bi: bi ?? 0, w }
  })
  for (let it = 0; it < 6; it++) {
    const forward = it % 2 === 0
    const seq = forward ? cols.slice(1) : cols.slice(0, -1).reverse()
    for (const col of seq) {
      const list = nodes[col] ?? []
      const bary = list.map((nd, ix) => {
        let s = 0
        let w = 0
        for (const l of links) {
          if (forward && l.bc === col && l.bi === ix) {
            s += (nodes[l.ac]?.[l.ai]?.pos ?? 0) * l.w
            w += l.w
          } else if (!forward && l.ac === col && l.ai === ix) {
            s += (nodes[l.bc]?.[l.bi]?.pos ?? 0) * l.w
            w += l.w
          }
        }
        return w > 0 ? s / w : nd.pos
      })
      const ord = list.map((_, ix) => ix).sort((a, b) => (bary[a] ?? 0) - (bary[b] ?? 0) || a - b)
      ord.forEach((ix, p) => {
        const nd = list[ix]
        if (nd !== undefined) nd.pos = p
      })
    }
  }
  // heights: one scale for all columns
  let k = Infinity
  for (const col of cols) {
    const m = nodes[col]?.length ?? 0
    if (m > 0) k = Math.min(k, (H - GAP * (m - 1)) / Math.max(1, N))
  }
  if (!Number.isFinite(k)) k = 0
  for (const col of cols) {
    const list = [...(nodes[col] ?? [])].sort((a, b) => a.pos - b.pos)
    const total = list.reduce((s, nd) => s + nd.n * k, 0) + GAP * (list.length - 1)
    let y = total / 2
    for (const nd of list) {
      nd.y1 = y
      nd.y0 = y - nd.n * k
      y = nd.y0 - GAP
    }
  }
  // paths: one per (space, project, kind); bands inside each link ordered by the far end
  const threeD = inp.dims === 3
  const pathIx = new Map<string, number>()
  const pathOf = new Int32Array(c.n).fill(-1)
  const paths: { ix: number[]; n: number }[] = []
  for (const i of recs) {
    const ix = cols.map((col) => nodeIx[col]?.get(keyOf[col]?.(i) ?? 0) ?? 0)
    const key = ix.join(',')
    let p = pathIx.get(key)
    if (p === undefined) {
      p = paths.length
      pathIx.set(key, p)
      paths.push({ ix, n: 0 })
    }
    const pp = paths[p]
    if (pp !== undefined) pp.n++
    pathOf[i] = p
  }
  const node = (col: number, ix: number): Node | undefined => nodes[col]?.[ix]
  // bands at every station: at a node, paths are stacked by the position of their other end
  const st: FlowStations[] = paths.map(() => new Array<number>(12).fill(0))
  const stack = (col: number, side: 'in' | 'out', slot: [number, number]): void => {
    const sIx = cols.indexOf(col)
    const other = side === 'out' ? sIx + 1 : sIx - 1
    const groups = new Map<number, number[]>()
    paths.forEach((p, pi) => {
      const ix = p.ix[sIx] ?? 0
      const l = groups.get(ix)
      if (l === undefined) groups.set(ix, [pi])
      else l.push(pi)
    })
    for (const [ix, list] of groups) {
      const nd = node(col, ix)
      if (nd === undefined) continue
      list.sort((a, b) => {
        const oa = node(cols[other] ?? 0, paths[a]?.ix[other] ?? 0)?.pos ?? 0
        const ob = node(cols[other] ?? 0, paths[b]?.ix[other] ?? 0)?.pos ?? 0
        const ta = node(cols[2 - other] ?? 0, paths[a]?.ix[2 - other] ?? 0)?.pos ?? 0
        const tb = node(cols[2 - other] ?? 0, paths[b]?.ix[2 - other] ?? 0)?.pos ?? 0
        return oa - ob || ta - tb
      })
      let y = nd.y1
      for (const pi of list) {
        const h = (paths[pi]?.n ?? 0) * k
        const s = st[pi]
        if (s !== undefined) {
          s[slot[0]] = y
          s[slot[1]] = y - h
        }
        y -= h
      }
    }
  }
  const last = cols[cols.length - 1] ?? 2
  stack(0, 'out', [1, 2])
  if (!twoStage) {
    stack(1, 'in', [4, 5])
    stack(1, 'out', [6, 7])
  }
  stack(last, 'in', [9, 10])
  paths.forEach((p, pi) => {
    const s = st[pi]
    if (s === undefined) return
    s[0] = XS[0] ?? 0
    s[3] = twoStage ? NaN : (XS[1] ?? 0)
    s[8] = XS[2] ?? 0
    s[11] = threeD ? ((node(0, p.ix[0] ?? 0)?.pos ?? 0) - (nodes[0]?.length ?? 1) / 2) * 0.06 : 0
  })
  // particles where they rest; the group is the path (the page moves them along it)
  const tmp = new Float32Array(4)
  for (const i of recs) {
    const p = pathOf[i] ?? 0
    const s = st[p]
    if (s === undefined) continue
    along(s, i, rest(i), tmp, 0, threeD)
    out.target.set([tmp[0] ?? 0, tmp[1] ?? 0, tmp[2] ?? 0, 1], i * 4)
    out.color[i] = spaceColour(node(0, paths[p]?.ix[0] ?? 0)?.key ?? NONE16)
    out.group[i] = p
  }
  // ribbons per link and node bars
  const ribbon = (
    a: number,
    b: number,
    x0: number,
    x1: number,
    a0: number,
    a1: number,
    b0: number,
    b1: number,
  ) => {
    const top: number[] = []
    const bot: number[] = []
    for (let s = 0; s <= 24; s++) {
      const v = s / 24
      const e = v * v * (3 - 2 * v)
      const x = x0 + (x1 - x0) * v
      top.push(x, a0 + (b0 - a0) * e, 0)
      bot.unshift(x, a1 + (b1 - a1) * e, 0)
    }
    return [...top, ...bot, top[0] ?? 0, top[1] ?? 0, 0]
  }
  for (const l of links) {
    // the band of this link at both ends: the union of its paths' slots
    let a0 = -Infinity
    let a1 = Infinity
    let b0 = -Infinity
    let b1 = Infinity
    const sa = cols.indexOf(l.ac)
    const sb = cols.indexOf(l.bc)
    paths.forEach((p, pi) => {
      if (p.ix[sa] !== l.ai || p.ix[sb] !== l.bi) return
      const s = st[pi]
      if (s === undefined) return
      const [ia0, ia1] = l.ac === 0 ? [1, 2] : [6, 7]
      const [ib0, ib1] = l.bc === last ? [9, 10] : [4, 5]
      a0 = Math.max(a0, s[ia0] ?? 0)
      a1 = Math.min(a1, s[ia1] ?? 0)
      b0 = Math.max(b0, s[ib0] ?? 0)
      b1 = Math.min(b1, s[ib1] ?? 0)
    })
    const color = spaceColour(node(0, l.ac === 0 ? l.ai : 0)?.key ?? NONE16)
    out.anchors.push(
      line(
        `l${String(l.ac)}-${String(l.ai)}-${String(l.bc)}-${String(l.bi)}`,
        ribbon(0, 0, XS[l.ac] ?? 0, XS[l.bc] ?? 0, a0, a1, b0, b1),
        l.ac === 0 ? { c: color, w: 1, a: 0.35, fill: 0.1 } : { c: -1, w: 1, a: 0.12, fill: 0.05 },
      ),
    )
  }
  const labels: Anchor[] = []
  for (const col of cols)
    for (const nd of nodes[col] ?? []) {
      const x = XS[col] ?? 0
      out.anchors.push(
        line(
          `n${String(col)}-${String(nd.key)}`,
          [x - 0.012, nd.y0, 0, x - 0.012, nd.y1, 0, NaN, NaN, NaN, x + 0.012, nd.y0, 0, x + 0.012, nd.y1, 0],
          {
            c: col === 0 ? spaceColour(nd.key) : -2,
            w: 1,
            a: 0.9,
          },
        ),
      )
      labels.push({
        key: `n${String(col)}:${String(nd.key)}`,
        label: nd.label,
        // beside its node bar, never on the column: sources left, the rest right
        x: col === 0 ? x - 0.05 : x + 0.05,
        y: (nd.y0 + nd.y1) / 2,
        z: 0,
        count: nd.n,
        kind: col === 0 ? 'row' : 'legend',
        ...(col === 0 ? { c: spaceColour(nd.key) } : {}),
      })
    }
  out.anchors.push(...labels)
  // the flowing paths for the page (group id = path index)
  st.forEach((s, pi) => {
    out.anchors.push({
      key: `flow:${String(pi)}`,
      label: '',
      x: 0,
      y: 0,
      z: 0,
      count: 0,
      kind: 'flow',
      g: pi,
      path: s,
    })
  })
  out.anchors.push(room('l', (XS[0] ?? 0) - 0.85, XS[0] ?? 0), room('r', XS[2] ?? 0, (XS[2] ?? 0) + 0.85))
  parkOthers(c, out)
  out.sentence = flowAnswer(c, meta, recs)
  out.sentence['stages'] = cols.length
  // the answer's subject: its space and the project most of it ends up in
  for (const a of out.anchors)
    if (
      (a.key.startsWith('n0:') && a.label === out.sentence['space']) ||
      (a.key.startsWith('n1:') && a.label === out.sentence['project'])
    )
      a.hi = true
  return out
}

/** "Most of {space} ends up in {project}, {n} entries, mostly as {kind}." Largest space; its largest
 *  project; that project's most common kind there (ties alphabetical). */
export function flowAnswer(c: Columns, meta: VizMeta, recs: number[]): Record<string, number | string> {
  const sp = new Map<number, number>()
  for (const i of recs) sp.set(c.space[i] ?? NONE16, (sp.get(c.space[i] ?? NONE16) ?? 0) + 1)
  const spName = (k: number): string => (k === NONE16 ? 'Not in a space' : (meta.spaces[k]?.name ?? ''))
  // "Not in a space" is never the answer's hero while a real space exists (D-061)
  const real = [...sp.entries()].filter((e) => e[0] !== NONE16)
  const S = argmaxBy(
    real.length > 0 ? real : [...sp.entries()],
    (e) => e[1],
    (e) => spName(e[0]),
  )
  if (S === undefined) return { empty: 1 }
  const pr = new Map<number, number>()
  for (const i of recs)
    if ((c.space[i] ?? NONE16) === S[0] && (c.project[i] ?? NONE16) !== NONE16)
      pr.set(c.project[i] ?? 0, (pr.get(c.project[i] ?? 0) ?? 0) + 1)
  const prName = (k: number): string => meta.projects[k]?.name ?? ''
  const P = argmaxBy(
    [...pr.entries()],
    (e) => e[1],
    (e) => prName(e[0]),
  )
  const kd = new Map<number, number>()
  for (const i of recs)
    if ((c.space[i] ?? NONE16) === S[0] && (P === undefined || (c.project[i] ?? NONE16) === P[0]))
      kd.set(c.kind[i] ?? 0, (kd.get(c.kind[i] ?? 0) ?? 0) + 1)
  const K = argmaxBy(
    [...kd.entries()],
    (e) => e[1],
    (e) => meta.kinds[e[0]] ?? 'none',
  )
  return {
    space: spName(S[0]),
    project: P === undefined ? '' : prName(P[0]),
    n: P === undefined ? S[1] : P[1],
    kind: meta.kinds[K?.[0] ?? 0] ?? 'none',
  }
}

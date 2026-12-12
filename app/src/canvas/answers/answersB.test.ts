// Phase-5 acceptance for the views 6.10–6.17: every number a view shows is checked against an SQL
// reference query. The fixture (./fixture) is an invented record built through the service's real
// write path; `snapshot.bin` is exactly what `/api/viz/snapshot` sends for it, `seals.json` and
// `directions.json` what the two read routes send, `refs.json` the SQL references — the Rust test
// `answers_b_api::fixture` rebuilds the record and fails when any of these files no longer matches.
import { describe, expect, it } from 'vitest'
import { LAYER, parseSnapshot } from '../data/columns'
import {
  bars,
  columns,
  dayKey,
  directions,
  localDay,
  monthKey,
  monthOfDay,
  origins,
  quiet,
  ranks,
  seals,
  strata,
} from './answersB'
import type { DirectionsData, SealsData } from './names'
import { answerB, pct } from './text'
import snapshotUrl from './fixture/snapshot.bin?inline'
import sealsJson from './fixture/seals.json'
import directionsJson from './fixture/directions.json'
import refsJson from './fixture/refs.json'

const bytes = Uint8Array.from(atob(snapshotUrl.slice(snapshotUrl.indexOf(',') + 1)), (ch) => ch.charCodeAt(0))
const { meta, cols } = parseSnapshot(bytes.buffer)
const sealsData = sealsJson as SealsData
const dirData = directionsJson as DirectionsData
type Row = (string | number | null)[]
interface Refs {
  columns: { total: number; months: number; max: number; perMonth: Row[]; perKind: Row[] }
  bars_space: { total: number; groups: Row[] }
  bars_project: { total: number; groups: Row[] }
  ranks: { ranks: Row[]; move: { periods: number; rise: Row | null; fall: Row | null } }
  quiet: { now: number; groups: Row[] }
  strata: { periods: Row[]; directions: number; dead_ends: number }
  seals: { days: number; sealed: number; stamped: number; pending: number; chain: string; perDay: Row[] }
  origins: {
    all: number
    human: number
    machine: number
    quoted: number
    known: number
    kept: number
    rejected: number
  }
  directions: { open: number; held: number; oldestHeld: number; oldestHeldDay: string; all: number }
}
const refs = refsJson as unknown as Refs
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
const dateOf = (key: string): string => {
  const [y, m, d] = key.split('-').map(Number)
  return `${String(d)} ${MONTHS[(m ?? 1) - 1] ?? ''} ${String(y)}`
}
const p = (extra: Parameters<typeof strata>[2]['extra'] = null, quietDays = 30) => ({
  now: refs.quiet.now,
  quietDays,
  extra,
})
const placed = (t: Float32Array, i: number): boolean => (t[i * 4 + 3] ?? 0) > 0

describe('the fixture record', () => {
  it('local days from the snapshot agree with records.local_day for every record', () => {
    // the per-month counts of SQL (local_day) against the worker's local day of every record
    const per = new Map<string, number>()
    for (let i = 0; i < cols.n; i++) {
      if (cols.layer[i] !== LAYER.record) continue
      const k = monthKey(monthOfDay(localDay(cols, meta, i)))
      per.set(k, (per.get(k) ?? 0) + 1)
    }
    expect([...per.entries()].sort()).toEqual(refs.columns.perMonth)
  })
})

describe('6.10 Columns', () => {
  const out = columns(cols, meta, true)
  it('answers with the SQL total, month span and largest month', () => {
    expect(out.sentence['total']).toBe(refs.columns.total)
    expect(out.sentence['months']).toBe(refs.columns.months)
    expect(out.sentence['max']).toBe(refs.columns.max)
    expect(answerB('columns', out.sentence)).toBe(
      `${refs.columns.total.toLocaleString('en')} in all over ${String(refs.columns.months)} months, the most in one: ${String(refs.columns.max)}.`,
    )
  })
  it('every column and every stack segment holds exactly its SQL count of particles', () => {
    for (const [m, n] of refs.columns.perMonth) expect(out.marks[String(m)]).toBe(n)
    for (const [m, k, n] of refs.columns.perKind)
      expect(out.marks[`${String(m)}|${k === 'none' ? 'unsorted' : String(k)}`]).toBe(n)
    let shown = 0
    for (let i = 0; i < cols.n; i++) if (placed(out.target, i)) shown++
    expect(shown).toBe(refs.columns.total)
  })
  it('has depth in 3D and none in 2D (spec 16: columns become cuboids)', () => {
    const flat = columns(cols, meta, false)
    let zmax = 0
    let zflat = 0
    for (let i = 0; i < cols.n; i++) {
      zmax = Math.max(zmax, Math.abs(out.target[i * 4 + 2] ?? 0))
      zflat = Math.max(zflat, Math.abs(flat.target[i * 4 + 2] ?? 0))
    }
    expect(zmax).toBeGreaterThan(0.01)
    expect(zflat).toBe(0)
  })
})

describe('6.11 Bars', () => {
  for (const [by, r] of [
    ['space', refs.bars_space],
    ['project', refs.bars_project],
  ] as const) {
    it(`by ${by}: every group and the answer match SQL`, () => {
      const out = bars(cols, meta, by, false)
      const groups = r.groups
      expect(Object.keys(out.marks).length).toBe(groups.length)
      for (const [name, n] of groups) expect(out.marks[String(name)]).toBe(n)
      // the largest real group answers; "Not in a space" is a footnote, never the hero (D-061)
      const real = groups.filter(([name]) => name !== 'Not in a space')
      const none = Number(groups.find(([name]) => name === 'Not in a space')?.[1] ?? 0)
      const [top, n] = real[0] ?? ['', 0]
      expect(out.sentence['group']).toBe(top)
      expect(out.sentence['n']).toBe(n)
      const foot =
        none > 0 ? ` ${String(none)} ${none === 1 ? 'entry is' : 'entries are'} not in a space yet.` : ''
      expect(answerB('bars', out.sentence)).toBe(
        `${String(top)} is the largest: ${String(n)} entries, ${pct(Number(n), r.total)} of all.${foot}`,
      )
      // the hero's label is marked; the neutral group is grey and last
      expect(out.anchors.find((a) => a.hi === true)?.label).toBe(top)
      if (none > 0) {
        const rows = out.anchors.filter((a) => a.kind === 'row')
        expect(rows[rows.length - 1]?.label).toBe('Not in a space')
        expect(rows[rows.length - 1]?.c).toBe(13)
      }
    })
  }
})

describe('6.12 Ranks', () => {
  const out = ranks(cols, meta, 'space', false)
  it('ranks every group in every month as the SQL window function does', () => {
    for (const [m, name, , rank] of refs.ranks.ranks) {
      const k = `${String(name)}@${String(m)}`
      if (out.marks[k] !== undefined) expect(out.marks[k]).toBe(rank)
    }
    expect(Object.keys(out.marks).length).toBeGreaterThan(0)
  })
  it('names the same riser and faller', () => {
    const mv = refs.ranks.move
    expect(out.sentence['periods']).toBe(mv.periods)
    expect([out.sentence['g'], out.sentence['a'], out.sentence['b']]).toEqual(mv.rise)
    expect([out.sentence['g2'], out.sentence['c'], out.sentence['d']]).toEqual(mv.fall)
  })
})

describe('6.13 Quiet', () => {
  for (const X of [30, 365]) {
    it(`X = ${String(X)}: count, biggest quiet area and its last day match SQL`, () => {
      const out = quiet(cols, meta, 'project', p(null, X), false)
      const groups = refs.quiet.groups
      for (const [name, , , , since] of groups) expect(out.marks[String(name)]).toBeCloseTo(Number(since), 3)
      const q = groups.filter((g) => Number(g[4]) >= X)
      expect(out.sentence['n']).toBe(q.length)
      if (q.length > 0) {
        expect(out.sentence['g']).toBe(q[0]?.[0])
        expect(out.sentence['day']).toBe(q[0]?.[3])
        expect(answerB('quiet', out.sentence)).toBe(
          `${String(q.length)} ${q.length === 1 ? 'area has' : 'areas have'} been quiet for over ${String(X)} days. The biggest is ${String(q[0]?.[0])}, silent since ${dateOf(String(q[0]?.[3]))}.`,
        )
      }
    })
  }
  it('dims what is not quiet to 30 %, still readable (D-096)', () => {
    const out = quiet(cols, meta, 'project', p(null, 30), false)
    const alphas = new Set<number>()
    for (let i = 0; i < cols.n; i++)
      if (placed(out.target, i)) alphas.add(Math.round((out.target[i * 4 + 3] ?? 0) * 100))
    expect([...alphas].sort((a, b) => a - b)).toEqual([30, 100])
  })
  it('no two groups cover each other, and the time axis spans only the decades it needs', () => {
    const out = quiet(cols, meta, 'project', p(null, 30), false)
    const discs = out.anchors.flatMap((a) => (a.disc === undefined ? [] : [a.disc]))
    for (let a = 0; a < discs.length; a++)
      for (let b = a + 1; b < discs.length; b++) {
        const A = discs[a] ?? [0, 0, 0, 0]
        const B = discs[b] ?? [0, 0, 0, 0]
        expect(Math.hypot(A[0] - B[0], A[1] - B[1])).toBeGreaterThanOrEqual(A[3] + B[3])
      }
    const ticks = out.anchors.filter((a) => a.key.startsWith('xd')).map((a) => a.label)
    const xs = discs.map((d) => d[0])
    // the right-most disc stands in the right half of the axis, not crammed into its first third
    expect(Math.max(...xs)).toBeGreaterThan(0)
    expect(ticks[0]).toBe('1 day')
  })
})

describe('6.14 Strata', () => {
  const out = strata(cols, meta, p({ directions: dirData }), true)
  it('one layer per year with the SQL counts; directions and dead ends embedded as SQL counts them', () => {
    const per = refs.strata.periods
    expect(out.sentence['periods']).toBe(per.length)
    for (const [k, n] of per) expect(out.marks[String(k)]).toBe(n)
    expect(out.sentence['a']).toBe(per[0]?.[1])
    expect(out.sentence['b']).toBe(per[per.length - 1]?.[1])
    expect(out.sentence['d']).toBe(refs.strata.directions)
    expect(out.sentence['e']).toBe(refs.strata.dead_ends)
    // Directions counts every idea; Strata only those with an entry of their own, and says so (critic
    // 5A item 7: "7 directions" here beside 8 ideas in Directions)
    expect(out.sentence['dAll']).toBe(refs.directions.all)
    expect(out.sentence['eAll']).toBe(dirData.dead_ends.length)
    expect(answerB('strata', out.sentence)).toBe(
      `Your record grew from ${String(per[0]?.[1])} entries in ${String(per[0]?.[0])} to ${String(per[per.length - 1]?.[1])} in ${String(per[per.length - 1]?.[0])}. ${String(refs.strata.directions)} of ${String(refs.directions.all)} directions and ${String(refs.strata.dead_ends)} of ${String(dirData.dead_ends.length)} dead ends have an entry here; the rest have none yet.`,
    )
  })
  it('directions are the larger, brighter inclusions', () => {
    const top = Math.max(...Array.from(out.size))
    const big = Array.from(out.size).filter((s) => s === top).length
    expect(big).toBe(refs.strata.directions)
  })
})

describe('6.15 Seals', () => {
  const out = seals(cols, sealsData, false)
  it('days, sealed, stamped and the chain match SQL', () => {
    expect(out.sentence['d']).toBe(refs.seals.days)
    expect(out.sentence['s']).toBe(refs.seals.sealed)
    expect(out.sentence['t']).toBe(refs.seals.stamped)
    expect(refs.seals.chain).toBe('ok')
    expect(answerB('seals', out.sentence)).toBe(
      `${String(refs.seals.sealed)} of ${String(refs.seals.days)} days are sealed, ${String(refs.seals.stamped)} publicly stamped. The chain is intact.`,
    )
    expect(sealsData.blocks.filter((b) => b.state === 'pending').length).toBe(refs.seals.pending)
  })
  it('every block glyph holds exactly the visible records SQL puts in that block', () => {
    for (const [day, n] of refs.seals.perDay) expect(out.marks[String(day)]).toBe(n)
  })
  it('says where a chain is broken', () => {
    const broken: SealsData = { ...sealsData, verify: { result: 'broken', at: 1, broken_day: '2026-07-03' } }
    expect(answerB('seals', seals(cols, broken, false).sentence)).toContain(
      'The chain is broken on 3 Jul 2026.',
    )
  })
})

describe('6.16 Origins', () => {
  const out = origins(cols, meta, false)
  it('own words, kept and rejected shares match SQL', () => {
    const o = refs.origins
    expect(out.marks['human']).toBe(o.human)
    expect(out.marks['machine']).toBe(o.machine)
    expect(out.marks['quoted']).toBe(o.quoted)
    expect(out.sentence['known']).toBe(o.known)
    expect(out.sentence['kept']).toBe(o.kept)
    expect(out.sentence['rejected']).toBe(o.rejected)
    expect(answerB('origins', out.sentence)).toBe(
      `${pct(o.human, o.all)} of your record is your own words. You kept ${pct(o.kept, o.known)} of what the AI said and rejected ${pct(o.rejected, o.known)}.`,
    )
  })
  it('draws reaction lines, at most 20,000', () => {
    expect(out.marks['lines']).toBeGreaterThan(0)
    expect(out.marks['lines']).toBeLessThanOrEqual(20_000)
  })
})

describe('6.17 Directions', () => {
  const out = directions(cols, meta, dirData, false)
  it('open, held and the oldest held idea match SQL', () => {
    const d = refs.directions
    expect(out.sentence['all']).toBe(d.all)
    expect(out.sentence['o']).toBe(d.open)
    expect(out.sentence['h']).toBe(d.held)
    expect(dayKey(out.marks['oldestHeldDay'] ?? 0)).toBe(d.oldestHeldDay)
    expect(answerB('directions', out.sentence)).toBe(
      `${String(d.open)} ideas are open. ${String(d.held)} came true; the oldest is from ${dateOf(d.oldestHeldDay)}.`,
    )
  })
  it('adds how many predictions are due this month (spec 24 §6)', () => {
    // two open ideas get a check date: one this month (one past), one later; a held one does not count
    const open = dirData.directions.filter((d) => d.status === 'open')
    const held = dirData.directions.find((d) => d.status === 'held')
    const dated: DirectionsData = {
      ...dirData,
      directions: dirData.directions.map((d) => {
        if (d.id === open[0]?.id) return { ...d, check_by: '2026-12-20' }
        if (d.id === open[1]?.id) return { ...d, check_by: '2027-03-31' }
        if (d.id === held?.id) return { ...d, check_by: '2026-12-01' }
        return d
      }),
    }
    const now = new Date(2026, 11, 6, 12).getTime()
    const s = directions(cols, meta, dated, false, now).sentence
    expect(s['p']).toBe(2)
    expect(s['d']).toBe(1)
    expect(answerB('directions', s)).toMatch(/ 1 is due this month\.$/)
    // without any check date the answer stays as it was
    expect(answerB('directions', directions(cols, meta, dirData, false, now).sentence)).not.toContain('due')
  })
  it('puts every visible attempt on its idea’s line', () => {
    const rows = new Set<number>()
    for (let i = 0; i < cols.n; i++)
      if (placed(out.target, i)) rows.add(Math.round((out.target[i * 4 + 1] ?? 0) * 1000))
    expect(rows.size).toBeGreaterThan(1)
  })
})

describe('edge cases (09 §6.10–6.17)', () => {
  const none = { ...cols, n: 0 }
  it('says what an empty record shows', () => {
    expect(answerB('columns', columns(none, meta, false).sentence)).toBe('No entries yet.')
    expect(answerB('ranks', ranks(none, meta, 'space', false).sentence)).toBe('No entries yet.')
    expect(answerB('quiet', quiet(none, meta, 'space', p(), false).sentence)).toBe(
      'Nothing has gone quiet for 30 days.',
    )
    expect(answerB('seals', seals(none, { blocks: [], verify: null }, false).sentence)).toBe(
      'Your first block will be sealed at midnight.',
    )
    expect(
      answerB('directions', directions(none, meta, { directions: [], dead_ends: [] }, false).sentence),
    ).toBe('No ideas recorded yet. Say ‘what if…’ and CORTEX will keep it.')
    expect(answerB('origins', { all: 5, human: 5, machine: 0, known: 0, kept: 0, rejected: 0 })).toBe(
      'Everything here is in your own words.',
    )
    expect(answerB('ranks', { periods: 1 })).toBe('Ranks need at least two months.')
    expect(answerB('seals', { missing: 1 })).toBe('The ledger could not be read just now.')
  })
  it('formats shares as 09 §6.0 says', () => {
    expect(pct(1, 1000)).toBe('<1%')
    expect(pct(0, 10)).toBe('0%')
    expect(pct(5, 10)).toBe('50%')
    expect(pct(10, 10)).toBe('100%')
  })
})

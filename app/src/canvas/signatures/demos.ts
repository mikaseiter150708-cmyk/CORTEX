// `cortex demo <name>` inside the page (09 §12): each signature of phase 2 played once after boot,
// on the engine clock, so film mode (virtual clock) records it frame-exactly. Durations are published
// on `window.__cortexDemo` for the recorder; `done` turns true at the end.
import { useStore } from '../../lib/store'
import { director, mark } from '../director/Director'
import type { Engine } from '../engine/Engine'
import { project } from '../engine/math'
import { textFor, vizIndex, windowStats } from '../vizIndex'
import { recordAxis } from '../timeAxis'
import { useViz } from '../vizStore'
import { sparkState } from '../Sparks'
import { birthPlan } from './birth'
import { searchNums } from '../../lib/api'
import { think, thinkDone, thinkHits } from '../../ai/fx'
import { newLesson, useAi } from '../../ai/store'
import { oidOfNum, showInWindow } from '../../ai/window'
import { periodOf } from '../../ai/talk'
import { RANGE_DEMO_SECONDS, runRangeDemo } from '../range/demos'
import { LAB_DEMO_SECONDS, runLabDemo } from '../lab/demos'
import { AGENT_DEMO_SECONDS, runAgentDemo } from '../../agents/demos'
import { ANSWER_B_DEMO_SECONDS, runAnswerDemo as runAnswerBDemo } from '../answers/demos'
import { ANSWER_DEMO_SECONDS, runAnswerDemo } from '../answers/demo'
import { ALIVE_DEMO_SECONDS, runAliveDemo } from './alive'

declare global {
  interface Window {
    __cortexDemo?: { name: string; seconds: number; done: boolean }
  }
}

export const DEMO_SECONDS: Record<string, number> = {
  boot: 0.5,
  birth: 10.5,
  morph: 2.2,
  dimension: 3.4,
  click: 1.4,
  magnet: 3.5,
  search: 2.6,
  scrub: 3.8,
  panels: 2.4,
  // memory scenarios of spec 20 §2 (scripts/ramcheck.mjs), not signatures
  ramload: 12,
  round: 100,
  // every form once, for the look comparison of spec 20 §3.5
  forms: 19.5,
  // the demo film of 09 §11.3 (24 s, its default cut): the views in order; the words and the frame
  // (window or punch-in) are laid over it by scripts/demo.mjs --aspect from demo/film.yaml
  film: 24,
  // phase 4 (09 §9.7, §9.8, §9.10, §9.14): the AI thinks, answers, a new lesson, an undo backwards
  // each runs until the brain is back to normal (critic round 1: the films ended before it was)
  aithink: 7.2,
  aianswer: 8.0,
  newlesson: 7.2,
  undo: 7.6,
  // the Range views of spec 19, one film each
  ...RANGE_DEMO_SECONDS,
  // the phase-8 views and the CRT start (D-065)
  ...LAB_DEMO_SECONDS,
  // the phase-6 views: Constellation, Pipeline, Code Swarm, Agent Ops (13 §3, 14 §5)
  ...AGENT_DEMO_SECONDS,
  // the answer views 6.10–6.17, one film each
  ...ANSWER_B_DEMO_SECONDS,
  // the ANSWERS 6.1–6.9, one film each (answers/demo.ts)
  ...ANSWER_DEMO_SECONDS,
  // phase 6 (09 §9.11–9.13, §9.22): seal crystallisation, time-stamp beam, proof fold, screensaver
  ...ALIVE_DEMO_SECONDS,
}

/** The question the AI demos ask (the demo record knows it). */
const DEMO_QUERY = 'merge queue'

/** The question of the "AI thinks" film: its hits lie across both sides of the brain (115 conversations of three sources), so
 *  the sparks run a visible chain across the branches (critic round 2: the merge queue's hits sat as two or
 *  three dots at one branch tip). */
const THINK_QUERY = 'replication test'

/** The form of the undo film: the wheel, months around a ring, where a period reads as the ring
 *  narrowing (Clusters and Spheres group by space as soon as there is one, and a record with a single
 *  small space shows one ball there) */
const UNDO_FORM = 'wheel'

/** The eight forms in the order of the lens, for the round trip of the leak test. */
const FORMS = ['grid', 'ribbon', 'wheel', 'spheres', 'shells', 'clusters', 'folders', 'anatomy'] as const

/** Run `step(u)` every frame for `seconds` of engine time (u from 0 to 1). */
function during(e: Engine, seconds: number, step: (u: number) => void): void {
  const t0 = e.simTime
  const f = (): void => {
    const u = Math.min(1, (e.simTime - t0) / seconds)
    step(u)
    if (u >= 1) e.frameListeners.delete(f)
  }
  e.frameListeners.add(f)
}

/** The record particle whose target lies closest to a screen point (CSS px). */
function nearestRecord(e: Engine, x: number, y: number): number {
  const l = vizIndex.layout
  if (l === null) return -1
  const m = e.camera.viewProj
  const w = e.canvas.clientWidth
  const h = e.canvas.clientHeight
  let best = -1
  let bd = Infinity
  for (let i = 0; i < l.count; i++) {
    if (vizIndex.layers[i] !== 0 || (l.target[i * 4 + 3] ?? 0) <= 0) continue
    const p = project(m, [l.target[i * 4] ?? 0, l.target[i * 4 + 1] ?? 0, l.target[i * 4 + 2] ?? 0])
    if (p[3] <= 0) continue
    const sx = ((p[0] / p[3]) * 0.5 + 0.5) * w
    const sy = (1 - ((p[1] / p[3]) * 0.5 + 0.5)) * h
    const d = Math.hypot(sx - x, sy - y)
    if (d < bd) {
      bd = d
      best = i
    }
  }
  return best
}

/** Film mode has no system cursor: the demos show where the pointer is (09 §12). */
function demoCursor(at: [number, number, number] | null): void {
  useViz.getState().setDemoCursor(at)
}

/** Birth sparks and counters (09 §9.2): one spark per k entries so that at most ~600 fly per second;
 *  the split-flap counters count what has arrived, exactly, every 0.3 s. */
function startSparks(e: Engine, delays: Float32Array): void {
  const t0 = e.simTime
  const layers = vizIndex.layers
  const rec: number[] = []
  const conv: number[] = []
  // only data: the layout also holds the anatomy's structure nodes (beyond the data), which are neither
  // records nor conversations (critic round 6: 62,039 "conversations")
  for (let i = 0; i < Math.min(delays.length, layers.length); i++) {
    if (layers[i] === 0) rec.push(i)
    else if (layers[i] === 10) conv.push(i)
  }
  rec.sort((a, b) => (delays[a] ?? 0) - (delays[b] ?? 0))
  const span = Math.max(0.5, (delays[rec[rec.length - 1] ?? 0] ?? 0) - (delays[rec[0] ?? 0] ?? 0))
  const k = Math.max(1, Math.ceil(rec.length / (600 * span)))
  const picked = rec.filter((_, j) => j % k === 0)
  const oids = new Int32Array(picked)
  const arrive = new Float32Array(picked.map((i) => delays[i] ?? 0))
  const dur = new Float32Array(picked.map((i) => 0.9 + 0.5 * (((i * 2654435761) >>> 0) / 4294967296)))
  sparkState.plan = { t0, oids, arrive, dur }
  const recT = Float32Array.from(rec.map((i) => delays[i] ?? 0))
  const convT = Float32Array.from(conv.map((i) => delays[i] ?? 0)).sort()
  const srcFirst = new Map<number, number>()
  for (const i of rec) {
    const s = vizIndex.source[i] ?? 0
    const d = delays[i] ?? 0
    if (!srcFirst.has(s) || d < (srcFirst.get(s) ?? Infinity)) srcFirst.set(s, d)
  }
  const countBelow = (arr: Float32Array, x: number): number => {
    let lo = 0
    let hi = arr.length
    while (lo < hi) {
      const m = (lo + hi) >> 1
      if ((arr[m] ?? 0) <= x) lo = m + 1
      else hi = m
    }
    return lo
  }
  let last = -1
  const set = useViz.getState().setBirthCounts
  set({ records: 0, conversations: 0, sources: 0 })
  during(e, 9.5, (u) => {
    const tau = u * 9.5
    const step = Math.floor(tau / 0.3)
    if (step === last && u < 1) return
    last = step
    let sources = 0
    for (const d of srcFirst.values()) if (d <= tau) sources++
    set({ records: countBelow(recT, tau), conversations: countBelow(convT, tau), sources })
  })
  director.after(10.3, () => {
    sparkState.plan = null
    set(null)
  })
}

export function runDemo(name: string, e: Engine): void {
  const seconds = DEMO_SECONDS[name] ?? 1
  window.__cortexDemo = { name, seconds, done: false }
  e.governor.resetStats() // frame statistics of the demo only
  mark(`demo-${name}`, 'start')
  director.after(seconds, () => {
    mark(`demo-${name}`, 'done')
    if (window.__cortexDemo !== undefined) window.__cortexDemo.done = true
  })
  const w = e.canvas.clientWidth
  const h = e.canvas.clientHeight
  switch (name) {
    case 'birth': {
      const l = vizIndex.layout
      if (l === null) return
      const plan = birthPlan(l, vizIndex.layers, vizIndex.t)
      e.setLayout(l, { from: plan.from, delays: plan.delays, duration: 9.2, camera: false })
      startSparks(e, plan.delays)
      // the outline arrives with the crown (phase C, from 3.4 s), the labels once it is half grown
      const outline = useViz.getState().view.outline
      e.outlineAlpha = 0
      director.after(3.4, () => {
        during(e, 4.0, (u) => {
          e.outlineAlpha = outline * u * u
        })
      })
      director.after(6.6, () => {
        useViz.getState().setBootPhase('done')
      })
      return
    }
    case 'morph':
      useViz.getState().setForm('clusters')
      return
    case 'dimension': {
      useViz.getState().setForm('clusters')
      director.after(0.4, () => {
        useViz.getState().setSpec({ dims: 2 })
      })
      director.after(1.9, () => {
        useViz.getState().setSpec({ dims: 3 })
      })
      return
    }
    case 'click': {
      // a click on a real entry near the middle of the form: ring, push, spring back, the point pops
      // and flashes, the inspector slides in at 180 ms (09 §9.5)
      const oid = nearestRecord(e, w * 0.5, h * 0.45)
      if (oid < 0) {
        e.shock(e.worldAt(w * 0.5, h * 0.42))
        return
      }
      const l = vizIndex.layout
      const at: [number, number, number] =
        l === null
          ? e.worldAt(w * 0.5, h * 0.45)
          : [l.target[oid * 4] ?? 0, l.target[oid * 4 + 1] ?? 0, l.target[oid * 4 + 2] ?? 0]
      demoCursor(at)
      e.shock(at)
      e.select(oid)
      director.after(0.18, () => {
        void textFor(oid).then((it) => {
          if (it !== null) void useStore.getState().select(it.id)
        })
      })
      return
    }
    case 'magnet':
      // the pointer sweeps across the cord and the branches, where the few pixels of give (09 §9.6: at
      // most 6 px) can be seen; the dense crown hides them (critic round 6: magnet not visible)
      during(e, 3.2, (u) => {
        const x = w * (0.22 + 0.56 * u)
        const y = h * (0.6 + 0.05 * Math.sin(u * Math.PI * 2))
        const at = u < 1 ? e.worldAt(x, y) : null
        e.setPointer(at, 900)
        demoCursor(at)
      })
      return
    case 'search':
      useStore.getState().setQuery('merge queue')
      void useStore.getState().search('merge queue')
      return
    case 'scrub': {
      // the window end runs through the record along the histogram's axis (gaps are short breaks there),
      // so particles appear in date order and the brush, picture and count stay together; the count
      // follows every 500 ms (09 §9.21)
      const axis = recordAxis(240)
      if (axis === null) return
      let lastStep = -1
      during(e, 3.4, (u) => {
        const end = axis.t(u * axis.width)
        const win: [number, number] | null = u >= 1 ? null : [axis.lo, end]
        e.timeWindow = win ?? [-1e9, 1e9]
        useViz.setState({ demoRange: win })
        const step = Math.floor((u * 3.4) / 0.5)
        if (step !== lastStep || u >= 1) {
          lastStep = step
          if (win === null) useViz.getState().setWindowCount(null)
          else {
            const st = windowStats(win[0], win[1])
            useViz.getState().setWindowCount(st.count, st.sources)
          }
        }
      })
      return
    }
    case 'panels':
      // the answer text scrambles with the form change, then the VIEW drawer glides in
      useViz.getState().setForm('wheel')
      director.after(1.2, () => {
        useViz.getState().setDrawer(true)
      })
      return
    case 'ramload': {
      // full load (20 §2): morph, shockwave with the inspector, search, a second morph with the VIEW
      // drawer open, dimension change — everything that allocates, in twelve seconds
      const st = useViz.getState()
      st.setForm('clusters')
      director.after(2.4, () => {
        const at = e.worldAt(w * 0.5, h * 0.45)
        const oid = nearestRecord(e, w * 0.5, h * 0.45)
        e.shock(at)
        if (oid >= 0) {
          e.select(oid)
          void textFor(oid).then((it) => {
            if (it !== null) void useStore.getState().select(it.id)
          })
        }
      })
      director.after(4.0, () => {
        useStore.getState().setQuery('merge queue')
        void useStore.getState().search('merge queue')
      })
      director.after(6.4, () => {
        useViz.getState().setForm('wheel')
        useViz.getState().setDrawer(true)
      })
      director.after(8.8, () => {
        useViz.getState().setForm('clusters')
        useViz.getState().setSpec({ dims: 2 })
      })
      director.after(10.4, () => {
        useViz.getState().setSpec({ dims: 3 })
      })
      return
    }
    case 'forms': {
      FORMS.forEach((form, i) => {
        director.after(i * 2.4, () => {
          useViz.getState().setForm(form)
        })
      })
      return
    }
    case 'film': {
      // 09 §11.3, re-cut after critic 7A finding 5: Anatomy turning → Clock → Chord → an AI asks (its
      // quote and recall sparks) → Your AI answers that very question with its numbered sources →
      // Clusters 3D → Grid → Ribbon, then the end card of the frame. The lens panel stays closed: no
      // counts that read "0 folders" or "lens needs embeddings", no text caught mid-scramble.
      const v = useViz.getState()
      v.setLens({ closed: true })
      v.setView({ turning: true })
      const at = (t: number, f: () => void): void => {
        director.after(t, f)
      }
      const question = `Why does the ${THINK_QUERY} fail on the slow device?`
      at(5.0, () => {
        useViz.getState().setForm('clock')
      })
      at(7.0, () => {
        useViz.getState().setForm('chord')
      })
      const hits = searchNums(THINK_QUERY).catch(() => new Uint32Array(0))
      at(9.5, () => {
        think(question, 'claude-code')
      })
      at(9.8, () => {
        void hits.then((nums) => {
          thinkHits(Array.from(nums.slice(0, 200), (n) => oidOfNum(n)))
        })
      })
      at(11.4, () => {
        thinkDone()
        // the answer to the question just asked, with the entries it stands on (D-110)
        useAi.getState().setOpen(true)
        void useAi.getState().send(question)
      })
      at(16.5, () => {
        useAi.getState().setOpen(false)
        useViz.getState().setForm('clusters')
        useViz.getState().setSpec({ dims: 3 })
      })
      at(18.5, () => {
        useViz.getState().setSpec({ dims: 2 })
        useViz.getState().setForm('grid')
      })
      at(20.0, () => {
        useViz.getState().setForm('ribbon')
      })
      return
    }
    case 'round': {
      // every form in turn, five times round (20 §2: no growth after the third round — the fifth is
      // compared with the third); a mark per round for the timeline
      FORMS.forEach((_, i) => {
        for (let round = 0; round < 5; round++) {
          const k = round * FORMS.length + i
          director.after(k * 2.4, () => {
            if (i === 0) mark(`round-${String(round + 1)}`, 'start')
            const form = FORMS[i]
            if (form !== undefined) useViz.getState().setForm(form)
          })
        }
      })
      return
    }
    case 'aithink': {
      // Claude Code reads the record: the quote, the searchlight, sparks from hit to hit, the counter
      const hits = searchNums(THINK_QUERY).catch(() => new Uint32Array(0))
      director.after(0.2, () => {
        think(`Why does the ${THINK_QUERY} fail on the slow device?`, 'claude-code')
      })
      director.after(0.5, () => {
        void hits.then((nums) => {
          thinkHits(Array.from(nums.slice(0, 200), (n) => oidOfNum(n)))
        })
      })
      director.after(2.4, () => {
        thinkDone()
      })
      return
    }
    case 'aianswer':
      // Your AI answers with evidence: chips flash, lines run from them to their points
      director.after(0.3, () => {
        useAi.getState().setOpen(true)
      })
      director.after(0.9, () => {
        void useAi.getState().send(`When did I first write about the ${DEMO_QUERY}`)
      })
      return
    case 'newlesson': {
      const oid = nearestRecord(e, w * 0.42, h * 0.5)
      director.after(0.2, () => {
        newLesson('Ask before starting a render that runs longer than a few minutes.', 'les_demo', oid, () =>
          Promise.resolve(),
        )
      })
      return
    }
    case 'undo':
      // a window action morphs the view in plain sight (Anatomy → Clusters, last spring), holds, and
      // Undo plays the same sequence backwards at 1.25× (09 §8.4, §9.14). The action is the one
      // "show me last spring as clusters" makes, without the question part, so no quote covers the
      // forward morph (critic round 1: "the forward change happens in the dark behind the big quote")
      director.after(0.3, () => {
        void showInWindow('', periodOf('from last spring', new Date()), UNDO_FORM).then((applied) => {
          useAi.getState().note({
            source: 'app',
            // "as a wheel" (critic round 3: "as wheel")
            sentence: `Your AI is showing last spring as ${/^[aeiou]/.test(UNDO_FORM) ? 'an' : 'a'} ${UNDO_FORM}`,
            line: applied.line,
            undo: () => applied.undo(),
          })
        })
      })
      director.after(3.3, () => {
        void useAi.getState().undoLast()
      })
      return
    default:
      if (runAliveDemo(name, e)) return
      if (!runAnswerDemo(name, e)) runAnswerBDemo(name, e)
      runRangeDemo(name, e)
      runLabDemo(name, e)
      runAgentDemo(name)
      return
  }
}

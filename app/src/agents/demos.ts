// Demo films of the phase-6 views (`cortex demo constellation|pipeline|swarm|ops`, 13 §3, 14 §5),
// on a development record (the service's `/api/p6b/demo` route exists only in a debug build with
// CORTEX_DEV): light dots of real tool calls of the demo agents; a Council of three scripted members
// that runs and is played back at its real offsets; the swarm flying in along its time line, a card
// opened, the scrub back to minute 10; Agent Ops following a live session part by part.
import { z } from 'zod'
import { director } from '../canvas/director/Director'
import { sendJson } from '../lib/api'
import { useNav } from '../lib/nav'
import { useAgents, useLab } from './store'

export const AGENT_DEMO_SECONDS: Record<string, number> = {
  constellation: 12,
  // the run's own length decides; the film ends when its answer stands (see `finish`)
  pipeline: 60,
  swarm: 15,
  ops: 13,
}

const Any = z.record(z.string(), z.unknown())
const demo = (body: Record<string, unknown>): Promise<Record<string, unknown> | null> =>
  sendJson(Any, '/api/p6b/demo', body).catch(() => null)

function finish(): void {
  if (window.__cortexDemo !== undefined) window.__cortexDemo.done = true
}

function open(tab: 'Council' | 'Code'): void {
  useLab.getState().setTab(tab)
  useNav.getState().setPage('lab')
}

function scrollTo(sel: string): void {
  const el = document.querySelector(sel)
  const body = document.querySelector('[data-page="lab"] [class*="body"]')
  if (el instanceof HTMLElement && body instanceof HTMLElement)
    body.scrollTop = el.getBoundingClientRect().top - body.getBoundingClientRect().top + body.scrollTop - 8
}

/** Run one of the four films; false when `name` is not one of them. */
export function runAgentDemo(name: string): boolean {
  if (!(name in AGENT_DEMO_SECONDS)) return false
  if (name === 'constellation') {
    open('Council')
    void demo({ part: 'all' }).then(async () => {
      await useAgents.getState().loadCouncil()
      director.after(0.8, () => {
        void demo({ part: 'calls', count: 40 })
      })
    })
    return true
  }
  if (name === 'pipeline') {
    open('Council')
    void demo({ part: 'all' }).then(async () => {
      await useAgents.getState().loadCouncil()
      const r = await demo({ part: 'council', pause_ms: 220 })
      const id = typeof r?.['council'] === 'string' ? r['council'] : null
      if (id === null) {
        finish()
        return
      }
      await useAgents.getState().loadCouncil()
      await useAgents.getState().playRun(id)
      scrollTo('[aria-label="Pipeline"]')
      const run = useAgents.getState().run
      const total = run === null ? 8000 : (run.finished_at ?? run.started_at) - run.started_at
      // the answer stands, then a second and a half to read it
      // the answer as text, below the columns
      director.after(total / 1000 + 0.9, () => {
        scrollTo('[aria-label="Pipeline"] [class*="answer"]')
      })
      director.after(total / 1000 + 3.2, finish)
    })
    return true
  }
  if (name === 'swarm') {
    open('Code')
    void demo({ part: 'all' }).then(async (v) => {
      const session = typeof v?.['session'] === 'string' ? v['session'] : 'latest'
      useAgents.setState({ until: null, file: null })
      await useAgents.getState().loadCode(session)
      const sw = useAgents.getState().swarm
      if (sw === null) return
      const span = sw.ended_at - sw.started_at
      // the session builds up in order over 7 s: every card flies out of the core as it is touched
      // (one timer per tenth of a second, all set now: no timer sets another)
      useAgents.getState().setUntil(sw.started_at)
      for (let i = 1; i <= 70; i++)
        director.after(0.4 + i * 0.1, () => {
          useAgents.getState().setUntil(i >= 70 ? null : sw.started_at + (span * i) / 70)
        })
      // a card is opened: its accesses and the passage before each edit
      director.after(8.6, () => {
        const busiest = [...sw.files].sort((a, b) => b.edits - a.edits || b.accesses - a.accesses)[0]
        if (busiest !== undefined) useAgents.getState().setFile(busiest.path)
      })
      // back to minute 10: exactly the files touched until then (14 test 5)
      director.after(11.2, () => {
        useAgents.getState().setFile(null)
        useAgents.getState().setUntil(sw.started_at + 10 * 60_000)
      })
    })
    return true
  }
  // ops: a live session, part by part; the view follows each new event (14 tests 4 and 10)
  open('Code')
  void demo({ part: 'all' }).then(async () => {
    const first = await demo({ part: 'live', step: 0 })
    const session = typeof first?.['session'] === 'string' ? first['session'] : 'latest'
    useAgents.setState({ until: null, file: null })
    await useAgents.getState().loadCode(session)
    scrollTo('[aria-label="Agent Ops"]')
    for (let i = 1; i <= 6; i++)
      director.after(i * 1.6, () => {
        void demo({ part: 'live', step: i }).then(() => useAgents.getState().loadCode(session))
      })
  })
  return true
}

// State of the Lab tabs Council and Code: which tab is open, what the service answered last, the
// light dots of the Constellation, the replay of a Council run, the scrub position of the swarm.
// Record data is asked for only after sign-in (21 §0.2).
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError, getJson, subscribe } from '../lib/api'
import { director } from '../canvas/director/Director'
import { uiClock } from '../lib/uiClock'
import { Constellation, Ops, RouterView, Run, Runs, Swarm } from './model'

export type LabTab = 'Directions' | 'Council' | 'Code'

const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

interface LabState {
  tab: LabTab
  setTab: (t: LabTab) => void
}

export const useLab = create<LabState>((set) => ({
  tab: 'Directions',
  setTab: (t) => {
    set({ tab: t })
  },
}))

/** One light dot of the Constellation (13 §2.1): a call that arrived while the view was open. */
export interface Dot {
  /** `tool_calls.id` */
  id: number
  client: string | null
  tool: string
  /** UI clock (ms) when the call arrived here */
  start: number
  /** UI clock (ms) when its answer arrived, null while it is open */
  end: number | null
  status: string
  /** the service's time of the call (ms since 1970), for the 100 ms check (13 test 12) */
  at: number
  /** wall time (ms) the dot was first drawn */
  shownAt: number | null
}

interface AgentsState {
  constellation: Constellation | null
  runs: Runs['runs']
  run: Run | null
  router: RouterView | null
  /** a run played back on the engine clock (ms; frame-exact in films): its cells arrive at their real offsets */
  replay: { id: string; t0: number } | null
  dots: Dot[]
  swarm: Swarm | null
  ops: Ops | null
  /** the session the Code tab shows (`latest` or a `conv_…`) */
  session: string
  /** Scrub position of the swarm (ms), null = the whole session. */
  until: number | null
  /** The open card of the swarm. */
  file: string | null
  /** the swarm draws every step one after the other, not only those made twice or more */
  allSteps: boolean
  /** UI clock (ms) of the last tool call seen in Agent Ops (the emblem pulses) */
  pulseAt: number | null
  error: string | null
  loadCouncil: () => Promise<void>
  openRun: (id: string) => Promise<void>
  playRun: (id: string) => Promise<void>
  loadCode: (session?: string) => Promise<void>
  setUntil: (ms: number | null) => void
  setFile: (path: string | null) => void
}

const MAX_DOTS = 200
let codeSeq = 0

export const useAgents = create<AgentsState>((set, get) => ({
  constellation: null,
  runs: [],
  run: null,
  router: null,
  replay: null,
  dots: [],
  swarm: null,
  ops: null,
  session: 'latest',
  until: null,
  file: null,
  allSteps: false,
  pulseAt: null,
  error: null,
  loadCouncil: async () => {
    await whenRecordOpen()
    try {
      const [c, r, router] = await Promise.all([
        getJson(Constellation, `/api/p6b/constellation?since=${String(Date.now() - 3_600_000)}`),
        getJson(Runs, '/api/p6b/council/runs'),
        getJson(RouterView, '/api/p6b/router'),
      ])
      set({ constellation: c, runs: r.runs, router, error: null })
      const first = r.runs[0]
      if (get().run === null && first !== undefined) await get().openRun(first.id)
    } catch (e) {
      set({ error: message(e) })
    }
  },
  openRun: async (id) => {
    await whenRecordOpen()
    try {
      const run = await getJson(Run, `/api/p6b/council/runs/${encodeURIComponent(id)}`)
      set({ run, error: null, replay: get().replay?.id === id ? get().replay : null })
    } catch (e) {
      set({ error: message(e) })
    }
  },
  playRun: async (id) => {
    await get().openRun(id)
    set({ replay: { id, t0: director.now() * 1000 } })
  },
  loadCode: async (session) => {
    await whenRecordOpen()
    const want = session ?? get().session
    const mine = ++codeSeq
    try {
      const sid = encodeURIComponent(want)
      const [sw, ops] = await Promise.all([
        getJson(Swarm, `/api/p6b/swarm/${sid}`),
        getJson(Ops, `/api/p6b/ops/${sid}`),
      ])
      // only the newest request lands (a demo's session never loses to the tab's first "latest")
      if (mine !== codeSeq) return
      const before = get().ops
      const pulse =
        before !== null &&
        before.session === ops.session &&
        ops.metrics.tool_calls > before.metrics.tool_calls
      set({ swarm: sw, ops, session: want, error: null, ...(pulse ? { pulseAt: uiClock.now() } : {}) })
    } catch (e) {
      set({ error: message(e) })
    }
  },
  setUntil: (ms) => {
    set({ until: ms })
  },
  setFile: (path) => {
    set({ file: path })
  },
}))

/** Events of the service for these views (called from the window's event stream): a tool call
 *  arrives or is answered (a light dot, 13 test 12); entries of a live session arrive (the swarm
 *  and Agent Ops follow, 14 tests 4 and 10). */
export function onAgentsEvent(kind: string, data: unknown): boolean {
  if (kind === 'tool.call') {
    const d = data as {
      id?: number
      client?: string
      tool?: string
      phase?: string
      status?: string
      at?: number
    } | null
    if (d === null || typeof d.id !== 'number') return true
    const st = useAgents.getState()
    const now = uiClock.now()
    if (d.phase === 'start') {
      const dot: Dot = {
        id: d.id,
        client: d.client ?? null,
        tool: d.tool ?? '',
        start: now,
        end: null,
        status: 'running',
        at: d.at ?? Date.now(),
        shownAt: null,
      }
      useAgents.setState({ dots: [...st.dots, dot].slice(-MAX_DOTS) })
    } else {
      useAgents.setState({
        dots: st.dots.map((x) => (x.id === d.id ? { ...x, end: now, status: d.status ?? 'ok' } : x)),
      })
      // the counts at the core follow (SERVING, CERTIFIED, per agent)
      scheduleConstellation()
    }
    return true
  }
  if (kind === 'records.added') {
    const live = (data as { live?: boolean } | null)?.live === true
    const st = useAgents.getState()
    if (live && (st.swarm !== null || st.ops !== null)) void st.loadCode()
    return false
  }
  return false
}

/** The views listen to the service themselves while they are open — also in `#static` mode, where
 *  the window's own stream is off (films and measurements of 13 test 12, 14 tests 4 and 10). */
export function listenWhileOpen(kinds: readonly string[]): () => void {
  let stop: (() => void) | null = null
  let gone = false
  // nothing is asked of the service before the sign-in (21 §0.2), not even a ticket
  void whenRecordOpen().then(() => {
    if (!gone)
      stop = subscribe((kind, data) => {
        onAgentsEvent(kind, data)
      }, kinds)
  })
  return () => {
    gone = true
    stop?.()
  }
}

let pending = 0
function scheduleConstellation(): void {
  if (pending !== 0) return
  pending = window.setTimeout(() => {
    pending = 0
    if (useAgents.getState().constellation === null) return
    void getJson(Constellation, `/api/p6b/constellation?since=${String(Date.now() - 3_600_000)}`)
      .then((c) => {
        useAgents.setState({ constellation: c })
      })
      .catch(() => undefined)
  }, 250)
}

declare global {
  interface Window {
    __cortexAgents?: typeof useAgents
  }
}
if (typeof window !== 'undefined') window.__cortexAgents = useAgents

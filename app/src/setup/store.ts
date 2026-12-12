// State of the Set-Up screen: what was found, the switches, the diffs asked for, the run. Each step
// asks the service; the page never writes a file itself (07 §2.12: the service backs up, writes
// atomically, reads back and records the install).
import { z } from 'zod'
import { create } from 'zustand'
import { ApiError, getConfirmed, getJson, sendJson } from '../lib/api'
import { useNav } from '../lib/nav'
import { linkCommandInShell } from '../lib/shellBridge'
import { copyText } from '../ai/model'
import {
  Applied,
  Detect,
  HooksAnswer,
  PARTS,
  Preview,
  Snippet,
  blocked,
  initialConnect,
  plan,
  retryable,
  type Step,
} from './model'

const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')
const Ok = z.object({}).loose()

/** The version this screen sets up (07 §8.9 point 5: `settings.setup.completed_version`). */
export const SETUP_VERSION = '0.4.0'

interface SetupState {
  data: Detect | null
  loading: boolean
  error: string | null
  on: Record<string, boolean>
  connect: Record<string, boolean>
  /** diffs shown: slug (or "hooks") → preview */
  diffs: Record<string, Preview | 'loading' | { error: string }>
  snippets: Record<string, Snippet | 'loading' | { error: string }>
  copied: string | null
  steps: Step[]
  running: boolean
  load: () => Promise<void>
  setOn: (key: string, v: boolean) => void
  setConnect: (slug: string, v: boolean) => void
  showChange: (slug: string) => Promise<void>
  showAll: () => Promise<void>
  copyConfig: (slug: string, transport: 'stdio' | 'http') => Promise<void>
  run: () => Promise<void>
  /** the optional steps that failed, once more */
  retry: () => Promise<void>
  done: () => void
}

export const useSetup = create<SetupState>((set, get) => {
  const setStep = (key: string, p: Partial<Step>): void => {
    set((st) => ({ steps: st.steps.map((s) => (s.key === key ? { ...s, ...p } : s)) }))
  }
  const one = async (s: Step): Promise<string | undefined> => {
    if (s.key === 'record' || s.key === 'service' || s.key === 'servers') {
      // the shell creates the record and registers the service; the page checks that it answers
      await getJson(Ok, '/api/health')
      return undefined
    }
    if (s.key === 'command') {
      // /usr/local/bin with the administrator password from the shell, else ~/.local/bin (07 §1.1)
      const admin = await linkCommandInShell()
      if (admin !== null) return admin
      const r = await sendJson(z.object({ path: z.string() }).loose(), '/api/setup/command', {})
      return r.path
    }
    if (s.key === 'hooks') {
      // the settings file the service found (an invented home in development, 07 §3.8)
      const settings = get().data?.hooks.settings
      const r = await sendJson(HooksAnswer, '/api/hooks/install', { dry_run: false, settings })
      return r.changed ? r.settings : 'already there'
    }
    if (s.key.startsWith('remove:')) {
      const slug = s.key.slice('remove:'.length)
      const r = await sendJson(
        z.object({ path: z.string() }).loose(),
        `/api/agents/${encodeURIComponent(slug)}/config/remove`,
        { transport: 'stdio' },
      )
      return `taken out of ${r.path}`
    }
    const slug = s.key.slice('agent:'.length)
    const r = await sendJson(Applied, `/api/agents/${encodeURIComponent(slug)}/config/apply`, {
      transport: 'stdio',
    })
    return r.restart ?? r.path
  }
  /** Runs `steps` in order: a required one that fails stops the run; afterwards the agents are read
   *  again, so every switch and word shows what is now true. */
  const runSteps = async (steps: Step[]): Promise<void> => {
    for (const s of steps) {
      setStep(s.key, { state: 'running' })
      try {
        const note = await one(s)
        setStep(s.key, note === undefined ? { state: 'done' } : { state: 'done', note })
      } catch (e) {
        setStep(s.key, { state: 'failed', note: message(e) })
        // a required step that fails stops the run: nothing half-done stays (07 §8.9)
        if (s.required) {
          set((st) => ({
            steps: st.steps.map((x) => (x.state === 'waiting' ? { ...x, state: 'skipped' } : x)),
          }))
          break
        }
      }
    }
    if (!blocked(get().steps)) {
      try {
        await sendJson(Ok, '/api/settings/setup.completed_version', { value: SETUP_VERSION }, 'PUT')
      } catch {
        // the next start asks again; nothing else depends on it
      }
    }
    // what is connected now: every switch shows it again (on = connected)
    try {
      const data = await getJson(Detect, '/api/agents/detect')
      set({ data, connect: initialConnect(data.agents) })
    } catch {
      // the rows keep what the run said
    }
    set({ running: false })
  }
  return {
    data: null,
    loading: true,
    error: null,
    on: Object.fromEntries(PARTS.map((p) => [p.key, p.on])),
    connect: {},
    diffs: {},
    snippets: {},
    copied: null,
    steps: [],
    running: false,
    load: async () => {
      set({ loading: true })
      try {
        const data = await getJson(Detect, '/api/agents/detect')
        const claude = data.agents.some((a) => a.slug === 'claude-code' && a.found)
        set((st) => ({
          data,
          loading: false,
          error: null,
          connect: { ...initialConnect(data.agents), ...st.connect },
          // Claude Code hooks are on only when Claude Code was found (07 §8.9)
          on: { ...st.on, hooks: claude && st.on['hooks'] !== false },
        }))
      } catch (e) {
        set({ loading: false, error: message(e) })
      }
    },
    setOn: (key, v) => {
      set((st) => ({ on: { ...st.on, [key]: v } }))
    },
    setConnect: (slug, v) => {
      set((st) => ({ connect: { ...st.connect, [slug]: v } }))
    },
    showChange: async (slug) => {
      const cur = get().diffs[slug]
      if (cur !== undefined && cur !== 'loading') {
        set({ diffs: Object.fromEntries(Object.entries(get().diffs).filter(([k]) => k !== slug)) })
        return
      }
      set((st) => ({ diffs: { ...st.diffs, [slug]: 'loading' } }))
      try {
        const p =
          slug === 'hooks'
            ? await sendJson(HooksAnswer, '/api/hooks/install', {
                dry_run: true,
                settings: get().data?.hooks.settings,
              }).then((h) => ({
                path: h.settings,
                diff: h.diff,
                changed: h.changed,
                existed: true,
              }))
            : await sendJson(Preview, `/api/agents/${encodeURIComponent(slug)}/config/preview`, {
                transport: 'stdio',
              })
        set((st) => ({ diffs: { ...st.diffs, [slug]: p } }))
      } catch (e) {
        set((st) => ({ diffs: { ...st.diffs, [slug]: { error: message(e) } } }))
      }
    },
    showAll: async () => {
      const d = get().data
      if (d === null) return
      const want = d.agents.filter((a) => a.found && get().connect[a.slug] === true).map((a) => a.slug)
      if (get().on['hooks'] === true && d.hooks.available) want.push('hooks')
      await Promise.all(want.filter((s) => get().diffs[s] === undefined).map((s) => get().showChange(s)))
    },
    copyConfig: async (slug, transport) => {
      set((st) => ({ snippets: { ...st.snippets, [slug]: 'loading' } }))
      try {
        const sn = await getConfirmed(
          Snippet,
          `/api/agents/${encodeURIComponent(slug)}/snippet?transport=${transport}`,
        )
        set((st) => ({ snippets: { ...st.snippets, [slug]: sn } }))
        copyText(sn.snippet)
        set({ copied: slug })
      } catch (e) {
        set((st) => ({ snippets: { ...st.snippets, [slug]: { error: message(e) } } }))
      }
    },
    run: async () => {
      const d = get().data
      if (d === null || get().running) return
      const steps = plan(get().on, d.agents, get().connect)
      set({ steps, running: true })
      await runSteps(steps)
    },
    retry: async () => {
      if (get().running) return
      const again = retryable(get().steps)
      if (again.length === 0) return
      set((st) => ({
        running: true,
        steps: st.steps.map((x): Step => {
          if (!again.some((a) => a.key === x.key)) return x
          return { key: x.key, text: x.text, required: x.required, state: 'waiting' }
        }),
      }))
      await runSteps(again)
    },
    done: () => {
      // after Set Up: the Bring-in hub (07 §8.9 point 4)
      useNav.getState().setFilesTab('sources')
      useNav.getState().setPage('files')
    },
  }
})

declare global {
  interface Window {
    /** the Set-Up screen's store, for the screenshot scripts (scripts/p4_shots.mjs) */
    __cortexSetup?: typeof useSetup
  }
}
if (typeof window !== 'undefined') window.__cortexSetup = useSetup

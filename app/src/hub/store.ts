// State of the Bring-in hub: the sources with what each allows, Record Live, export requests.
// Every action goes to the service and the answer replaces what is shown; nothing is guessed here.
import { z } from 'zod'
import { create } from 'zustand'
import { ApiError, getJson, sendJson } from '../lib/api'
import { useNav } from '../lib/nav'
import { ExportRequest, Service, Source, Sources } from './model'

const Acted = z.object({ source: Source })
const Services = z.object({ services: z.array(Service) })
const Requests = z.object({ requests: z.array(ExportRequest) })
const Detections = z.object({
  detections: z.array(z.object({ kind: z.string(), confidence: z.number() })),
})
const Any = z.unknown()

const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

interface HubState {
  data: Sources | null
  services: Service[]
  requests: ExportRequest[]
  /** The first load has not answered yet. */
  loading: boolean
  /** The list could not be read. */
  error: string | null
  /** Rows with an action on its way. */
  busy: Record<string, boolean>
  /** What a row's last action answered when it failed. */
  rowError: Record<string, string>
  scanning: boolean
  addBusy: boolean
  addError: string | null
  /** Kinds a path could be when the service is not sure. */
  candidates: string[]
  load: () => Promise<void>
  /** Look for sources at once (the onboarding on a new record: nothing was looked at yet); a failed
   *  scan leaves the loaded list as it is. */
  scanQuietly: () => Promise<void>
  scan: () => Promise<void>
  act: (id: string, action: string, body?: unknown) => Promise<void>
  setLive: (on: boolean) => Promise<void>
  request: (service: string) => Promise<void>
  cancelRequest: (id: string) => Promise<void>
  add: (path: string, kind?: string) => Promise<boolean>
  clearAdd: () => void
}

export const useHub = create<HubState>((set, get) => ({
  data: null,
  services: [],
  requests: [],
  loading: true,
  error: null,
  busy: {},
  rowError: {},
  scanning: false,
  addBusy: false,
  addError: null,
  candidates: [],
  load: async () => {
    try {
      const [data, services, requests] = await Promise.all([
        getJson(Sources, '/api/sources'),
        getJson(Services, '/api/exports/services'),
        getJson(Requests, '/api/exports'),
      ])
      set({ data, services: services.services, requests: requests.requests, loading: false, error: null })
    } catch (e) {
      set({ loading: false, error: message(e) })
    }
  },
  scanQuietly: async () => {
    try {
      const data = await sendJson(Sources, '/api/sources/scan', {})
      set({ data, error: null })
    } catch {
      // nothing to look at, or the scan failed: the list already loaded stays as it is
    }
  },
  scan: async () => {
    set({ scanning: true })
    try {
      const data = await sendJson(Sources, '/api/sources/scan', {})
      set({ data, error: null })
    } catch (e) {
      // a service without places to look at has nothing to scan; the list itself still loads
      if (!(e instanceof ApiError && e.code === 'FEATURE_DISABLED')) set({ error: message(e) })
    } finally {
      set({ scanning: false })
    }
  },
  act: async (id, action, body) => {
    set((st) => ({ busy: { ...st.busy, [id]: true }, rowError: { ...st.rowError, [id]: '' } }))
    try {
      await sendJson(Acted, `/api/sources/${encodeURIComponent(id)}/${action}`, body ?? {})
    } catch (e) {
      set((st) => ({ rowError: { ...st.rowError, [id]: message(e) } }))
    }
    await get().load()
    set((st) => ({ busy: { ...st.busy, [id]: false } }))
  },
  setLive: async (on) => {
    try {
      await sendJson(Any, '/api/live', { on })
    } catch (e) {
      set({ error: message(e) })
    }
    await get().load()
  },
  request: async (service) => {
    try {
      await sendJson(Any, '/api/exports', { service })
    } catch (e) {
      set({ error: message(e) })
    }
    await get().load()
  },
  cancelRequest: async (id) => {
    try {
      await sendJson(Any, `/api/exports/${encodeURIComponent(id)}/cancel`, {})
    } catch (e) {
      set({ error: message(e) })
    }
    await get().load()
  },
  add: async (path, kind) => {
    set({ addBusy: true, addError: null, candidates: [] })
    try {
      await sendJson(Source, '/api/sources', kind === undefined ? { path } : { path, kind })
      await get().load()
      set({ addBusy: false })
      return true
    } catch (e) {
      let candidates: string[] = []
      if (e instanceof ApiError && e.message.includes('E_FORMAT_AMBIGUOUS')) {
        try {
          const d = await sendJson(Detections, '/api/import/detect', { path })
          candidates = d.detections.map((x) => x.kind)
        } catch {
          candidates = []
        }
      }
      const text =
        candidates.length > 0
          ? 'CORTEX is not sure what this is. Choose:'
          : e instanceof ApiError && e.message.includes('E_FORMAT_UNKNOWN')
            ? 'CORTEX does not know this kind of file yet.'
            : message(e)
      set({ addBusy: false, addError: text, candidates })
      return false
    }
  },
  clearAdd: () => {
    set({ addError: null, candidates: [] })
  },
}))

/** Files or folders dropped on the window (08 §5.33, D-100): the Bring-in hub opens and each one is
 *  added as a found source; nothing is read until the person says “Bring it in”. */
export async function addDropped(paths: readonly string[]): Promise<void> {
  const nav = useNav.getState()
  nav.setFilesTab('sources')
  nav.setPage('files')
  for (const p of paths) {
    if (p.trim() !== '') await useHub.getState().add(p)
  }
}

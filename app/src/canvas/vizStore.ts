// Canvas state shared by the lens panel, the canvas overlays and the engine view.
import { create } from 'zustand'
import type { ThemeKey } from '../design/themes'
import { getViewSettings, putViewSettings } from '../lib/api'
import type { VizMeta } from './data/columns'
import type { GroupBy } from './layouts/forms'
import type { ColorBy, FormName } from './workers/viz.worker'

/** VIEW drawer (08 §5.16), saved in `settings.ui.view`. */
export interface ViewSettings {
  palette: 'violet-nebula' | 'lava' | 'ocean' | 'forest' | 'aurora' | 'mono' | 'sunset'
  magnet: 'repel' | 'attract' | 'off'
  turning: boolean
  speed: number // 0–2
  outline: number // 0–1, brain outline strength (with real anatomy: opacity of the tissue hull)
  tissueMind: number // Structure ↔ Data (D-031): 0 = only the anatomy's structure nodes, 1 = only data nodes
  pointSize: number // 0.25–3
  labels: 'many' | 'few' | 'none'
  grain: boolean
  /** FORM "Anatomy ↔ Layout": 0 = the brain, 1 = the chosen form's own layout (08 §5.16) */
  layoutMix: number
  /** GROUPS "Hide unsorted": entries in no space and no project are hidden */
  hideUnsorted: boolean
  /** DRAWN "Glow": bloom strength factor 0–2 */
  glow: number
  /** DRAWN "Performance mode": quality capped (no bloom chain beyond Q2, no DOF) */
  performance: boolean
  /** Settings → Appearance (08 §2.2): the colour theme */
  theme: ThemeKey
  /** "Follow system: Original in dark mode, Paper in light mode" */
  followSystem: boolean
  /** "Colour-blind safe colours" (08 §2.3.2 rule 7) */
  colourBlind: boolean
  /** MOTION "Flow": the points keep travelling along their form (Calm: a third, Off: none) */
  flow: 'off' | 'gentle' | 'strong'
  /** MOTION "Trails": with Flow Strong at Full motion the travelling points leave fading comet trails */
  trails: boolean
}

export const VIEW_DEFAULTS: ViewSettings = {
  palette: 'violet-nebula',
  magnet: 'repel',
  turning: true,
  speed: 1,
  outline: 0.12,
  tissueMind: 0.65,
  pointSize: 1,
  labels: 'many',
  grain: true,
  layoutMix: 1,
  hideUnsorted: false,
  glow: 1,
  performance: false,
  theme: 'original',
  followSystem: false,
  colourBlind: false,
  flow: 'gentle',
  trails: true,
}

/** What the lens sets for the current form (08 §5.1). */
export interface ViewSpec {
  order: 'oldest' | 'newest' | 'size'
  dims: 2 | 3
  groupBy: GroupBy
  colorBy: ColorBy
  largest: number
  counts: boolean
  /** ANSWERS Clock (09 §6.4) "Around": hour of the day, weekday or month */
  around?: 'hour' | 'weekday' | 'month'
}

export interface Anchor {
  key: string
  label: string
  x: number
  y: number
  z: number
  count: number
  kind: string
  /** cluster rim ring (09 §5.7): centre xyz, radius, colour index */
  ring?: [number, number, number, number, number]
  /** the group's disc on screen for label placement where no ring is drawn (Spheres): centre xyz, radius */
  disc?: [number, number, number, number]
  /** group id of this anchor's points (for counts inside a time window) */
  g?: number
  /** the label stands outward from the form's centre (Wheel): in a time window it moves in to the
   *  part of its group that is left */
  radial?: boolean
  /** ANSWERS guide lines and flow paths (answers/common.ts): world points, drawn not labelled */
  path?: number[]
  line?: { c: number; w?: number; a?: number; fill?: number; dash?: boolean }
  /** ANSWERS labels (D-061): palette index of the group's colour, shown as a swatch in its box */
  c?: number
  /** ANSWERS labels: the answer's subject (named in the sentence), drawn bright and placed first */
  hi?: boolean
  /** Anatomy (16 §2.5): anatomical name and part of a region or nerve (layouts/anatomyFx.ts) */
  anat?: string
  part?: number
}

interface VizState {
  form: FormName
  meta: VizMeta | null
  error: string | null
  layoutMs: number | null
  anchors: Anchor[]
  /** ANSWERS guide lines and flow paths (anchors with a path): drawn by AnswerLines, never labelled */
  guides: Anchor[]
  sentence: Record<string, number | string>
  /** the form the sentence was computed for (the question and answer change together with it) */
  sentenceForm: FormName
  speed: number
  spec: ViewSpec
  setSpec: (p: Partial<ViewSpec>) => void
  /** particle under the cursor, -1 = none */
  hover: number
  setHover: (h: number) => void
  /** where the particles on the GPU come from (spec 21 test 3): nothing yet, the start film's atlas
   *  template (before the sign-in), or the record */
  particleSource: 'none' | 'template' | 'record'
  /** boot sequence state (09 §9.1) */
  bootPhase: 'pulse' | 'birth' | 'burst' | 'done'
  setBootPhase: (p: 'pulse' | 'birth' | 'burst' | 'done') => void
  /** entries inside the time window (null = no window): the canvas counter rolls to it */
  windowCount: number | null
  setWindowCount: (n: number | null, sources?: number) => void
  /** sources with at least one entry inside the time window (null: no window) */
  windowSources: number | null
  /** entries Your AI lit for a topic ("show me … render queue"): the counter says "· 214 lit", so the
   *  canvas, the banner and the action line name the same numbers (null: nothing lit by the AI) */
  aiLit: number | null
  setAiLit: (n: number | null) => void
  /** birth (09 §9.2): counters of what has arrived so far; null when no birth runs */
  birthCounts: { records: number; conversations: number; sources: number } | null
  setBirthCounts: (c: { records: number; conversations: number; sources: number } | null) => void
  /** the last camera jump (fixed view or start view), announced to VoiceOver by the view cube */
  cameraNote: string | null
  setCameraNote: (n: string | null) => void
  /** film mode: where the demo's pointer is (world position), drawn as a cursor */
  demoCursor: [number, number, number] | null
  /** the time window a demo sets, drawn as the histogram's brush (09 §9.21) */
  demoRange: [number, number] | null
  setDemoCursor: (p: [number, number, number] | null) => void
  /** a morph is running: labels wait for the new form (09 §9.3) */
  morphing: boolean
  setMorphing: (m: boolean) => void
  motion: 'full' | 'calm' | 'off'
  setMotion: (m: 'full' | 'calm' | 'off') => void
  view: ViewSettings
  setView: (p: Partial<ViewSettings>) => void
  loadView: () => Promise<void>
  drawerOpen: boolean
  setDrawer: (o: boolean) => void
  /** the floating lens: folded to its head, or put away as a tab at the edge */
  lens: { collapsed: boolean; closed: boolean }
  setLens: (p: Partial<{ collapsed: boolean; closed: boolean }>) => void
  request: ((f: FormName) => void) | null
  setForm: (f: FormName) => void
  setLoaded: (m: VizMeta, spaces?: number[]) => void
  /** records per space of the loaded snapshot (`meta.spaces` order, last = not in a space): the lens's
   *  SPACES footer, counted from the same columns as every view (D-061) */
  spaceCounts: number[]
  setError: (e: string) => void
  setRequest: (r: (f: FormName) => void) => void
  setLayoutInfo: (i: {
    form: FormName
    ms: number
    anchors: Anchor[]
    sentence: Record<string, number | string>
  }) => void
}

const HASH =
  typeof window === 'undefined' ? new URLSearchParams() : new URLSearchParams(window.location.hash.slice(1))
// test and film mode (09 §12): a motion mode in the URL hash wins over the saved one and is not saved
const HASH_MOTION = ((): VizState['motion'] | null => {
  const m = HASH.get('motion')
  return m === 'full' || m === 'calm' || m === 'off' ? m : null
})()

/** A film, test or demo run: it shows prepared pictures, so it neither starts from where the person
 *  left the window nor leaves its own arrangement behind as theirs. */
export const SCRIPTED = HASH_MOTION !== null || HASH.has('demo') || HASH.has('film')

/** This window was opened again after the person closed it (spec 20 §3.1): it shows the saved picture
 *  at once and plays no boot. */
export const REOPENED =
  !SCRIPTED && typeof window !== 'undefined' && window.__CORTEX_WINDOW__?.reopen === true

// the app starts in the boot's first phase: the interface waits for its region times (09 §9.1);
// a window opened again has nothing to wait for
if (typeof document !== 'undefined') document.documentElement.dataset['boot'] = REOPENED ? 'done' : 'pulse'

export const useViz = create<VizState>((set) => ({
  form: 'anatomy',
  meta: null,
  error: null,
  layoutMs: null,
  anchors: [],
  spaceCounts: [],
  guides: [],
  sentence: {},
  sentenceForm: 'anatomy',
  speed: 1,
  spec: { order: 'oldest', dims: 3, groupBy: 'space', colorBy: 'default', largest: 0, counts: true },
  setSpec: (p) => {
    set((st) => ({ spec: { ...st.spec, ...p } }))
  },
  hover: -1,
  bootPhase: REOPENED ? 'done' : 'pulse',
  particleSource: 'none',
  morphing: false,
  demoCursor: null,
  demoRange: null,
  cameraNote: null,
  setCameraNote: (n) => {
    set({ cameraNote: n })
  },
  birthCounts: null,
  setBirthCounts: (c) => {
    set({ birthCounts: c })
  },
  setDemoCursor: (p) => {
    set({ demoCursor: p })
  },
  windowCount: null,
  windowSources: null,
  aiLit: null,
  setAiLit: (n) => {
    set({ aiLit: n })
  },
  setWindowCount: (n, sources) => {
    set({ windowCount: n, windowSources: n === null ? null : (sources ?? null) })
  },
  setMorphing: (m) => {
    set({ morphing: m })
  },
  setBootPhase: (p) => {
    // the shell's lines draw on with the boot (09 §9.1 LineDraw): CSS reads the phase from the root
    document.documentElement.dataset['boot'] = p
    set({ bootPhase: p })
  },
  motion: HASH_MOTION ?? (window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'off' : 'full'),
  setMotion: (m) => {
    set({ motion: m })
    save()
  },
  view: VIEW_DEFAULTS,
  setView: (p) => {
    set((st) => ({ view: { ...st.view, ...p } }))
    save()
  },
  loadView: async () => {
    // film and test runs (motion in the hash) use the defaults, never the owner's saved settings
    if (HASH_MOTION !== null) return
    try {
      const { window: w, ...v } = await getViewSettings()
      savedWindow = w
      const motion = v['motion']
      set((st) => ({
        view: { ...st.view, ...(v as Partial<ViewSettings>) },
        motion: motion === 'full' || motion === 'calm' || motion === 'off' ? motion : st.motion,
      }))
    } catch {
      // defaults stay
    }
  },
  drawerOpen: false,
  setDrawer: (o) => {
    set({ drawerOpen: o })
  },
  // a new window starts with the lens put away as a tab at the edge: the brain is the first thing a
  // person sees, not a panel of controls (critic 7A round 2, finding 3; D-119). A reopened window gets
  // the lens back the way it was left (windowState).
  lens: { collapsed: false, closed: true },
  setLens: (p) => {
    set((st) => ({ lens: { ...st.lens, ...p } }))
  },
  setHover: (h) => {
    set({ hover: h })
  },
  request: null,
  setForm: (f) => {
    set({ form: f })
  },
  setLoaded: (m, spaces) => {
    set({ meta: m, error: null, spaceCounts: spaces ?? [] })
  },
  setError: (e) => {
    set({ error: e })
  },
  setRequest: (r) => {
    set({ request: r })
  },
  setLayoutInfo: (i) => {
    set({
      layoutMs: i.ms,
      anchors: i.anchors.filter((a) => a.path === undefined),
      guides: i.anchors.filter((a) => a.path !== undefined),
      sentence: i.sentence,
      sentenceForm: i.form,
    })
  },
}))

// Where the person left the window (lib/windowState.ts) is saved in the same settings object under
// `window`: as it was loaded until that module names itself as the source, and unchanged by a
// scripted run.
let savedWindow: unknown = undefined
let windowSource: (() => unknown) | null = null

/** The window state as it was last loaded from the service (unparsed). */
export function savedWindowState(): unknown {
  return savedWindow
}

/** Names the function that reads the window's current state for every save from now on. */
export function setWindowStateSource(f: () => unknown): void {
  windowSource = f
}

function payload(): Record<string, unknown> {
  const st = useViz.getState()
  if (!SCRIPTED && windowSource !== null) savedWindow = windowSource()
  return { ...st.view, motion: st.motion, ...(savedWindow === undefined ? {} : { window: savedWindow }) }
}

// debounced save of the drawer settings (all keys, so a partial save never drops others)
let saveTimer = 0
function save(): void {
  if (HASH_MOTION !== null) return // a film or test run never changes the owner's settings
  window.clearTimeout(saveTimer)
  saveTimer = window.setTimeout(() => {
    saveTimer = 0
    void putViewSettings(payload()).catch(() => undefined)
  }, 400)
}

/** Saves soon (400 ms after the last change): for what the window state is made of. */
export function saveViewSoon(): void {
  save()
}

/** Saves now and waits for it: the window is closing. */
export async function saveViewNow(): Promise<void> {
  if (HASH_MOTION !== null) return
  window.clearTimeout(saveTimer)
  saveTimer = 0
  await putViewSettings(payload()).catch(() => undefined)
}

// macOS "Reduce motion" (09 §10): switching it on during a session moves the canvas to Off at once;
// switching it off returns to Full (the VIEW drawer can still choose Calm).
if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
  window.matchMedia('(prefers-reduced-motion: reduce)').addEventListener('change', (e) => {
    useViz.getState().setMotion(e.matches ? 'off' : 'full')
  })
}

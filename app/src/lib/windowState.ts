// Where the person left the window (spec 20 §3.1): the area, the form and what the lens set for it,
// which panels are open, the search, the open record and the camera. It is saved with the view
// settings (`settings.ui.view`, key `window`) whenever one of them changes and once more when the
// window closes; a window opened again puts everything back before its first picture.
import { z } from 'zod'
import { useViz, saveViewSoon, setWindowStateSource } from '../canvas/vizStore'
import { vizIndex } from '../canvas/vizIndex'
import type { CameraState } from '../canvas/engine/camera/Camera'
import { useNav } from './nav'
import { ANSWER_B_FORMS } from '../canvas/answers/names'
import { useStore } from './store'
import { RANGE_FORMS } from '../canvas/range/names'
import { LAB_FORMS } from '../canvas/lab/names'
import { ANSWERS_A } from '../canvas/answers'

const Vec3 = z.tuple([z.number(), z.number(), z.number()])
const Camera = z.object({
  target: Vec3,
  distance: z.number().positive(),
  yaw: z.number(),
  pitch: z.number(),
  fovY: z.number().positive(),
  panX: z.number(),
  panY: z.number(),
  roll: z.number().optional(),
})

const FORMS = [
  'anatomy',
  'grid',
  'ribbon',
  'wheel',
  'spheres',
  'shells',
  'clusters',
  'folders',
  ...RANGE_FORMS,
  ...LAB_FORMS,
  ...ANSWER_B_FORMS,
  ...ANSWERS_A,
] as const

export const WindowState = z.object({
  v: z.literal(1),
  page: z.enum([
    'brain',
    'files',
    'settings',
    'you',
    'review',
    'navigator',
    'lab',
    'learn',
    'pulse',
    'numbers',
    'notebooks',
    'studio',
    'research',
  ]),
  filesTab: z.enum(['sources', 'reader', 'ledger']),
  form: z.enum(FORMS),
  spec: z.object({
    order: z.enum(['oldest', 'newest', 'size']),
    dims: z.union([z.literal(2), z.literal(3)]),
    groupBy: z.enum(['space', 'project', 'source', 'speaker', 'kind', 'field']),
    colorBy: z.enum(['default', 'none', 'space', 'folder', 'kind', 'speaker', 'age', 'field', 'knowledge']),
    largest: z.number(),
    counts: z.boolean(),
  }),
  drawer: z.boolean(),
  lens: z.object({ collapsed: z.boolean(), closed: z.boolean() }),
  query: z.string().max(2000),
  selected: z.string().max(200).nullable(),
  /** where the camera was and where it was heading, the engine's clock (the idle motion goes on from
   *  there), its exposure and quality level; null when no picture stood yet */
  camera: z
    .object({
      at: Camera,
      goal: Camera,
      time: z.number().nonnegative(),
      exposure: z.number().positive(),
      quality: z.number().int().min(0).max(5),
    })
    .nullable(),
})
export type WindowState = z.infer<typeof WindowState>

/** A saved state, or null for anything else (nothing saved yet, an older shape, a broken value). */
export function parseWindowState(raw: unknown): WindowState | null {
  const r = WindowState.safeParse(raw)
  return r.success ? r.data : null
}

const flat = (c: CameraState): CameraState => ({ ...c, target: [c.target[0], c.target[1], c.target[2]] })

/** The state of the window as it is now. */
export function collectWindowState(): WindowState {
  const viz = useViz.getState()
  const nav = useNav.getState()
  const st = useStore.getState()
  const e = vizIndex.engine
  return {
    v: 1,
    // the editor, the Set-Up screen and the onboarding are never where a window reopens
    page: nav.page === 'setup' || nav.page === 'write' || nav.page === 'onboarding' ? 'brain' : nav.page,
    filesTab: nav.filesTab,
    form: viz.form,
    spec: { ...viz.spec },
    drawer: viz.drawerOpen,
    lens: { ...viz.lens },
    query: st.query,
    selected: st.selectedId,
    camera:
      e === null || vizIndex.layout === null
        ? null
        : {
            at: flat(e.camera.state),
            goal: flat(e.camera.goalState),
            time: e.simTime,
            exposure: e.exposure,
            quality: e.governor.level,
          },
  }
}

/** Puts the panels, the form and the search back (the camera is the canvas's own business: it needs
 *  the picture first). Only what differs is touched, so nothing re-renders for nothing. */
export function applyWindowState(ws: WindowState): void {
  const nav = useNav.getState()
  if (nav.filesTab !== ws.filesTab) nav.setFilesTab(ws.filesTab)
  if (nav.page !== ws.page) nav.setPage(ws.page)
  useViz.setState({
    form: ws.form,
    spec: ws.spec,
    drawerOpen: ws.drawer,
    lens: ws.lens,
  })
  const st = useStore.getState()
  if (ws.query !== st.query) {
    st.setQuery(ws.query)
    if (ws.query.trim() !== '') void st.search(ws.query)
  }
  if (ws.selected !== st.selectedId) void st.select(ws.selected)
}

let watching = false

/** Saves the window's state whenever the person changes it (debounced with the view settings). */
export function watchWindowState(): void {
  if (watching) return
  watching = true
  setWindowStateSource(collectWindowState)
  useNav.subscribe((a, b) => {
    if (a.page !== b.page || a.filesTab !== b.filesTab) saveViewSoon()
  })
  useViz.subscribe((a, b) => {
    if (a.form !== b.form || a.spec !== b.spec || a.drawerOpen !== b.drawerOpen || a.lens !== b.lens)
      saveViewSoon()
  })
  useStore.subscribe((a, b) => {
    if (a.query !== b.query || a.selectedId !== b.selectedId) saveViewSoon()
  })
}

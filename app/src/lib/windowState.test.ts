import { beforeEach, describe, expect, it, vi } from 'vitest'

// the service's settings object (`settings.ui.view`) as these tests see it
const saved = vi.hoisted(() => ({ value: {}, puts: [] as Record<string, unknown>[] }))
vi.mock('./api', async (orig) => ({
  ...(await orig<typeof import('./api')>()),
  getViewSettings: vi.fn(() => Promise.resolve(saved.value)),
  putViewSettings: vi.fn((v: Record<string, unknown>) => {
    saved.puts.push(structuredClone(v))
    saved.value = v
    return Promise.resolve()
  }),
  api: {
    status: vi.fn(() => Promise.reject(new Error('no service'))),
    records: vi.fn(() => Promise.resolve({ records: [], took_ms: 1 })),
    record: vi.fn(() => Promise.reject(new Error('no service'))),
  },
}))
vi.hoisted(() => {
  // jsdom has no matchMedia; the canvas store asks it for "reduce motion"
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

import { vizIndex } from '../canvas/vizIndex'
import { savedWindowState, saveViewNow, useViz, VIEW_DEFAULTS } from '../canvas/vizStore'
import type { Engine } from '../canvas/engine/Engine'
import { useNav } from './nav'
import { useStore } from './store'
import {
  applyWindowState,
  collectWindowState,
  parseWindowState,
  watchWindowState,
  type WindowState,
} from './windowState'

const CAMERA = {
  at: {
    target: [0.2, -0.85, 0],
    distance: 5.2,
    yaw: 0.7,
    pitch: -0.3,
    fovY: 0.61,
    panX: 110,
    panY: 0,
    roll: 0,
  },
  goal: {
    target: [0.2, -0.85, 0],
    distance: 5.0,
    yaw: 0.72,
    pitch: -0.3,
    fovY: 0.61,
    panX: 110,
    panY: 0,
    roll: 0,
  },
  time: 512.25,
  exposure: 0.82,
  quality: 3,
} satisfies NonNullable<WindowState['camera']>

/** Where a person might leave the window: nothing at its default. */
const LEFT: WindowState = {
  v: 1,
  page: 'files',
  filesTab: 'sources',
  form: 'clusters',
  spec: { order: 'size', dims: 2, groupBy: 'project', colorBy: 'age', largest: 5, counts: false },
  drawer: true,
  lens: { collapsed: true, closed: false },
  query: 'invoice',
  selected: 'rec_01HZX',
  camera: CAMERA,
}

function fakeEngine(): Engine {
  return {
    camera: { state: CAMERA.at, goalState: CAMERA.goal },
    simTime: CAMERA.time,
    exposure: CAMERA.exposure,
    governor: { level: CAMERA.quality },
  } as unknown as Engine
}

function reset(): void {
  useNav.setState({ page: 'brain', filesTab: 'ledger' })
  useViz.setState({
    form: 'anatomy',
    spec: { order: 'oldest', dims: 3, groupBy: 'space', colorBy: 'default', largest: 0, counts: true },
    drawerOpen: false,
    lens: { collapsed: false, closed: false },
    view: VIEW_DEFAULTS,
  })
  useStore.setState({ query: '', selectedId: null, detail: null, results: [] })
  vizIndex.engine = null
  vizIndex.layout = null
}

beforeEach(() => {
  reset()
  saved.value = {}
  saved.puts.length = 0
  vi.useRealTimers()
})

describe('a saved window state', () => {
  it('is read back as it was written', () => {
    expect(parseWindowState(JSON.parse(JSON.stringify(LEFT)))).toEqual(LEFT)
  })

  it('reads as nothing when it is missing, older or broken', () => {
    expect(parseWindowState(undefined)).toBeNull()
    expect(parseWindowState(null)).toBeNull()
    expect(parseWindowState('clusters')).toBeNull()
    expect(parseWindowState({})).toBeNull()
    expect(parseWindowState({ ...LEFT, v: 2 })).toBeNull()
    expect(parseWindowState({ ...LEFT, form: 'pyramid' })).toBeNull()
    expect(parseWindowState({ ...LEFT, page: 'timeline' })).toBeNull()
    expect(parseWindowState({ ...LEFT, page: 'numbers' })?.page).toBe('numbers')
    expect(parseWindowState({ ...LEFT, page: 'navigator' })?.page).toBe('navigator')
    expect(parseWindowState({ ...LEFT, page: 'settings' })?.page).toBe('settings')
    expect(parseWindowState({ ...LEFT, spec: { ...LEFT.spec, dims: 4 } })).toBeNull()
    expect(parseWindowState({ ...LEFT, lens: { collapsed: 'yes', closed: false } })).toBeNull()
    expect(parseWindowState({ ...LEFT, camera: { ...CAMERA, at: { ...CAMERA.at, distance: 0 } } })).toBeNull()
    expect(parseWindowState({ ...LEFT, camera: { ...CAMERA, time: -1 } })).toBeNull()
    expect(parseWindowState({ ...LEFT, camera: { ...CAMERA, quality: 9 } })).toBeNull()
    expect(
      parseWindowState({ ...LEFT, camera: { ...CAMERA, goal: { ...CAMERA.goal, yaw: null } } }),
    ).toBeNull()
  })

  it('may have no camera yet (closed before a picture stood)', () => {
    expect(parseWindowState({ ...LEFT, camera: null })?.camera).toBeNull()
  })
})

describe('collecting and putting back', () => {
  it('collects the defaults of a fresh window, without a camera before a picture stands', () => {
    expect(collectWindowState()).toEqual({
      v: 1,
      page: 'brain',
      filesTab: 'ledger',
      form: 'anatomy',
      spec: { order: 'oldest', dims: 3, groupBy: 'space', colorBy: 'default', largest: 0, counts: true },
      drawer: false,
      lens: { collapsed: false, closed: false },
      query: '',
      selected: null,
      camera: null,
    })
  })

  it('puts everything back where the person left it', () => {
    applyWindowState(LEFT)
    expect(useNav.getState().page).toBe('files')
    expect(useNav.getState().filesTab).toBe('sources')
    expect(useViz.getState().form).toBe('clusters')
    expect(useViz.getState().spec).toEqual(LEFT.spec)
    expect(useViz.getState().drawerOpen).toBe(true)
    expect(useViz.getState().lens).toEqual({ collapsed: true, closed: false })
    expect(useStore.getState().query).toBe('invoice')
    expect(useStore.getState().selectedId).toBe('rec_01HZX')
    // collected again (with the engine where the camera was) it is the same state
    vizIndex.engine = fakeEngine()
    vizIndex.layout = {} as typeof vizIndex.layout
    expect(collectWindowState()).toEqual(LEFT)
  })

  it('takes the camera, the clock, the exposure and the quality level from the engine', () => {
    vizIndex.engine = fakeEngine()
    vizIndex.layout = {} as typeof vizIndex.layout
    const c = collectWindowState().camera
    expect(c).toEqual(CAMERA)
    // a copy: the engine's own arrays are not kept
    expect(c?.at.target).not.toBe(CAMERA.at.target)
  })

  it('does not touch the view settings of the drawer', () => {
    useViz.setState({ view: { ...VIEW_DEFAULTS, palette: 'ocean', glow: 1.5 } })
    applyWindowState(LEFT)
    expect(useViz.getState().view.palette).toBe('ocean')
    expect(useViz.getState().view.glow).toBe(1.5)
  })
})

describe('saving', () => {
  it('saves the state with the view settings a moment after something changed', async () => {
    vi.useFakeTimers()
    watchWindowState()
    useViz.getState().setForm('spheres')
    useViz.getState().setLens({ closed: true })
    useNav.getState().setPage('files')
    expect(saved.puts).toHaveLength(0) // debounced: three changes, one save
    await vi.advanceTimersByTimeAsync(450)
    expect(saved.puts).toHaveLength(1)
    const put = saved.puts[0] ?? {}
    // every key of the drawer is still there, and the motion mode
    expect(put).toMatchObject({ ...VIEW_DEFAULTS, motion: 'full' })
    const ws = parseWindowState(put['window'])
    expect(ws?.form).toBe('spheres')
    expect(ws?.lens.closed).toBe(true)
    expect(ws?.page).toBe('files')
  })

  it('saves at once when the window closes, with the state of that instant', async () => {
    vi.useFakeTimers()
    watchWindowState()
    useStore.getState().setQuery('tax')
    useViz.getState().setDrawer(true)
    await saveViewNow()
    expect(saved.puts).toHaveLength(1)
    expect(parseWindowState(saved.puts[0]?.['window'])).toMatchObject({ query: 'tax', drawer: true })
    // the pending debounced save was folded into it
    await vi.advanceTimersByTimeAsync(1000)
    expect(saved.puts).toHaveLength(1)
  })

  it('a change of the drawer keeps the window state, and the other way round', async () => {
    vi.useFakeTimers()
    watchWindowState()
    useViz.getState().setForm('wheel')
    await vi.advanceTimersByTimeAsync(450)
    useViz.getState().setView({ palette: 'lava' })
    await vi.advanceTimersByTimeAsync(450)
    const last = saved.puts.at(-1) ?? {}
    expect(last['palette']).toBe('lava')
    expect(parseWindowState(last['window'])?.form).toBe('wheel')
  })

  it('loading splits the window state from the drawer settings', async () => {
    saved.value = { ...VIEW_DEFAULTS, palette: 'forest', motion: 'calm', window: LEFT }
    await useViz.getState().loadView()
    expect(useViz.getState().view.palette).toBe('forest')
    expect(useViz.getState().motion).toBe('calm')
    expect('window' in useViz.getState().view).toBe(false)
    expect(parseWindowState(savedWindowState())).toEqual(LEFT)
    // loading alone changes nothing on screen: only a reopened window applies it
    expect(useViz.getState().form).toBe('anatomy')
    useViz.setState({ motion: 'full' })
  })

  it('a whole round trip: leave the window, close, open again', async () => {
    watchWindowState()
    applyWindowState(LEFT)
    vizIndex.engine = fakeEngine()
    vizIndex.layout = {} as typeof vizIndex.layout
    await saveViewNow() // the window closes
    reset() // a new page: everything at its default
    expect(collectWindowState().form).toBe('anatomy')
    await useViz.getState().loadView()
    const ws = parseWindowState(savedWindowState())
    expect(ws).toEqual(LEFT)
    if (ws !== null) applyWindowState(ws)
    vizIndex.engine = fakeEngine()
    vizIndex.layout = {} as typeof vizIndex.layout
    expect(collectWindowState()).toEqual(LEFT)
  })
})

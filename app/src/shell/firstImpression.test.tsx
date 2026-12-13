// The release window on a new record (critic 7A round 2, finding 3; D-119): what a first-time buyer
// sees in the first minutes says no build words — no "LATER", no "NOT BUILT YET", no "demo places", no
// "needs embeddings 0 / n", no full brain beside "0 entries", no "0 originals" beside "21 entries".
import { act, cleanup, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})
// the canvas itself needs WebGL; the shell around it is what this test reads
vi.mock('../canvas/CanvasView', () => ({ CanvasView: () => null }))

import type { Status } from '../lib/api'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'
import { useViz } from '../canvas/vizStore'
import { useStartFlow } from '../boot/flow'
import { holdForBirth, releaseBirth } from '../canvas/birthHold'
import { answer } from '../canvas/plaintext'
import { ActivitySources } from '../alive/LiveParts'
import { useSources } from '../alive/live'
import { SourcesHead } from '../hub/SourcesPage'
import { useHub } from '../hub/store'
import { Sidebar } from './Sidebar'
import { Canvas } from './Canvas'
import { Lens } from './Lens'

const status = (records: number): Status => ({
  service: 'cortexd',
  version: '0.1.0',
  counts: { records, conversations: 0, sealed_blocks: 0, head_seq: records },
  head: null,
  open_block: null,
  last_block: null,
  jobs: [],
  record_live: false,
  stamping: { enabled: false, rfc3161: [], opentimestamps: false },
  last_verify: null,
})

beforeEach(() => {
  vi.stubGlobal(
    'fetch',
    vi.fn(() => Promise.reject(new TypeError('no service'))),
  )
  useNav.setState({ page: 'brain' })
  useStore.setState({ status: null, statusError: null, load: 'ready', results: [], query: '' })
})
afterEach(() => {
  cleanup()
  releaseBirth()
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
})

describe('the sidebar says no "later"', () => {
  it('shows only built areas, and leads to the folders without a LATER badge', () => {
    useStore.setState({ status: status(21) })
    render(<Sidebar />)
    const side = screen.getByRole('complementary', { name: 'Sidebar' })
    expect(side.textContent).not.toMatch(/later/i)
    expect(screen.queryByText('Timeline')).toBeNull()
    expect(screen.getByText('Brain')).toBeTruthy()
    const folders = screen.getByRole('button', { name: /See your folders in the Brain/ })
    act(() => {
      folders.click()
    })
    expect(useViz.getState().form).toBe('folders')
  })
})

describe('the lens on a new window', () => {
  it('starts put away as a tab, and open it never prints "needs embeddings"', () => {
    // the store's own default: a window with no saved state
    expect(useViz.getInitialState().lens).toEqual({ collapsed: false, closed: true })
    useViz.setState({ lens: { collapsed: false, closed: true } })
    render(<Lens who="all" setWho={() => undefined} inView="21" />)
    expect(screen.getByRole('button', { name: 'Open lens' })).toBeTruthy()
    expect(screen.queryByRole('region', { name: 'lens' })).toBeNull()
    cleanup()
    useViz.setState({ lens: { collapsed: false, closed: false } })
    render(<Lens who="all" setWho={() => undefined} inView="21" />)
    expect(screen.getByRole('region', { name: 'lens' }).textContent).not.toMatch(/embeddings/)
  })

  it('says "Counting…" before the record\'s layout, never "0 originals" beside the head\'s count', () => {
    const meta = { t0: 0 } as Parameters<typeof answer>[2]
    expect(answer('anatomy', {}, meta)).toBe('Counting…')
    expect(answer('anatomy', { records: 21, sources: 1 }, meta)).toMatch(/^21 originals from 1 source\./)
  })
})

describe('the canvas head on a new record', () => {
  it('says the brain is forming while the birth holds it, not "21 entries" over an empty canvas', () => {
    useStartFlow.setState({ stage: 'app' })
    useStore.setState({ status: status(21) })
    holdForBirth()
    render(<Canvas />)
    expect(screen.getByText('Your brain is forming…')).toBeTruthy()
    expect(screen.queryByText(/originals/)).toBeNull()
  })

  it('shows no brain and one way on with 0 entries (a second start of an empty record)', () => {
    useStartFlow.setState({ stage: 'app' })
    useStore.setState({ status: status(0) })
    render(<Canvas />)
    expect(screen.getByRole('status').textContent).toMatch(/Your record is empty/)
    act(() => {
      screen.getByRole('button', { name: 'Add a source' }).click()
    })
    expect(useNav.getState().page).toBe('files')
    expect(useNav.getState().filesTab).toBe('sources')
  })
})

describe('Sources says no "NOT BUILT YET" and no "demo places"', () => {
  it('lists only the sources this version reads, and names the rest once', () => {
    const row = (source: string, available: boolean) => ({
      source,
      enabled: false,
      keep_raw: false,
      retention_days: null,
      paused_since: null,
      records: 0,
      last_read_at: null,
      available,
    })
    useSources.setState({
      sources: [row('git', true), row('email', true), row('calendar', false), row('shell', false)],
    })
    render(<ActivitySources />)
    expect(document.body.textContent).not.toMatch(/NOT BUILT YET|Later phase|Phase 7/)
    expect(screen.getByText('Git')).toBeTruthy()
    expect(screen.queryByText('Calendar')).toBeNull()
    expect(screen.getByText('In a later version: Calendar, Shell history.')).toBeTruthy()
  })

  it('never shows the "demo places" tag in a release build', () => {
    vi.stubEnv('DEV', false)
    useHub.setState({
      data: {
        sources: [],
        record_live: { on: true, recording: true, paused_by: null },
        places: { known: true, invented: true },
      },
    })
    render(<SourcesHead />)
    expect(document.body.textContent).not.toMatch(/demo places/)
  })
})

describe('Pulse wall mode keeps its second row whole (D-099, D-120)', () => {
  it('lets a wall row grow with its text instead of cutting it', async () => {
    // CSS modules import as empty objects under vitest: the file is read from disk (vitest runs in app/)
    const FS = 'node:fs'
    const fs = (await import(/* @vite-ignore */ FS)) as { readFileSync: (p: string, e: 'utf8') => string }
    const root = (globalThis as unknown as { process: { cwd: () => string } }).process.cwd()
    const css = fs.readFileSync(`${root}/src/pulse/pulse.module.css`, 'utf8')
    const wall = /\.pulse\[data-wall\] \.grid \{([^}]*)\}/.exec(css)?.[1] ?? ''
    expect(wall).toMatch(/grid-auto-rows:\s*minmax\(150px, auto\)/)
    expect(wall).not.toMatch(/overflow:\s*hidden/)
  })
})

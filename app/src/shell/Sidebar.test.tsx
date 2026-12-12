import { act, cleanup, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

// the sidebar opens Your AI (⌘J), whose store reaches the canvas store; that one asks for
// "reduce motion" when it loads, and jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})
import type { Status } from '../lib/api'
import { pageTitle, useNav } from '../lib/nav'
import { notePressure, usePressure } from '../lib/pressure'
import { useStore } from '../lib/store'
import { Sidebar } from './Sidebar'

const status: Status = {
  service: 'cortexd',
  version: '0.1.0',
  counts: { records: 12, conversations: 2, sealed_blocks: 1, head_seq: 12 },
  head: null,
  open_block: null,
  last_block: null,
  jobs: [{ id: 'job_1', type: 'import_source', progress: 0.4, detail: null }],
  record_live: false,
  stamping: { enabled: false, rfc3161: [], opentimestamps: false },
  last_verify: null,
}

beforeEach(() => {
  // the search field asks for records; no service answers in this test
  vi.stubGlobal(
    'fetch',
    vi.fn(() => Promise.reject(new TypeError('no service'))),
  )
  usePressure.setState({ level: 'normal', jobsHeld: false })
  useNav.setState({ page: 'brain' })
  useStore.setState({ status: null, statusError: null })
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

const line = (): HTMLElement => {
  const el = document.querySelector<HTMLElement>('[data-pressure]')
  if (el === null) throw new Error('no status line')
  return el
}

describe('status line under memory pressure (20 §3.6)', () => {
  it('says "Saving memory" while the level is not normal, and goes back by itself', () => {
    render(<Sidebar />)
    expect(line().textContent).toBe('No AI running now')
    act(() => {
      notePressure({ level: 'warn', jobs_held: false })
    })
    expect(line().textContent).toBe('Saving memory')
    expect(line().dataset['pressure']).toBe('warn')
    act(() => {
      notePressure({ level: 'critical', jobs_held: true })
    })
    expect(line().textContent).toBe('Saving memory')
    act(() => {
      notePressure({ level: 'normal', jobs_held: false })
    })
    expect(line().textContent).toBe('No AI running now')
  })

  it('keeps the running job on the second line and says when it waits', () => {
    useStore.setState({ status })
    render(<Sidebar />)
    expect(line().textContent).toBe('Running nowimporting 40%')
    act(() => {
      notePressure({ level: 'warn', jobs_held: false })
    })
    expect(line().textContent).toBe('Saving memoryimporting 40%')
    act(() => {
      notePressure({ level: 'critical', jobs_held: true })
    })
    expect(line().textContent).toBe('Saving memoryimporting 40% · waiting')
  })
})

describe('the built-in AI in the status line (spec 22 §1)', () => {
  it('says "Built-in AI · organising" while its helper works, and shows a download with size and speed', () => {
    useStore.setState({
      status: {
        ...status,
        jobs: [{ id: 'job_2', type: 'classify', progress: 0.42, detail: { done: 42, total: 310 } }],
        builtin_running: true,
      },
    })
    render(<Sidebar />)
    expect(line().textContent).toBe('Built-in AIorganising 42 / 310')
    cleanup()
    useStore.setState({
      status: {
        ...status,
        jobs: [
          {
            id: 'job_3',
            type: 'model_download',
            progress: 0.25,
            detail: { done: 1.2e9, total: 4.9e9, bytes_per_s: 18e6, eta_s: 205 },
          },
        ],
      },
    })
    render(<Sidebar />)
    expect(line().textContent).toBe('Downloading the built-in AI1.2 GB of 4.9 GB · 18 MB/s · 3 min left')
  })
})

describe('Settings in the navigation', () => {
  it('opens from "Settings…" of the app menu (the shell sends cortex:open-settings)', () => {
    act(() => {
      useNav.getState().setPage('brain')
    })
    render(<Sidebar />)
    act(() => {
      window.dispatchEvent(new Event('cortex:open-settings'))
    })
    expect(useNav.getState().page).toBe('settings')
  })
  it('opens with ⌘, and names the window', () => {
    render(<Sidebar />)
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: ',', metaKey: true }))
    })
    expect(useNav.getState().page).toBe('settings')
    expect(pageTitle('settings')).toBe('cortex — Settings')
    expect(pageTitle('brain')).toBe('cortex — Brain')
    expect(pageTitle('files', 'sources')).toBe('cortex — Sources')
    // no entry of the sidebar is marked: Settings is not one of its ten areas (08 §4.3)
    expect(screen.queryByRole('button', { current: 'page' })).toBeNull()
  })
})

describe('Pulse on ⌘5 (12 §1, phase 5 list; D-097)', () => {
  it('⌘5 opens Pulse, ⌘0 opens You, and the sidebar shows both keys', () => {
    render(<Sidebar />)
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: '5', code: 'Digit5', metaKey: true }))
    })
    expect(useNav.getState().page).toBe('pulse')
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: '0', code: 'Digit0', metaKey: true }))
    })
    expect(useNav.getState().page).toBe('you')
    expect(screen.getByTitle('Pulse (⌘5) · wall ⇧⌘P')).toBeTruthy()
    expect(screen.getByTitle('You (⌘0) · Lessons, Memory, Recall Log')).toBeTruthy()
  })
})

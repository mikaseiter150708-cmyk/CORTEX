import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useStartFlow } from '../boot/flow'
import { LookingBack } from './LookingBack'
import { QuickCapture } from './QuickCapture'
import { ProxyPart, readLine } from './SettingsParts'
import { TodayPage } from './TodayPage'
import { useCapture, useLookback, useToday } from './store'

// the canvas store (motion mode) asks for "reduce motion" when it loads; jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

const BRIEF = {
  day: '2026-12-03',
  written_at: 1,
  mode: 'no_ai',
  new_counts: { records: 12, sources: 2, facts: 0, notes_updated: 0 },
  new_lessons: [
    { id: 'les_1', rule: 'Before long renders, ask first.', severity: 'critical', times_corrected: 3 },
  ],
  violated_lessons: [],
  open_conflicts: 2,
  inbox_open: 5,
  on_this_day: [
    { years_ago: 1, record_id: 'rec_old', excerpt: 'Sailing again in spring.', day: '2025-12-03' },
  ],
  forgotten_ideas: [],
  unconnected_thoughts: [
    {
      bridge_id: 'brg_1',
      idea: 'Both talk about pricing and seat.',
      a: 'rec_a',
      a_type: 'record',
      c: 'rec_c',
      c_type: 'record',
    },
  ],
  archived_lessons: [],
  recall_stats: { reads_today: 41, by_client: {}, lessons_delivered: 0, mistakes_avoided_estimate: 0 },
  mistakes_avoided_benchmark: null,
  sealed: null,
}

type Call = { method: string; path: string; body: unknown }
let calls: Call[] = []
let reply: (c: Call) => unknown = () => ({ brief: BRIEF })

function ok(v: unknown, status = 200): Promise<Response> {
  return Promise.resolve(
    new Response(JSON.stringify(v), { status, headers: { 'Content-Type': 'application/json' } }),
  )
}

beforeEach(() => {
  calls = []
  reply = (c) => (c.path.startsWith('/api/today') ? { brief: BRIEF } : { ok: true })
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string, init?: RequestInit) => {
      const c: Call = {
        method: init?.method ?? 'GET',
        path: url,
        body: typeof init?.body === 'string' ? (JSON.parse(init.body) as unknown) : null,
      }
      calls.push(c)
      const r = reply(c)
      return r instanceof Promise ? r : ok(r)
    }),
  )
  vi.stubGlobal(
    'matchMedia',
    vi.fn(() => ({ matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn() })),
  )
  useStartFlow.setState({ stage: 'app' })
  useToday.setState({ brief: null, loading: false, writing: false, error: null })
  useLookback.setState({ data: null, error: null })
  useCapture.setState({ open: false, text: '', done: null, error: null })
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

const settle = async (): Promise<void> => {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0))
  })
}

describe('Review → Today', () => {
  it('shows the numbers, the sections and asks a model only where one is needed', async () => {
    render(<TodayPage />)
    await settle()
    expect(screen.getByRole('heading', { name: 'Thursday, 3 December 2026' })).toBeTruthy()
    expect(screen.getByText('read by your AIs')).toBeTruthy()
    expect(screen.getByText('Before long renders, ask first.')).toBeTruthy()
    expect(screen.getByText('Sailing again in spring.')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Not useful' }))
    await settle()
    const fb = calls.find((c) => c.path === '/api/bridges/brg_1/feedback')
    expect(fb?.body).toEqual({ useful: false })
    expect(screen.queryByText('Both talk about pricing and seat.')).toBeNull()
  })

  it('offers to write the brief when there is none', async () => {
    reply = (c) => (c.method === 'GET' ? { brief: null } : { brief: BRIEF })
    render(<TodayPage />)
    await settle()
    fireEvent.click(screen.getByRole('button', { name: 'Write it now' }))
    await settle()
    expect(calls.some((c) => c.path === '/api/today/write' && c.method === 'POST')).toBe(true)
    expect(screen.getByText('read by your AIs')).toBeTruthy()
  })
})

describe('You → Looking back', () => {
  it('says when it is too early', async () => {
    reply = () => ({ drifts: [], breaks: [], comebacks: [], months: [], too_early: true })
    render(<LookingBack />)
    await settle()
    expect(
      screen.getByText('Not enough time has passed to see patterns. Come back after a few months.'),
    ).toBeTruthy()
  })
})

describe('Quick capture ⌥⌘K', () => {
  it('opens on the shortcut, hints the prefix, seals and keeps the text on failure', async () => {
    reply = () => ({
      kind: 'daily',
      record_id: 'rec_x',
      ledger_seq: 9,
      note_id: 'note_x',
      file: null,
      confirmation: 'Sealed · 19:02',
    })
    render(<QuickCapture />)
    fireEvent.keyDown(window, { code: 'KeyK', metaKey: true, altKey: true })
    await settle()
    const field = screen.getByRole('textbox', { name: 'Capture a thought' })
    fireEvent.change(field, { target: { value: 'note Buy milk' } })
    expect(screen.getByText("Adds to today's daily note")).toBeTruthy()
    fireEvent.keyDown(field, { key: 'Enter' })
    await settle()
    expect(calls.find((c) => c.path === '/api/capture')?.body).toEqual({ text: 'note Buy milk' })
    expect(screen.getByRole<HTMLInputElement>('textbox', { name: 'Capture a thought' }).value).toBe(
      'Sealed · 19:02',
    )
    // a failure keeps the text
    useCapture.setState({ open: true, text: 'keep me', done: null })
    reply = () => ok({ error: { code: 'INTERNAL', message: 'x' } }, 500)
    await settle()
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Capture a thought' }), { key: 'Enter' })
    await settle()
    expect(screen.getByText('Could not save. Your text is kept here.')).toBeTruthy()
    expect(useCapture.getState().text).toBe('keep me')
  })
})

describe('Settings → Memory proxy', () => {
  it('lists the apps with their reads and shows a new address once', async () => {
    const apps = {
      enabled: false,
      port: 7777,
      apps: [
        {
          slug: 'cursor',
          name: 'Cursor',
          upstream_kind: 'anthropic',
          upstream_base: 'https://api.anthropic.com',
          enabled: true,
          inject: true,
          store: true,
          budget_tokens: 1500,
          requests_today: 50,
          injected_today: 41,
        },
      ],
    }
    reply = (c) =>
      c.path === '/api/proxy/apps' && c.method === 'POST'
        ? {
            slug: 'zed',
            base_url: 'http://127.0.0.1:7777/a/zed.k7f2q9abcdefghij/',
            note: 'Copy this address now.',
          }
        : c.path === '/api/proxy/apps'
          ? apps
          : { ok: true }
    render(<ProxyPart />)
    await settle()
    expect(screen.getByText('Cursor read from CORTEX 41 times today')).toBeTruthy()
    fireEvent.change(screen.getByRole('textbox', { name: 'App name' }), { target: { value: 'Zed' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add app' }))
    await settle()
    expect(calls.find((c) => c.method === 'POST' && c.path === '/api/proxy/apps')?.body).toEqual({
      name: 'Zed',
      upstream_kind: 'anthropic',
    })
    expect(screen.getByText('http://127.0.0.1:7777/a/zed.k7f2q9abcdefghij/')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Save turns: yes' }))
    await settle()
    expect(calls.find((c) => c.path === '/api/proxy/apps/cursor')?.body).toEqual({ store: false })
    expect(readLine('Zed', 0)).toBe('Zed has not read from CORTEX today')
  })
})

// The launcher page (02 §9, test 33 — the window part): the modes, `+ idea` saves and shows
// "Sealed 21:14 · verified", `?` shows a short answer with its source, and before the sign-in the
// page shows the lock line alone and asks the service for nothing of the record.
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Launcher } from './Launcher'
import { heightFor, modeOf, plainLine, sealedLine, step } from './model'

const json = (body: unknown, status = 200): Promise<Response> =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
  )

let locked = false
let calls: { method: string; path: string; body: unknown }[] = []

const route = (url: string, init?: RequestInit): Promise<Response> => {
  const path = url.replace(/^https?:\/\/[^/]+/, '')
  const method = init?.method ?? 'GET'
  const body: unknown = typeof init?.body === 'string' ? JSON.parse(init.body) : null
  calls.push({ method, path, body })
  if (path === '/api/lock') return json({ locked, profile: null })
  if (locked) return json({ error: { code: 'CORTEX_LOCKED', message: 'cortex is locked' } }, 423)
  if (path.startsWith('/api/launcher?q=')) {
    return json({
      mode: { mode: 'search', text: 'atlas' },
      items: [
        { kind: 'note', id: 'note_1', title: 'Atlas roadmap', subtitle: 'Offline first', score: 0.9 },
        {
          kind: 'record',
          id: 'rec_1',
          title: 'Atlas sync conflicts…',
          subtitle: 'Atlas kickoff',
          score: 0.7,
        },
      ],
    })
  }
  if (path === '/api/add') {
    return json({
      id: 'rec_new',
      sealed_at: new Date(2026, 11, 6, 21, 14).getTime(),
      verified: true,
      author: 'human',
    })
  }
  if (path === '/api/launcher/ask') {
    return json({
      answer: 'You want a quiet launcher mode that shows only your own notes [1].',
      found: true,
      mode: 'extractive',
      citations: [
        { n: 1, type: 'record', id: 'rec_new', quote: 'idea: a quiet launcher mode', date: '2026-12-06' },
      ],
    })
  }
  return json({})
}

beforeEach(() => {
  locked = false
  calls = []
  vi.stubGlobal('fetch', vi.fn(route))
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

describe('launcher model', () => {
  it('reads the prefixes of 02 §9', () => {
    expect(modeOf('? what did I decide')).toEqual({ mode: 'ask', text: 'what did I decide' })
    expect(modeOf('+ idea')).toEqual({ mode: 'capture', text: 'idea' })
    expect(modeOf('> seal now')).toEqual({ mode: 'command', text: 'seal now' })
    expect(modeOf('save https://x.test/a')).toEqual({ mode: 'save', text: 'https://x.test/a' })
    expect(modeOf('atlas')).toEqual({ mode: 'search', text: 'atlas' })
  })
  it('sizes the window 56 px up to 480 px and wraps the selection', () => {
    expect(heightFor(0)).toBe(56)
    expect(heightFor(3)).toBe(56 + 8 + 132)
    // whole rows only: nine fit, the rest scroll (critic 8A X6)
    expect(heightFor(40)).toBe(56 + 8 + 9 * 44)
    expect(heightFor(1, 1000)).toBe(480)
  })
  it('shows imported Markdown as plain words (critic 8A X3)', () => {
    expect(plainLine('# Atlas A calm note app')).toBe('Atlas A calm note app')
    expect(plainLine('- Wrote down the [[Atlas]] launch order')).toBe('Wrote down the Atlas launch order')
    expect(plainLine('TODO write the feedback')).toBe('To do: write the feedback')
    expect(plainLine('2026_03_03')).toBe('3 Mar 2026')
    // an outline note's block addresses are not words (agent S, round 3)
    expect(plainLine('Freeze the wire format ^blk-fdfr0tjdc6 Write the guide ^blk-r95b17q16t')).toBe(
      'Freeze the wire format Write the guide',
    )
    expect(plainLine('Before tagging: ![[Atlas launch plan#^blk-fdfr0tjdc6]]')).toBe(
      'Before tagging: Atlas launch plan',
    )
    expect(step(0, 3, -1)).toBe(2)
    expect(step(2, 3, 1)).toBe(0)
  })
  it('confirms a capture as the spec writes it', () => {
    expect(sealedLine(new Date(2026, 11, 6, 21, 14).getTime(), true)).toBe('Sealed 21:14 · verified')
  })
})

describe('launcher window', () => {
  it('before the sign-in: the lock line alone, nothing of the record asked for', async () => {
    locked = true
    render(<Launcher />)
    await screen.findByText('CORTEX is locked. Sign in in the CORTEX window first.')
    expect(screen.queryByRole('textbox')).toBeNull()
    expect(calls.map((c) => c.path)).toEqual(['/api/lock'])
  })

  it('searches while typing and lists notes and entries', async () => {
    render(<Launcher />)
    const box = await screen.findByRole('textbox', { name: 'Launcher' })
    fireEvent.change(box, { target: { value: 'atlas' } })
    await screen.findByText('Atlas roadmap')
    expect(screen.getAllByRole('option')).toHaveLength(2)
    expect(calls.some((c) => c.path === '/api/launcher?q=atlas')).toBe(true)
  })

  it('+ idea saves, seals and says so', async () => {
    render(<Launcher />)
    const box = await screen.findByRole('textbox', { name: 'Launcher' })
    fireEvent.change(box, { target: { value: '+ idea: a quiet launcher mode' } })
    fireEvent.keyDown(box, { key: 'Enter' })
    await screen.findByText('Sealed 21:14 · verified')
    const add = calls.find((c) => c.path === '/api/add')
    expect(add?.body).toEqual({ text: 'idea: a quiet launcher mode', client: 'launcher' })
  })

  it('? answers briefly with its source', async () => {
    render(<Launcher />)
    const box = await screen.findByRole('textbox', { name: 'Launcher' })
    fireEvent.change(box, { target: { value: '? quiet launcher' } })
    fireEvent.keyDown(box, { key: 'Enter' })
    await screen.findByText(/You want a quiet launcher mode/)
    await waitFor(() => {
      expect(screen.getByLabelText('Answer').textContent).toContain('idea: a quiet launcher mode')
    })
    expect(screen.getByText('[1]')).toBeTruthy()
  })
})

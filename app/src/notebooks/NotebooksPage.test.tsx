import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useStartFlow } from '../boot/flow'
import { NotebooksPage } from './NotebooksPage'
import { lineAt, radial, savedOnce, splitMarkers, type MindNode, type ScriptLine } from './model'
import { useNotebooks } from './store'

// the canvas store asks for "reduce motion" when it loads; jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

const FOOT = {
  n: 1,
  source_type: 'conversation',
  source_id: 'conv_A',
  label: 'Sync server',
  unit_type: 'record',
  unit_id: 'rec_1',
  quote: 'We will use Postgres for the sync server.',
  start_char: 0,
  end_char: 41,
  date: '2026-12-01',
  claimed: true,
  speaker: 'user',
  page: null,
  time_ms: null,
}
const SOURCES = [
  {
    type: 'conversation',
    id: 'conv_A',
    enabled: true,
    added_at: 1,
    label: 'Sync server',
    units: 4,
    missing: false,
  },
  {
    type: 'note',
    id: 'note_B',
    enabled: false,
    added_at: 2,
    label: 'Sync decision',
    units: 1,
    missing: false,
  },
]
const NB = {
  id: 'nbk_1',
  title: 'Sync and study',
  description: null,
  created_at: 1,
  updated_at: 1,
  sources: SOURCES,
  outputs: [
    { id: 'nbo_map', kind: 'mindmap', title: 'Mind map: Sync and study', created_at: 1_796_115_600_000 },
  ],
}
const ANSWER = {
  question: 'Which database?',
  answer:
    'From your sources:\n- You wrote (1 December 2026): “We will use Postgres for the sync server.” [1]',
  mode: 'extractive',
  found: true,
  footnotes: [FOOT],
  sources_read: 1,
  passages_read: 4,
  uncited: [],
  removed_markers: 0,
  model: null,
  refused: null,
  suggested: ['What do my sources say about sync server?'],
  latency_ms: 3,
}
const MAP = {
  title: 'Sync and study',
  nodes: 3,
  footnotes: [FOOT],
  root: {
    id: 'm0',
    label: 'Sync and study',
    weight: 9,
    refs: [],
    question: 'What are the main points of Sync and study?',
    children: [
      {
        id: 'm1',
        label: 'sync server',
        weight: 4,
        refs: [1],
        question: 'What do my sources say about sync server?',
        children: [
          {
            id: 'm2',
            label: 'Postgres',
            weight: 2,
            refs: [1],
            question: 'What do my sources say about sync server and Postgres?',
            children: [],
          },
        ],
      },
    ],
  },
}
const QUIZ = {
  title: 'Quiz',
  footnotes: [FOOT],
  questions: [
    {
      i: 0,
      kind: 'multiple_choice',
      prompt: 'We will use _____ for the sync server.',
      options: ['SQLite', 'Postgres', 'Redis', 'Mongo'],
      answer: 'Postgres',
      refs: [1],
    },
  ],
}

type Call = { method: string; path: string; body: unknown }
let calls: Call[] = []
let nb = NB
const answer = (body: unknown, status = 200): Promise<Response> =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
  )

beforeEach(() => {
  calls = []
  nb = { ...NB, sources: SOURCES.map((s) => ({ ...s })) }
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string, init?: RequestInit) => {
      const c: Call = {
        method: init?.method ?? 'GET',
        path: url,
        body: typeof init?.body === 'string' ? (JSON.parse(init.body) as unknown) : null,
      }
      calls.push(c)
      if (url === '/api/notebooks' && c.method === 'GET')
        return answer({
          notebooks: [
            {
              id: 'nbk_1',
              title: NB.title,
              description: null,
              sources: 2,
              enabled: 1,
              outputs: 1,
              updated_at: 1,
            },
          ],
        })
      if (url === '/api/notebooks/nbk_1' && c.method === 'GET') return answer({ notebook: nb })
      if (url.startsWith('/api/notebooks/nbk_1/sources/') && c.method === 'PATCH') {
        const id = decodeURIComponent(url.split('/').pop() ?? '')
        const on = (c.body as { enabled: boolean }).enabled
        nb = { ...nb, sources: nb.sources.map((s) => (s.id === id ? { ...s, enabled: on } : s)) }
        return answer({ notebook: nb })
      }
      if (url === '/api/notebooks/nbk_1/chat')
        return answer({ ...ANSWER, question: (c.body as { question: string }).question })
      if (url === '/api/notebooks/nbk_1/units/rec_1')
        return answer({
          unit: {
            source_type: 'conversation',
            source_id: 'conv_A',
            unit_type: 'record',
            unit_id: 'rec_1',
            label: 'Sync server',
            text: 'We will use Postgres for the sync server. It scales.',
            at: 1,
            claimed: true,
            speaker: 'user',
            page: null,
            time_ms: null,
          },
        })
      if (url === '/api/notebooks/nbk_1/outputs/nbo_map')
        return answer({
          output: {
            id: 'nbo_map',
            notebook_id: 'nbk_1',
            kind: 'mindmap',
            title: 'Mind map',
            options: {},
            body: MAP,
            model: null,
            created_at: 1,
          },
        })
      if (url === '/api/notebooks/nbk_1/studio/quiz')
        return answer({
          output: {
            id: 'nbo_q',
            notebook_id: 'nbk_1',
            kind: 'quiz',
            title: 'Quiz',
            options: {},
            body: QUIZ,
            model: null,
            created_at: 1,
          },
        })
      if (url === '/api/notebooks/nbk_1/outputs/nbo_q/grade')
        return answer({
          attempt_id: 'qza_1',
          score: 1,
          total: 1,
          summary: '1 / 1 · 100 %',
          results: [
            {
              i: 0,
              given: 'Postgres',
              correct: true,
              expected: 'Postgres',
              graded_by: 'choice',
              source: FOOT,
            },
          ],
        })
      return answer({ error: { code: 'NOT_FOUND', message: 'no' } }, 404)
    }),
  )
  window.location.hash = ''
  useStartFlow.setState({ stage: 'app' })
  useNotebooks.setState(useNotebooks.getInitialState(), true)
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

const settle = async (): Promise<void> => {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0))
  })
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0))
  })
}
const sent = (path: string, method = 'POST'): Call[] =>
  calls.filter((c) => c.path === path && c.method === method)

describe('Lab → Notebooks', () => {
  it('opens the newest notebook with its sources and their switches', async () => {
    render(<NotebooksPage />)
    await settle()
    expect(screen.getByRole('heading', { name: 'Sync and study' })).toBeTruthy()
    const sync = screen.getByRole('switch', { name: 'Sync server' })
    expect(sync.getAttribute('aria-checked')).toBe('true')
    expect(screen.getByRole('switch', { name: 'Sync decision' }).getAttribute('aria-checked')).toBe('false')
    expect(screen.getByText('1 of 2 on')).toBeTruthy()
    // switching a source on goes to the service
    fireEvent.click(screen.getByRole('switch', { name: 'Sync decision' }))
    await settle()
    expect(sent('/api/notebooks/nbk_1/sources/note_B', 'PATCH')[0]?.body).toEqual({ enabled: true })
    expect(screen.getByText('2 of 2 on')).toBeTruthy()
  })

  it('answers with footnote chips that open the evidence at the quoted words', async () => {
    render(<NotebooksPage />)
    await settle()
    fireEvent.change(screen.getByRole('textbox', { name: 'Ask only these sources' }), {
      target: { value: 'Which database?' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Ask' }))
    await settle()
    expect(sent('/api/notebooks/nbk_1/chat')[0]?.body).toEqual({ question: 'Which database?' })
    expect(screen.getByText('No AI · quoted from your sources', { exact: false })).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Source 1' }))
    await settle()
    const panel = screen.getByRole('complementary', { name: 'Source 1' })
    expect(within(panel).getByText('We will use Postgres for the sync server.').tagName).toBe('MARK')
    expect(within(panel).getByText('Sync server · 1 December 2026 (date not proven)')).toBeTruthy()
  })

  it('asks the question of a mind map node in the chat (15 test 22)', async () => {
    window.location.hash = '#page=notebooks&out=nbo_map'
    render(<NotebooksPage />)
    await settle()
    const node = screen.getByRole('button', {
      name: 'What do my sources say about sync server and Postgres?',
    })
    fireEvent.click(node)
    await settle()
    expect(sent('/api/notebooks/nbk_1/chat')[0]?.body).toEqual({
      question: 'What do my sources say about sync server and Postgres?',
    })
    // back in the chat, with the answer
    expect(screen.getByRole('textbox', { name: 'Ask only these sources' })).toBeTruthy()
  })

  it('grades a quiz and shows the source of each answer (15 test 23)', async () => {
    render(<NotebooksPage />)
    await settle()
    fireEvent.click(screen.getByRole('button', { name: /^Quiz/ }))
    await settle()
    fireEvent.click(screen.getByRole('radio', { name: 'Postgres' }))
    fireEvent.click(screen.getByRole('button', { name: 'Check answers' }))
    await settle()
    expect(sent('/api/notebooks/nbk_1/outputs/nbo_q/grade')[0]?.body).toEqual({ answers: ['Postgres'] })
    expect(screen.getByText('1 / 1 · 100 %')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Source 1' })).toBeTruthy()
    // the verdict is in words; no green or red class decides it (08 rule 2)
    expect(screen.getByText('Right.')).toBeTruthy()
  })
})

describe('notebook helpers', () => {
  it('lists each kind of saved output once, newest, with its count (critic N12)', () => {
    const o = (id: string, kind: string, at: number) => ({ id, kind, title: null, created_at: at })
    const v = savedOnce([o('a', 'mindmap', 1), o('b', 'quiz', 2), o('c', 'mindmap', 3)])
    expect(v.map((x) => [x.o.id, x.count])).toEqual([
      ['c', 2],
      ['b', 1],
    ])
  })

  it('finds the line being read from the spoken times', () => {
    const l = (i: number, a: number, b: number): ScriptLine => ({
      i,
      voice: 'VOICE_A',
      chapter: 0,
      text: 'x',
      refs: [],
      statement: false,
      start_ms: a,
      end_ms: b,
    })
    const lines = [l(0, 0, 1000), l(1, 1350, 3000)]
    expect(lineAt(lines, 500)).toBe(0)
    expect(lineAt(lines, 2000)).toBe(1)
    expect(lineAt(lines, 9000)).toBeNull()
  })

  it('splits footnote markers it knows and leaves others as text', () => {
    expect(splitMarkers('A [1] b [7] c [2].', [1, 2])).toEqual([
      { text: 'A ' },
      { n: 1 },
      { text: ' b [7] c ' },
      { n: 2 },
      { text: '.' },
    ])
  })
  it('lays the mind map out on rings', () => {
    const root = MAP.root as MindNode
    const p = radial(root, 400)
    expect(p).toHaveLength(3)
    expect(p[0]).toMatchObject({ x: 200, y: 200, depth: 0 })
    const d1 = Math.hypot((p[1]?.x ?? 0) - 200, (p[1]?.y ?? 0) - 200)
    const d2 = Math.hypot((p[2]?.x ?? 0) - 200, (p[2]?.y ?? 0) - 200)
    expect(d1).toBeCloseTo(100)
    expect(d2).toBeGreaterThan(d1)
  })
})

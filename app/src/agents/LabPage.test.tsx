import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useStartFlow } from '../boot/flow'
import { useViz } from '../canvas/vizStore'
import { LabPage } from './LabPage'
import { useAgents, useLab } from './store'

// the canvas store (motion) asks for "reduce motion" when it loads; jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

const RUN = {
  id: 'cou_01M8Z7PHN04GT6WCF5R6GGVJWF',
  header: 'COUNCIL · CALL VJWF · FROM CLAUDE CODE · 6 STREAMS · 3 MODELS · 4 KEPT · 2 DECLINED · 1 S · $0.06',
  question: 'Which database fits the sync feature?',
  origin: 'mcp:claude-code',
  task_kind: 'other',
  models: ['claude', 'gpt', 'local'],
  status: 'done',
  agreement: 'disputed',
  cost_usd: 0.06,
  started_at: 1,
  finished_at: 2,
  answer_md: 'Positions differ:',
  recall_hash: 'ab',
  columns: ['ARRIVE', 'RECALL', 'DECOMPOSE', 'SOLVE', 'VERIFY', 'COMPOSE', 'ANSWER', 'LEARN'].map(
    (stage) => ({
      stage,
      reached: stage !== 'LEARN',
      cells:
        stage === 'VERIFY'
          ? [
              {
                stage: 'verify',
                model: 'local',
                sub: 0,
                content: 'gpt: declined',
                verdict: 'declined',
                reason: 'arithmetic: 12*7 != 82',
                tokens_in: null,
                tokens_out: null,
                cost_minor: null,
                at: 5,
              },
            ]
          : [],
    }),
  ),
}
const CONST = {
  core: { serving: 2, line: 'SERVING · 2 CALLS OPEN', certified: 20, certified_line: 'CERTIFIED · 20' },
  clients: [
    {
      id: 'agt_1',
      slug: 'cc',
      label: 'CLAUDE CODE · MCP',
      locality: 'cloud',
      last_seen: 1,
      active: true,
      calls: 3,
    },
    {
      id: 'agt_2',
      slug: 'cu',
      label: 'CURSOR · MCP',
      locality: 'cloud',
      last_seen: 1,
      active: false,
      calls: 1,
    },
  ],
  calls: [{ id: 1, client: 'agt_1', tool: 'recall', status: 'ok', latency_ms: 40, visible_ms: 600, at: 1 }],
  costs: [],
  cursor: 1,
}
const SWARM = {
  session: 'conv_x',
  agent: 'Claude Code',
  project: 'atlas',
  header: 'CLAUDE CODE / FILE SWARM · ATLAS · 2 FILES',
  started_at: 0,
  ended_at: 100,
  totals: { files: 2, lines_read: 5, lines_changed: 1, tokens: 9 },
  files: [
    {
      path: 'src/a.ts',
      reads: 1,
      edits: 0,
      creates: 0,
      deletes: 0,
      lines_read: 5,
      lines_changed: 0,
      first_at: 10,
      last_at: 10,
      accesses: 1,
      in_context: true,
      marks: [],
    },
    {
      path: 'src/b.tsx',
      reads: 0,
      edits: 0,
      creates: 1,
      deletes: 0,
      lines_read: 0,
      lines_changed: 3,
      first_at: 60,
      last_at: 60,
      accesses: 1,
      in_context: true,
      marks: [{ id: 'les_1', rule: 'Never put data loading into b.tsx.' }],
    },
  ],
  edges: [{ from: 'src/a.ts', to: 'src/b.tsx', kind: 'import', weight: 1 }],
  timeline: [
    { at: 10, path: 'src/a.ts', op: 'read' },
    { at: 60, path: 'src/b.tsx', op: 'create' },
  ],
  accesses: {
    'src/b.tsx': [
      {
        path: 'src/b.tsx',
        op: 'create',
        at: 60,
        record: 'rec_1',
        lines: 3,
        excerpt: 'export default function B()',
        before: { record: 'rec_0', speaker: 'assistant', text: 'I will rewrite b', at: 50 },
      },
    ],
  },
}
const OPS = {
  session: 'conv_x',
  agent: 'Claude Code',
  headline: 'BUILD AT THE SPEED OF THOUGHT.',
  metrics: {
    latency_ms: 1800,
    tokens: 900,
    tool_calls: 11,
    context: 900,
    context_estimate: true,
    memory: 0,
    status: 'TESTING',
  },
  roles: [
    {
      n: '02',
      role: 'test_runner',
      title: 'TEST RUNNER · checks',
      calls: 2,
      detail: { passed: 1, failed: 1 },
    },
  ],
  terminal: { command: 'cargo test', at: 1, failed: false },
  verification: {
    tests: [
      { at: 1, passed: false, command: 'cargo test' },
      { at: 2, passed: true, command: 'cargo test' },
    ],
  },
  pipeline: [{ part: 0, role: 'code_review', calls: 4 }],
}

const ROUTER = {
  mode: 'off',
  min_trials: 20,
  kinds: [
    {
      task_kind: 'code',
      cells: [
        { model: 'claude', task_kind: 'code', score: 0.7, trials: 46, wins: 33, label: '0.70' },
        { model: 'qwen', task_kind: 'code', score: null, trials: 7, wins: 3, label: 'too few' },
      ],
      best: { model: 'claude', task_kind: 'code', score: 0.7, trials: 46, wins: 33, label: '0.70' },
    },
    { task_kind: 'math', cells: [], best: null },
  ],
}

const answer = (body: unknown, status = 200): Promise<Response> =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
  )

let paths: string[] = []

beforeEach(() => {
  paths = []
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string) => {
      paths.push(url)
      if (url.startsWith('/api/p6b/constellation')) return answer(CONST)
      if (url === '/api/p6b/council/runs')
        return answer({
          runs: [
            {
              id: RUN.id,
              question: RUN.question,
              status: 'done',
              agreement: 'disputed',
              cost_minor: 6,
              started_at: 1,
            },
          ],
        })
      if (url.startsWith('/api/p6b/council/runs/')) return answer(RUN)
      if (url.startsWith('/api/p6b/swarm/')) return answer(SWARM)
      if (url.startsWith('/api/p6b/ops/')) return answer(OPS)
      if (url === '/api/p6b/router') return answer(ROUTER)
      return answer({}, 404)
    }),
  )
  useStartFlow.setState({ stage: 'app' })
  useAgents.setState({
    constellation: null,
    runs: [],
    run: null,
    swarm: null,
    ops: null,
    until: null,
    file: null,
    error: null,
  })
})

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  useLab.setState({ tab: 'Directions' })
})

describe('Lab → Council', () => {
  it('shows every client, the open calls and the Pipeline with all eight columns', async () => {
    useLab.setState({ tab: 'Council' })
    await act(async () => {
      render(<LabPage />)
      await Promise.resolve()
    })
    await screen.findByText('SERVING · 2 CALLS OPEN')
    expect(screen.getByText('CLAUDE CODE · MCP')).toBeTruthy()
    expect(screen.getByText('CURSOR · MCP')).toBeTruthy()
    await screen.findByText(RUN.header)
    for (const st of ['ARRIVE', 'RECALL', 'DECOMPOSE', 'SOLVE', 'VERIFY', 'COMPOSE', 'ANSWER', 'LEARN'])
      expect(screen.getByText(st)).toBeTruthy()
    expect(screen.getByText('not yet reached')).toBeTruthy()
    expect(screen.getByText('arithmetic: 12*7 != 82')).toBeTruthy()
    // the router window: a score, "too few" under 20 observations, the model the router picks
    expect(await screen.findByText('too few')).toBeTruthy()
    expect(screen.getByText('0.70')).toBeTruthy()
    expect(screen.getByText('46 obs.')).toBeTruthy()
  })

  it('writes the composed answer as text, without markdown marks', async () => {
    const md =
      '**1. Which store?**\n\nPositions differ:\n\n- **claude**: Keep SQLite. [claude · rec_1, rec_2]\n\n_disputed · kept by 2/3_'
    const run = { ...RUN, answer_md: md }
    vi.stubGlobal(
      'fetch',
      vi.fn((url: string) => {
        if (url.startsWith('/api/p6b/constellation')) return answer(CONST)
        if (url === '/api/p6b/council/runs') return answer({ runs: [] })
        if (url === '/api/p6b/router') return answer(ROUTER)
        return answer({}, 404)
      }),
    )
    useAgents.setState({ run })
    useLab.setState({ tab: 'Council' })
    await act(async () => {
      render(<LabPage />)
      await Promise.resolve()
    })
    const box = await screen.findByText('1. Which store?')
    const text = box.closest('[class*="answerText"]')?.textContent ?? ''
    expect(text).not.toContain('**')
    expect(text).not.toContain('rec_1')
    expect(text).toContain('CLAUDE · 2 SOURCES')
    expect(text).toContain('DISPUTED · KEPT BY 2/3')
  })

  it('draws no running light points with Motion Off (13 test 20)', async () => {
    useViz.setState({ motion: 'off' })
    useLab.setState({ tab: 'Council' })
    await act(async () => {
      render(<LabPage />)
      await Promise.resolve()
    })
    await screen.findByText('SERVING · 2 CALLS OPEN')
    expect(document.querySelector('animateMotion')).toBeNull()
    expect(document.querySelector('[data-dot]')).toBeNull()
    useViz.setState({ motion: 'full' })
  })

  it('asks for nothing before sign-in', async () => {
    useStartFlow.setState({ stage: 'signin' })
    useLab.setState({ tab: 'Council' })
    await act(async () => {
      render(<LabPage />)
      await Promise.resolve()
    })
    expect(paths).toEqual([])
  })
})

describe('Lab → Code', () => {
  it('shows the swarm with its lesson mark, a card opens its accesses, the ops poster follows', async () => {
    useLab.setState({ tab: 'Code' })
    await act(async () => {
      render(<LabPage />)
      await Promise.resolve()
    })
    await screen.findByText(SWARM.header)
    const b = screen.getByRole('button', { name: 'src/b.tsx: 1 accesses' })
    expect(b.textContent).toContain('◆')
    fireEvent.click(b)
    expect(await screen.findByText('Before: “I will rewrite b”')).toBeTruthy()
    expect(screen.getByText('TESTING')).toBeTruthy()
    expect(screen.getByText('$ cargo test')).toBeTruthy()
    // scrubbing back to the start leaves only the first file
    fireEvent.change(screen.getByRole('slider', { name: 'Scrub through the session' }), {
      target: { value: '200' },
    })
    expect(screen.queryByRole('button', { name: 'src/b.tsx: 1 accesses' })).toBeNull()
    expect(screen.getByRole('button', { name: 'src/a.ts: 1 accesses' })).toBeTruthy()
    // the legend names both kinds of lines; the metric names say what they mean
    expect(screen.getByText(/^imports · /)).toBeTruthy()
    expect(screen.getByText(/^one after the other · /)).toBeTruthy()
    expect(screen.getByText('mean wait from a message to the agent’s first reply')).toBeTruthy()
    expect(screen.queryByText(/≈/)).toBeNull()
  })
})

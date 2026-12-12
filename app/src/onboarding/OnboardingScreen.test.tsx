import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useStartFlow } from '../boot/flow'
import { json, routes, type Call } from '../boot/fixtures'
import { useHub } from '../hub/store'
import type { Source } from '../hub/model'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'
import { HEAD } from './model'
import { OnboardingScreen } from './OnboardingScreen'
import { resetOnboarding, useOnboarding } from './store'

// the canvas store asks for "reduce motion" when it loads; jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

function source(over: Partial<Source> = {}): Source {
  return {
    id: 'src_claude',
    kind: 'claude_code',
    label: 'Claude Code',
    group: 'ai_agents',
    path: '/Users/someone/.claude/projects',
    status: 'discovered',
    actions: ['bring-in', 'keep-out', 'later'],
    live_capable: true,
    watch: false,
    whose_words: 'mine',
    asks_whose: false,
    estimate: { label: '~12,400 entries · ~6 min' },
    records: 0,
    later_until: null,
    error_code: null,
    error: null,
    job: null,
    last_import_at: null,
    ...over,
  }
}

const sourcesOf = (list: Source[]): unknown => ({
  sources: list,
  record_live: { on: false, recording: false, paused_by: null },
  places: { known: true, invented: true },
})

type Table = Parameters<typeof routes>[0]

function serve(list: Source[], extra: Table = {}): { calls: Call[] } {
  const r = routes({
    'GET /api/sources': () => json(sourcesOf(list)),
    'GET /api/exports/services': () => json({ services: [] }),
    'GET /api/exports': () => json({ requests: [] }),
    ...extra,
  })
  vi.stubGlobal('fetch', r.fetch)
  return { calls: r.calls }
}

const puts = (calls: Call[], key: string): unknown[] =>
  calls
    .filter((c) => c.method === 'PUT' && c.path === `/api/settings/${key}`)
    .map((c) => JSON.parse(c.body ?? 'null') as unknown)

const next = (): void => {
  fireEvent.click(screen.getByRole('button', { name: 'Next' }))
}

beforeEach(() => {
  useStartFlow.setState({ stage: 'app', kind: 'first' })
  useHub.setState(useHub.getInitialState(), true)
  useStore.setState(useStore.getInitialState(), true)
  useNav.setState({ page: 'onboarding' })
  resetOnboarding()
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

const builtin = (offered: boolean, subscription = false): unknown => ({
  offer: offered
    ? { offered: 'yes', tier: 'medium', default: 'qwen-medium', choices: ['qwen-medium'] }
    : { offered: 'no', reason: 'Built-in AI needs Apple silicon. Use a subscription, Ollama or No AI.' },
  engine: 'builtin',
  mode: 'no_ai',
  model: null,
  choices: offered
    ? [
        {
          name: 'qwen-medium',
          display: 'Qwen Medium',
          version: '1',
          tier: 'medium',
          default: true,
          license: 'Apache-2.0',
          license_url: 'https://example.invalid/LICENSE',
          notice: '',
          size: '5.7 GB',
          size_bytes: 5_700_000_000,
          params_b: 9,
          host: 'huggingface.co',
          revision: 'abc',
          installed: false,
          partial_bytes: 0,
          measured: {},
        },
      ]
    : [],
  installed: [],
  quality: {},
  quality_lines: [],
  subscription_found: subscription,
  download: null,
  leave: { name: 'Model download', host: 'huggingface.co', last: null },
  runtime: { name: 'llama.cpp', version: 'v1.1.1', license: 'MIT', license_url: 'x', notice: 'n' },
})

describe('built-in AI in step 2 (spec 22 §1)', () => {
  it('is preselected and recommended without a subscription, with its one-line promise', async () => {
    serve([], { 'GET /api/builtin': () => json(builtin(true)) })
    render(<OnboardingScreen />)
    next()
    await waitFor(() => {
      expect(useOnboarding.getState().mode).toBe('builtin')
    })
    const radio = screen.getByRole('radio', { name: /Built-in AI \(offline\)/ })
    expect(radio.getAttribute('aria-checked')).toBe('true')
    // the word stands under the choice (the segment is too narrow for both)
    expect(radio.parentElement?.textContent).toContain('Recommended')
    expect(screen.getByText('Runs on this Mac. Nothing leaves it. One download of 5.7 GB.')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Download now' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Later' })).toBeTruthy()
  })

  it('is not preselected when a subscription was found', async () => {
    serve([], { 'GET /api/builtin': () => json(builtin(true, true)) })
    render(<OnboardingScreen />)
    next()
    await screen.findByRole('radio', { name: /Built-in AI/ })
    expect(useOnboarding.getState().mode).toBe('no_ai')
    expect(screen.getByRole('radio', { name: /Built-in AI/ }).parentElement?.textContent).not.toContain(
      'Recommended',
    )
  })

  it('"Download now" asks for the download of the default model', async () => {
    const { calls } = serve([], {
      'GET /api/builtin': () => json(builtin(true)),
      'POST /api/builtin/download': () => json({ job: 'job_1', model: 'qwen-medium' }),
    })
    render(<OnboardingScreen />)
    next()
    fireEvent.click(await screen.findByRole('button', { name: 'Download now' }))
    await waitFor(() => {
      expect(useOnboarding.getState().step).toBe(3)
    })
    const posted = calls.filter((c) => c.method === 'POST' && c.path === '/api/builtin/download')
    expect(posted.map((c) => JSON.parse(c.body ?? 'null') as unknown)).toEqual([{ model: 'qwen-medium' }])
  })

  it('"Later" keeps No AI with the built-in engine chosen, and fetches nothing', async () => {
    const { calls } = serve([], {
      'GET /api/builtin': () => json(builtin(true)),
      'PUT /api/settings/memory.local_engine': () => json({ value: 'builtin' }),
      'PUT /api/settings/memory.mode': () => json({ value: 'no_ai' }),
    })
    render(<OnboardingScreen />)
    next()
    fireEvent.click(await screen.findByRole('button', { name: 'Later' }))
    await waitFor(() => {
      expect(useOnboarding.getState().step).toBe(3)
    })
    expect(puts(calls, 'memory.local_engine')).toEqual([{ value: 'builtin' }])
    expect(puts(calls, 'memory.mode')).toEqual([{ value: 'no_ai' }])
    expect(calls.some((c) => c.path === '/api/builtin/download')).toBe(false)
  })

  it('an Intel Mac is not offered it and is told why', async () => {
    serve([], { 'GET /api/builtin': () => json(builtin(false)) })
    render(<OnboardingScreen />)
    next()
    expect(
      await screen.findByText('Built-in AI needs Apple silicon. Use a subscription, Ollama or No AI.'),
    ).toBeTruthy()
    expect(screen.queryByRole('radio', { name: /Built-in AI/ })).toBeNull()
  })
})

describe('the onboarding (08 §5.34)', () => {
  it('walks Sources → AI mode → Start with the head sentence on every step', async () => {
    serve([source()], { 'PUT /api/settings/memory.mode': () => json({ value: 'no_ai' }) })
    render(<OnboardingScreen />)
    const steps = screen.getByRole('list', { name: 'Steps' })
    expect(
      within(steps)
        .getAllByRole('listitem')
        .map((li) => li.textContent),
    ).toEqual(['1Sources', '2AI mode', '3Start'])
    const current = (): string | null =>
      within(steps)
        .getAllByRole('listitem')
        .find((li) => li.getAttribute('aria-current') === 'step')?.textContent ?? null
    expect(current()).toBe('1Sources')
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe(HEAD)
    expect(screen.queryByRole('button', { name: 'Back' })).toBeNull()
    await screen.findByText('~12,400 entries · ~6 min')
    next()
    expect(current()).toBe('2AI mode')
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe(HEAD)
    expect(screen.getByRole('radio', { name: 'No AI' }).getAttribute('aria-checked')).toBe('true')
    fireEvent.click(screen.getByRole('button', { name: 'Back' }))
    expect(current()).toBe('1Sources')
    next()
    next()
    await waitFor(() => {
      expect(current()).toBe('3Start')
    })
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe(HEAD)
    expect(screen.getByRole('button', { name: 'Start' })).toBeTruthy()
    expect(screen.getByRole('heading', { level: 2 })).toBe(document.activeElement)
  })

  it('shows the compact hub and brings a source in through the hub store', async () => {
    const { calls } = serve([source()], {
      'POST /api/sources/src_claude/bring-in': () => json({ source: source({ status: 'queued' }) }),
    })
    render(<OnboardingScreen />)
    expect(await screen.findByText('Claude Code')).toBeTruthy()
    expect(screen.getByText('~/.claude/projects')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Keep it out: Claude Code' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Later: Claude Code' })).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Bring it in: Claude Code' }))
    await waitFor(() => {
      expect(calls.some((c) => c.method === 'POST' && c.path === '/api/sources/src_claude/bring-in')).toBe(
        true,
      )
    })
  })

  it('on a new record it looks for sources at once (nothing was scanned yet, D-100)', async () => {
    const { calls } = serve([], {
      'POST /api/sources/scan': () => json(sourcesOf([source()])),
    })
    render(<OnboardingScreen />)
    expect(await screen.findByText('Claude Code')).toBeTruthy()
    expect(calls.some((c) => c.method === 'POST' && c.path === '/api/sources/scan')).toBe(true)
  })

  it('says it is looking until the first scan has answered, then what it found (agent S)', async () => {
    let answer: (v: Response | PromiseLike<Response>) => void = () => undefined
    serve([], {
      'POST /api/sources/scan': () =>
        new Promise<Response>((r) => {
          answer = r
        }),
    })
    render(<OnboardingScreen />)
    expect(await screen.findByText('Looking for sources on this Mac…')).toBeTruthy()
    expect(screen.queryByText(/No sources found/)).toBeNull()
    answer(json(sourcesOf([source()])))
    expect(await screen.findByText('Claude Code')).toBeTruthy()
  })

  it('with nothing found it says so and Next still goes on', async () => {
    serve([])
    render(<OnboardingScreen />)
    expect(
      await screen.findByText('No sources found. You can bring things in later from Files → Sources.'),
    ).toBeTruthy()
    next()
    expect(useOnboarding.getState().step).toBe(2)
  })

  it('shows "Use my AI subscription" as Later: it cannot be picked (critic 7A finding 3)', () => {
    serve([])
    render(<OnboardingScreen />)
    next()
    const later = screen.getByRole('radio', { name: 'Use my AI subscription' })
    expect((later as HTMLButtonElement).disabled).toBe(true)
    fireEvent.click(later)
    expect(useOnboarding.getState().mode).not.toBe('api')
    expect(screen.getByText('Later')).toBeTruthy()
  })

  it.each([['No AI', 'no_ai']])('saves "%s" as memory.mode %s', async (label, value) => {
    const { calls } = serve([], { 'PUT /api/settings/memory.mode': () => json({ value }) })
    render(<OnboardingScreen />)
    next()
    fireEvent.click(screen.getByRole('radio', { name: label }))
    next()
    await waitFor(() => {
      expect(useOnboarding.getState().step).toBe(3)
    })
    expect(puts(calls, 'memory.mode')).toEqual([{ value }])
  })

  it('arrow keys move the AI choice', () => {
    serve([])
    render(<OnboardingScreen />)
    next()
    // the "later" choice is passed over: with only No AI (no built-in offered here) the arrow stays on it
    fireEvent.keyDown(screen.getByRole('radio', { name: 'No AI' }), { key: 'ArrowRight' })
    expect(useOnboarding.getState().mode).toBe('no_ai')
    expect(document.activeElement).toBe(screen.getByRole('radio', { name: 'No AI' }))
  })

  it('a service without the route (404) goes on without an error', async () => {
    const { calls } = serve([])
    render(<OnboardingScreen />)
    next()
    next()
    await waitFor(() => {
      expect(useOnboarding.getState().step).toBe(3)
    })
    expect(puts(calls, 'memory.mode')).toEqual([{ value: 'no_ai' }])
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('any other error shows inline and stays on the step', async () => {
    serve([], {
      'PUT /api/settings/memory.mode': () =>
        json({ error: { code: 'INVALID_ARGUMENT', message: 'unknown mode' } }, 400),
    })
    render(<OnboardingScreen />)
    next()
    next()
    const alert = await screen.findByRole('alert')
    expect(alert.textContent).toBe('The AI mode could not be saved. unknown mode')
    expect(useOnboarding.getState().step).toBe(2)
  })

  it('Start saves the time, closes, switches to the Brain and the canvas says files are loading', async () => {
    const queued = source({ status: 'queued', actions: ['cancel'] })
    const { calls } = serve([queued], {
      'PUT /api/settings/onboarding.completed_at': (b) => json(b),
    })
    render(<OnboardingScreen />)
    await screen.findByText('WAITING')
    next()
    next()
    await screen.findByRole('button', { name: 'Start' })
    expect(screen.getByText('Claude Code')).toBeTruthy()
    expect(screen.getAllByText('No AI').length).toBeGreaterThan(0)
    const before = Date.now()
    fireEvent.click(screen.getByRole('button', { name: 'Start' }))
    await waitFor(() => {
      expect(useNav.getState().page).toBe('brain')
    })
    const [body] = puts(calls, 'onboarding.completed_at') as [{ value: number }]
    expect(body.value).toBeGreaterThanOrEqual(before)
    expect(useOnboarding.getState().living).toBe(true)
    // the service reports no import job any more: the line ends
    act(() => {
      useStore.setState({ status: { jobs: [] } as never })
    })
    expect(useOnboarding.getState().living).toBe(false)
  })

  it('Start goes on when the service does not know the key (404)', async () => {
    serve([])
    render(<OnboardingScreen />)
    useOnboarding.setState({ step: 3 })
    fireEvent.click(await screen.findByRole('button', { name: 'Start' }))
    await waitFor(() => {
      expect(useNav.getState().page).toBe('brain')
    })
    expect(useOnboarding.getState().living).toBe(false)
  })

  it('shows nothing and asks for nothing before the record is open', () => {
    const { calls } = serve([source()])
    useStartFlow.setState({ stage: 'signin' })
    render(<OnboardingScreen />)
    expect(screen.queryByText(HEAD)).toBeNull()
    expect(calls).toEqual([])
  })
})

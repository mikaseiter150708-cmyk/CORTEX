import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

import { Banners } from './Banner'
import { useAi } from './store'
import { YourAI } from './YourAI'

const json = (body: unknown, status = 200): Response =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })

const ANSWER = {
  answer:
    'You first wrote about it on 1 March 2026 [1].\n- [1] 2026-03-01 · You: "merge queue first"\n- [2] 2026-03-08 · You: "again"',
  mode: 'extractive',
  found: true,
  citations: [
    {
      n: 1,
      type: 'record',
      id: 'rec_01AAAAAAAAAAAAAAAAAAAA8812',
      quote: 'merge queue first',
      record_ids: ['rec_01AAAAAAAAAAAAAAAAAAAA8812'],
      date: '2026-03-01',
      claimed: true,
      speaker: 'user',
    },
    {
      n: 2,
      type: 'record',
      id: 'rec_01AAAAAAAAAAAAAAAAAAAA9001',
      quote: 'again',
      record_ids: ['rec_01AAAAAAAAAAAAAAAAAAAA9001'],
      date: '2026-03-08',
      claimed: false,
      speaker: 'user',
    },
  ],
  model: null,
  recall_id: 'rcl_01AAAAAAAAAAAAAAAAAAAAAAAA',
  latency_ms: 140,
  degraded: [],
}

let calls: { url: string; body: unknown }[] = []

function service(url: string, init?: RequestInit): Promise<Response> {
  const body: unknown = init?.body === undefined ? null : JSON.parse(init.body as string)
  calls.push({ url, body })
  if (url.startsWith('/api/search/nums')) return Promise.resolve(new Response(new Uint32Array([3, 4]).buffer))
  if (url === '/api/ask') return Promise.resolve(json(ANSWER))
  if (url === '/api/viz/nums') return Promise.resolve(json({ nums: { rec_01AAAAAAAAAAAAAAAAAAAA8812: 3 } }))
  if (url.startsWith('/api/recall-log/')) return Promise.resolve(json({ ok: true }))
  if (url === '/api/add') return Promise.resolve(json({ new: 1 }))
  if (url.startsWith('/api/tools/edit_entry'))
    return Promise.resolve(
      json({ status: 'amended', undo: 'act_9', banner: 'Your AI corrected the entry to 400' }),
    )
  if (url.startsWith('/api/tools/undo')) return Promise.resolve(json({ undone: 'act_9' }))
  return Promise.resolve(json({ error: { code: 'NOT_FOUND', message: 'no route' } }, 404))
}

const settle = async (): Promise<void> => {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 20))
  })
}

beforeEach(() => {
  calls = []
  vi.stubGlobal('fetch', vi.fn(service))
  useAi.getState().reset()
  useAi.getState().setOpen(true)
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

describe('Your AI (08 §5.9)', () => {
  it('starts with three suggestions and the promise of undo', () => {
    render(<YourAI />)
    expect(screen.getByRole('complementary', { name: 'Your AI' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'What is my rhythm?' })).toBeTruthy()
    expect(
      screen.getByText('Answers come from your record. Every change to this window can be undone.'),
    ).toBeTruthy()
    expect(screen.getByRole('switch', { name: /world knowledge/ }).getAttribute('aria-checked')).toBe('false')
  })

  it('asks the record and shows the answer with its sources', async () => {
    render(<YourAI />)
    await act(async () => {
      await useAi.getState().send('When did I first raise the merge queue?')
    })
    await settle()
    const ask = calls.find((c) => c.url === '/api/ask')
    expect(ask?.body).toMatchObject({
      question: 'When did I first raise the merge queue?',
      client: 'app',
      world_knowledge: false,
    })
    const log = screen.getByRole('log', { name: 'Chat with your AI' })
    expect(within(log).getByText('When did I first raise the merge queue?')).toBeTruthy()
    // the words come one after another; SOURCES only when the sentence that cites them is complete
    // (critic round 3)
    expect(within(log).queryByRole('button', { name: /Sources · 2/ })).toBeNull()
    await waitFor(() => {
      expect(within(log).getAllByRole('button', { name: /^Source 1: rec·8812/ }).length).toBeGreaterThan(0)
      expect(within(log).getByRole('button', { name: /Sources · 2/ })).toBeTruthy()
    })
    // the ids of the cited records go to the canvas as record numbers
    expect(calls.some((c) => c.url === '/api/viz/nums')).toBe(true)
    // Helpful writes the recall log's feedback
    fireEvent.click(within(log).getByRole('button', { name: 'Helpful' }))
    await settle()
    expect(calls.find((c) => c.url.includes('/feedback'))?.body).toEqual({ helpful: true })
  })

  it('says why it could not answer, in the words of the spec', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn((url: string) =>
        url === '/api/ask'
          ? Promise.resolve(json({ error: { code: 'BUDGET_EXCEEDED', message: 'x' } }, 409))
          : service(url),
      ),
    )
    render(<YourAI />)
    await act(async () => {
      await useAi.getState().send('What is my rhythm?')
    })
    expect(screen.getByText('Your AI could not answer. The budget for this month is used up.')).toBeTruthy()
    // a used-up budget is not tried again, the field is off, and no button leads to a page that is
    // not there yet (critic round 2)
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Change budget' })).toBeNull()
    const field = screen.getByRole('textbox', { name: /Ask your record/ })
    expect((field as HTMLTextAreaElement).disabled).toBe(true)
    expect(field.closest('[data-disabled]')).not.toBeNull()
  })

  it('offers Try again for an error that may pass', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn((url: string) =>
        url === '/api/ask'
          ? Promise.resolve(json({ error: { code: 'CORTEX_UNAVAILABLE', message: 'x' } }, 503))
          : service(url),
      ),
    )
    render(<YourAI />)
    await act(async () => {
      await useAi.getState().send('What is my rhythm?')
    })
    expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy()
  })

  it('keeps the mark after a chip on its line, and lists the sources in their numbers with a seal', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn((url: string, init?: RequestInit) =>
        url === '/api/ask'
          ? Promise.resolve(json({ ...ANSWER, answer: 'First mention [2], then [1].' }))
          : service(url, init),
      ),
    )
    render(<YourAI />)
    await act(async () => {
      await useAi.getState().send('When did I first raise the merge queue?')
    })
    await settle()
    const log = screen.getByRole('log', { name: 'Chat with your AI' })
    // the "." after the last chip travels with it (critic round 2: a lone "." on its own line)
    await act(async () => {
      await new Promise((r) => setTimeout(r, 300))
    })
    const inAnswer = [...log.querySelectorAll('[data-chip]')].find((c) =>
      /^msg_\d+-1$/.test(c.getAttribute('data-chip') ?? ''),
    )
    expect(inAnswer?.parentElement?.textContent).toBe('1.')
    // SOURCES in their numbers' order, the seal instead of the mono word "claimed"
    const rows = within(log).getAllByRole('listitem')
    expect(rows.map((r) => r.querySelector('button')?.textContent)).toEqual(['1', '2'])
    expect(within(log).queryByText(/claimed$/)).toBeNull()
    expect(within(log).getByRole('img', { name: /Unverified date · claimed 1 Mar 2026/ })).toBeTruthy()
    expect(within(log).getByRole('img', { name: /Verified · sealed 8 Mar 2026/ })).toBeTruthy()
  })

  it('has Copy, Save as note and thumbs on an answer; Save writes the answer as the AI note', async () => {
    render(<YourAI />)
    await act(async () => {
      await useAi.getState().send('When did I first raise the merge queue?')
    })
    await settle()
    const log = screen.getByRole('log', { name: 'Chat with your AI' })
    expect(within(log).getByRole('button', { name: 'Copy' })).toBeTruthy()
    expect(within(log).getByRole('button', { name: 'Helpful' }).querySelector('svg')).not.toBeNull()
    fireEvent.click(within(log).getByRole('button', { name: 'Save as note' }))
    await settle()
    const add = calls.find((c) => c.url === '/api/add')
    expect(add?.body).toMatchObject({ kind: 'answer', as_machine: true, client: 'Your AI' })
    expect((add?.body as { text: string }).text).toContain('Sources:')
  })

  it('runs a record command with a banner, and undoes it', async () => {
    const { useStore } = await import('../lib/store')
    useStore.setState({ selectedId: 'rec_01AAAAAAAAAAAAAAAAAAAA8812' })
    render(
      <>
        <YourAI />
        <Banners />
      </>,
    )
    await act(async () => {
      await useAi.getState().send('This is wrong, it should say 400, not 4,000')
    })
    expect(calls.find((c) => c.url.startsWith('/api/tools/edit_entry'))?.body).toMatchObject({
      id: 'rec_01AAAAAAAAAAAAAAAAAAAA8812',
      text: '400',
    })
    const banner = screen.getByRole('status')
    expect(within(banner).getByText('YOUR AI')).toBeTruthy()
    expect(within(banner).getByText('Your AI corrected the entry to 400')).toBeTruthy()
    await act(async () => {
      fireEvent.click(within(banner).getByRole('button', { name: /Undo/ }))
      await new Promise((r) => setTimeout(r, 10))
    })
    expect(calls.find((c) => c.url.startsWith('/api/tools/undo'))?.body).toEqual({ action: 'act_9' })
    expect(within(screen.getByRole('status')).getByText('Undone.')).toBeTruthy()
    // the Actions tab lists it, struck through
    fireEvent.click(screen.getByRole('tab', { name: 'Actions' }))
    const list = screen.getByRole('list', { name: 'Actions of your AI' })
    expect(within(list).getByText('Your AI corrected the entry to 400')).toBeTruthy()
    expect(within(list).queryByRole('button', { name: 'Undo' })).toBeNull()
    useStore.setState({ selectedId: null })
  })

  it('asks for the entry first when nothing is open', async () => {
    render(<YourAI />)
    await act(async () => {
      await useAi.getState().send('This is wrong, it should say 400')
    })
    expect(screen.getByText(/Open the entry first/)).toBeTruthy()
  })
})

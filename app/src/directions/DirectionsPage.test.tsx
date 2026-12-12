import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { DirectionsPage } from './DirectionsPage'
import { START, useDirections } from './store'

const T = new Date(2026, 9, 12, 12).getTime()

const SEAT = {
  id: 'dir_seat',
  statement: 'What if pricing were per seat?',
  kind: 'hypothesis',
  status: 'held',
  author: 'human',
  space: null,
  project: { id: 'prj_u', name: 'Unifolio', color: null },
  first_seq: 12,
  sealed_at: T,
  first_claimed_at: T,
  verified: true,
  last_seen: T,
  by_person: false,
  unconfirmed: false,
  sources: 2,
  first_record_id: 'rec_1',
  outcome_seq: 40,
  confidence: 0.9,
  attempts: 3,
  lifeline: [
    { at: T, what: 'raised', seq: 12, object_id: 'rec_1', note: null },
    { at: T + 1, what: 'dead_end', seq: 20, object_id: 'dead_1', note: 'Support cost too much.' },
    { at: T + 2, what: 'tested', seq: 30, object_id: 'out_1', note: null },
    { at: T + 3, what: 'held', seq: 40, object_id: 'out_2', note: 'All three stayed.' },
  ],
}
const LETTER = {
  ...SEAT,
  id: 'dir_letter',
  statement: 'Publish the reading notes as a weekly letter.',
  kind: 'idea',
  status: 'open',
  project: null,
  verified: false,
  unconfirmed: true,
  outcome_seq: null,
  attempts: 0,
  lifeline: [{ at: T, what: 'raised', seq: 13, object_id: 'rec_2', note: null }],
}
const SURVEY = {
  id: 'dead_survey',
  statement: 'Survey for the thesis',
  reason: 'It won’t get enough answers.',
  kind: 'abandoned_plan',
  direction: null,
  space: null,
  project: null,
  first_seq: 22,
  sealed_at: T,
  claimed_at: new Date(2026, 4, 9, 12).getTime(),
  verified: false,
  by_person: false,
  sources: 2,
  confidence: 0.9,
  unconfirmed: false,
}
const PAGE = {
  counts: { open: 1, tested: 0, held: 1, failed: 0, dropped: 0, all: 2, dead_ends: 1 },
  directions: [LETTER, SEAT],
  dead_ends: [SURVEY],
  projects: [{ id: 'prj_u', name: 'Unifolio' }],
  limit: 200,
}
const NONE = {
  counts: { open: 0, tested: 0, held: 0, failed: 0, dropped: 0, all: 0, dead_ends: 0 },
  directions: [],
  dead_ends: [],
  projects: [],
  limit: 200,
}
const DETAIL = {
  direction: SEAT,
  evidence: [
    {
      record_id: 'rec_1',
      short: 'rec_7',
      speaker: 'user',
      author: 'human',
      created_at: T,
      claimed_at: null,
      verified: true,
      seq: 12,
      withheld: false,
      conversation: 'Pricing call prep',
      quote_start: 0,
      quote_end: 30,
      quote: 'What if pricing were per seat?',
      whole: false,
    },
  ],
  outcomes: [
    {
      id: 'out_2',
      status: 'held',
      result: 'confirmed',
      note: 'All three stayed.',
      seq: 40,
      at: T + 3,
      detected_by: 'user',
      evidence: [],
      confidence: 1,
    },
  ],
  dead_ends: [],
}

const answer = (body: unknown, status = 200): Promise<Response> =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
  )

type Call = { method: string; path: string; body: unknown }
let calls: Call[] = []
let route: (c: Call) => Promise<Response> = () => answer(PAGE)

beforeEach(() => {
  calls = []
  route = (c) => (c.path.startsWith('/api/directions/dir_seat') ? answer(DETAIL) : answer(PAGE))
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string, init?: RequestInit) => {
      const c: Call = {
        method: init?.method ?? 'GET',
        path: url,
        body: typeof init?.body === 'string' ? (JSON.parse(init.body) as unknown) : null,
      }
      calls.push(c)
      return route(c)
    }),
  )
  window.location.hash = ''
  useDirections.setState({
    filter: START,
    data: null,
    loading: true,
    error: null,
    openId: null,
    detail: null,
    detailError: null,
  })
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

describe('Lab → Directions', () => {
  it('shows directions and dead ends in two columns with their counts', async () => {
    render(<DirectionsPage />)
    expect(screen.getByText('Loading…')).toBeTruthy()
    await settle()
    expect(calls[0]?.path).toBe('/api/directions?status=open&kind=all&project=all&q=')
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Directions')
    const left = screen.getByRole('region', { name: 'Directions' })
    expect(within(left).getByRole('heading', { level: 2 }).textContent).toBe('Directions · 1')
    const cards = within(left).getAllByRole('listitem')
    expect(cards).toHaveLength(2)
    expect(cards[0]?.textContent).toContain('Publish the reading notes as a weekly letter.')
    expect(cards[0]?.textContent).toContain('idea · first 12 Oct 2026')
    expect(cards[0]?.textContent).toContain('Unconfirmed')
    expect(cards[0]?.textContent).toContain('no attempt yet · open')
    expect(cards[1]?.textContent).toContain('hypothesis · first 12 Oct 2026')
    expect(cards[1]?.textContent).toContain('3 attempts · held')
    expect(
      within(cards[1] as HTMLElement).getByRole('img', { name: /^Lifeline: Idea · 12 Oct 2026; Dead end/ }),
    ).toBeTruthy()
    expect(within(cards[1] as HTMLElement).getByRole('button', { name: 'Record outcome' })).toBeTruthy()
    const right = screen.getByRole('region', { name: 'Dead ends' })
    expect(within(right).getByRole('heading', { level: 2 }).textContent).toBe('Dead ends · 1')
    expect(within(right).getByRole('listitem').textContent).toBe(
      'Survey for the thesisReason: It won’t get enough answers.9 May 2026 · 2 sources',
    )
    const tabs = within(screen.getByRole('tablist', { name: 'Status' })).getAllByRole('tab')
    expect(tabs.map((t) => t.textContent)).toEqual([
      'Open1',
      'Due0',
      'Tested0',
      'Held1',
      'Failed0',
      'Dropped0',
      'All2',
    ])
  })

  it('asks again when the status changes, and has a sentence for each empty column', async () => {
    route = (c) => (c.path.includes('status=held') ? answer(NONE) : answer(PAGE))
    render(<DirectionsPage />)
    await settle()
    fireEvent.click(screen.getByRole('tab', { name: /^Held/ }))
    await settle()
    expect(calls.at(-1)?.path).toBe('/api/directions?status=held&kind=all&project=all&q=')
    expect(screen.getByText('No held directions yet. They appear when you record an outcome.')).toBeTruthy()
    expect(
      screen.getByText('No dead ends yet. Failed attempts are kept here with their reason.'),
    ).toBeTruthy()
    route = () => answer(NONE)
    fireEvent.click(screen.getByRole('tab', { name: /^Open/ }))
    await settle()
    expect(
      screen.getByText('No open ideas found yet. Ideas appear when you write ‘what if’ or ‘we should’.'),
    ).toBeTruthy()
  })

  it('shows the reason and Retry when the page cannot be read', async () => {
    route = () => answer({ error: { code: 'CORTEX_LOCKED', message: 'cortex is locked' } }, 423)
    render(<DirectionsPage />)
    await settle()
    expect(screen.getByRole('alert').textContent).toBe(
      'Could not load. cortex is locked. Sign in to go on.Retry',
    )
    route = () => answer(PAGE)
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }))
    await settle()
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.getAllByRole('listitem')).toHaveLength(3)
  })

  it('opens a card to the original words and what became of the idea', async () => {
    render(<DirectionsPage />)
    await settle()
    fireEvent.click(screen.getByRole('button', { name: /What if pricing were per seat\?/ }))
    await settle()
    expect(calls.at(-1)?.path).toBe('/api/directions/dir_seat')
    const card = document.querySelector<HTMLElement>('[data-direction="dir_seat"]')
    expect(card?.querySelector('blockquote')?.textContent).toBe('What if pricing were per seat?')
    expect(card?.querySelector('figcaption')?.textContent).toBe(
      'Sealed live, the time is provenYou · 12 Oct 2026 · Pricing call prep#12',
    )
    expect(card?.textContent).toContain('held12 Oct 2026 · you#40All three stayed.')
  })

  it('records an outcome with result, text and evidence', async () => {
    route = (c) => (c.method === 'POST' ? answer({ ...DETAIL, outcome_seq: 41 }) : answer(PAGE))
    render(<DirectionsPage />)
    await settle()
    const card = document.querySelector<HTMLElement>('[data-direction="dir_letter"]') as HTMLElement
    fireEvent.click(within(card).getByRole('button', { name: 'Record outcome' }))
    const dialog = screen.getByRole('dialog', { name: 'Record outcome' })
    expect(dialog.textContent).toContain('This adds a new dated entry. The idea itself stays unchanged.')
    expect(
      within(dialog)
        .getAllByRole('radio')
        .map((r) => r.textContent),
    ).toEqual(['Held', 'Failed', 'Tested', 'Dropped'])
    fireEvent.click(within(dialog).getByRole('radio', { name: 'Dropped' }))
    fireEvent.change(within(dialog).getByLabelText('What happened'), { target: { value: 'Nobody read it.' } })
    const evidence = within(dialog).getByLabelText('Evidence')
    fireEvent.change(evidence, { target: { value: 'note_1' } })
    expect(within(dialog).getByRole('alert').textContent).toContain('“note_1” is not an entry id.')
    expect(within(dialog).getByRole<HTMLButtonElement>('button', { name: 'Record outcome' }).disabled).toBe(
      true,
    )
    fireEvent.change(evidence, { target: { value: 'rec_9' } })
    fireEvent.click(within(dialog).getByRole('button', { name: 'Record outcome' }))
    await settle()
    expect(calls.find((c) => c.method === 'POST')).toEqual({
      method: 'POST',
      path: '/api/directions/dir_letter/outcome',
      body: { result: 'dropped', text: 'Nobody read it.', evidence: ['rec_9'] },
    })
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('adds a direction, and removes what is no idea after a question', async () => {
    route = (c) => (c.method === 'GET' ? answer(PAGE) : answer({ removed: 'dir_letter' }))
    render(<DirectionsPage />)
    await settle()
    fireEvent.click(screen.getByRole('button', { name: 'Add a direction' }))
    const add = screen.getByRole('dialog', { name: 'Add a direction' })
    expect(within(add).getByRole<HTMLButtonElement>('button', { name: 'Add direction' }).disabled).toBe(true)
    fireEvent.change(within(add).getByLabelText('Your idea'), {
      target: { value: 'What if the brief is read aloud?' },
    })
    fireEvent.click(within(add).getByRole('radio', { name: 'Hypothesis' }))
    fireEvent.click(within(add).getByRole('button', { name: 'Add direction' }))
    await settle()
    expect(calls.find((c) => c.method === 'POST')).toEqual({
      method: 'POST',
      path: '/api/directions',
      body: { statement: 'What if the brief is read aloud?', kind: 'hypothesis' },
    })
    const card = document.querySelector<HTMLElement>('[data-direction="dir_letter"]') as HTMLElement
    fireEvent.click(within(card).getByRole('button', { name: 'Not an idea' }))
    const ask = screen.getByRole('dialog', { name: 'Not an idea?' })
    expect(ask.textContent).toContain('The entries it came from stay in your record.')
    fireEvent.click(within(ask).getByRole('button', { name: 'Remove' }))
    await settle()
    expect(calls.find((c) => c.method === 'DELETE')?.path).toBe('/api/directions/dir_letter')
  })

  it('edits the words of a direction and reopens one with an outcome', async () => {
    route = (c) => (c.method === 'PATCH' ? answer(DETAIL) : answer(PAGE))
    render(<DirectionsPage />)
    await settle()
    const letter = document.querySelector<HTMLElement>('[data-direction="dir_letter"]') as HTMLElement
    expect(within(letter).queryByRole('button', { name: 'Reopen' })).toBeNull()
    fireEvent.click(within(letter).getByRole('button', { name: 'Edit' }))
    const edit = screen.getByRole('dialog', { name: 'Edit direction' })
    expect(edit.textContent).toContain('The entry where it first appeared stays sealed as it was.')
    expect(within(edit).getByRole<HTMLButtonElement>('button', { name: 'Save' }).disabled).toBe(true)
    fireEvent.change(within(edit).getByLabelText('Statement'), {
      target: { value: 'Publish the reading notes as a monthly letter.' },
    })
    fireEvent.click(within(edit).getByRole('button', { name: 'Save' }))
    await settle()
    expect(calls.find((c) => c.method === 'PATCH')).toEqual({
      method: 'PATCH',
      path: '/api/directions/dir_letter',
      body: { statement: 'Publish the reading notes as a monthly letter.' },
    })
    expect(screen.queryByRole('dialog')).toBeNull()
    const seat = document.querySelector<HTMLElement>('[data-direction="dir_seat"]') as HTMLElement
    fireEvent.click(within(seat).getByRole('button', { name: 'Reopen' }))
    await settle()
    expect(calls.filter((c) => c.method === 'PATCH')[1]).toEqual({
      method: 'PATCH',
      path: '/api/directions/dir_seat',
      body: { status: 'open' },
    })
  })
})

// spec 24: a hypothesis with a check date
const BETA = {
  ...SEAT,
  id: 'dir_beta',
  statement: 'The beta ships to ten outside users',
  status: 'open',
  outcome_seq: null,
  attempts: 0,
  lifeline: [{ at: T, what: 'raised', seq: 50, object_id: 'rec_9', note: null }],
  prediction: {
    commit_seq: 50,
    check_by: '2026-10-20',
    criterion: 'Ten people outside the team run it',
    probability: 0.7,
    committed_at: new Date(2026, 9, 10, 12).getTime(),
    amended: false,
    result: 'open',
  },
}
const DUE = {
  ...PAGE,
  counts: { ...PAGE.counts, due: 1 },
  directions: [BETA],
  dead_ends: [],
  today: '2026-10-15',
  predictions: { checked: 12, held: 7, failed: 3, void: 2, open: 9, total: 21 },
}

describe('check dates (spec 24)', () => {
  it('shows Due with the count and its base, the check line and the arc', async () => {
    route = (c) => (c.path.includes('status=due') ? answer(DUE) : answer(PAGE))
    window.location.hash = 'status=due'
    render(<DirectionsPage />)
    await settle()
    expect(calls[0]?.path).toBe('/api/directions?status=due&kind=all&project=all&q=')
    const left = screen.getByRole('region', { name: 'Directions' })
    // the count is never shown without its base
    const tally = left.querySelector('[data-tally]')
    expect(tally?.textContent).toBe('12 checked · 7 held · 3 failed · 2 void · 9 open')
    const card = within(left).getByRole('listitem')
    expect(card.textContent).toContain(
      'Check by 20 Oct 2026 · Holds if Ten people outside the team run it · 70%',
    )
    // the arc: 5 of 10 days from the commitment to the check date have gone by
    expect(within(card).getByRole('img', { name: 'Check by 20 Oct 2026, in 5 days' })).toBeTruthy()
    const tabs = within(screen.getByRole('tablist', { name: 'Status' })).getAllByRole('tab')
    expect(tabs[1]?.textContent).toBe('Due1')
    expect(tabs[1]?.getAttribute('aria-selected')).toBe('true')
  })

  it('shows no count where the service gave none (a caller that is not the person)', async () => {
    const withoutCount: Record<string, unknown> = { ...DUE }
    delete withoutCount['predictions']
    route = () => answer(withoutCount)
    window.location.hash = 'status=due'
    render(<DirectionsPage />)
    await settle()
    expect(screen.getByRole('region', { name: 'Directions' }).querySelector('[data-tally]')).toBeNull()
  })

  it('seals a hypothesis with Holds if, Check by and Probability from Add a direction', async () => {
    render(<DirectionsPage />)
    await settle()
    fireEvent.click(screen.getByRole('button', { name: 'Add a direction' }))
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).queryByLabelText('Holds if')).toBeNull()
    fireEvent.change(within(dialog).getByLabelText('Your idea'), {
      target: { value: 'The beta ships to ten outside users' },
    })
    fireEvent.click(within(dialog).getByRole('radio', { name: 'Hypothesis' }))
    // the field is written and read in the house format, not the system's date format (critic p5)
    const by = within(dialog).getByLabelText<HTMLInputElement>('Check by')
    expect(by.type).toBe('text')
    expect(by.placeholder).toBe('31 Mar 2027')
    fireEvent.change(by, { target: { value: '30.06.2027' } })
    fireEvent.blur(by)
    expect(by.value).toBe('30 Jun 2027')
    // a check date alone is not enough
    const seal = within(dialog).getByRole('button', { name: 'Seal prediction' })
    expect((seal as HTMLButtonElement).disabled).toBe(true)
    fireEvent.change(within(dialog).getByLabelText('Holds if'), {
      target: { value: 'Ten people outside the team run it' },
    })
    fireEvent.change(within(dialog).getByLabelText('Probability'), { target: { value: '120' } })
    expect((seal as HTMLButtonElement).disabled).toBe(true)
    fireEvent.change(within(dialog).getByLabelText('Probability'), { target: { value: '70%' } })
    expect((seal as HTMLButtonElement).disabled).toBe(false)
    fireEvent.click(seal)
    await settle()
    const post = calls.find((c) => c.method === 'POST')
    expect(post?.path).toBe('/api/directions')
    expect(post?.body).toEqual({
      statement: 'The beta ships to ten outside users',
      kind: 'hypothesis',
      holds_if: 'Ten people outside the team run it',
      check_by: '2027-06-30',
      probability: 70,
    })
  })
  it('marks an open prediction past its check date and draws its whole lifeline', async () => {
    const late = structuredClone(DUE)
    const d = late.directions[0]
    if (d?.prediction != null) d.prediction.check_by = '2026-10-13'
    route = () => answer(late)
    window.location.hash = 'status=due'
    render(<DirectionsPage />)
    await settle()
    const card = within(screen.getByRole('region', { name: 'Directions' })).getByRole('listitem')
    expect(card.hasAttribute('data-overdue')).toBe(true)
    expect(card.textContent).toContain('2 days overdue')
    // the dotted track runs to the end of the 200 px line even with a single point
    const track = card.querySelector('svg[aria-label^="Lifeline"] [data-track]')
    expect(track?.getAttribute('d')).toMatch(/H196$/)
  })
})

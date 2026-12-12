import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { parseCommand } from '../ai/talk'
import { menuPlace } from './CarryMenu'
import { CarrySheet } from './CarrySheet'
import { join, linesOf, linesWithoutRef, piecesOf, targetHasMcp, targetOf } from './model'
import { useCarry } from './store'

const json = (body: unknown, status = 200): Response =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })

const BLOCK = [
  '<cortex_memory source="carry_over" conversation="conv_01JFA2AAAAAAAAAAAAAAAAAAAA" project="tide" generated="2026-12-04T10:00:00+01:00" recall_id="rcl_01JFA2AAAAAAAAAAAAAAAAAAAA" as_of="2026-12-04">',
  'not yet processed – the last part is quoted, not summarised',
  'FROM:',
  '- ChatGPT · "Tide table" · last message 2026-12-04T09:58:00+01:00 [C:AAAAAA]',
  "LAST WORDS (verbatim, the person's own messages):",
  '- first · 2026-12-04T09:00:00+01:00 “Make the tide table read the harbour gauge.” [src: rec_AAAAA1]',
  '- 2026-12-04T09:58:00+01:00 “Now the colours.” [src: rec_AAAAA2]',
  'OPEN (not settled yet):',
  '- [idea] A brighter sky in every shot. (since 2026-12-01) [O:AAAAA3]',
  'DECISIONS (do not reopen unless asked):',
  '- 2026-12-01 Renderer: Cycles for the final render. [D:AAAAA4]',
  '</cortex_memory>',
].join('\n')

const SUGGESTIONS = {
  conversations: [
    {
      id: 'conv_01JFA2AAAAAAAAAAAAAAAAAAAA',
      title: 'Tide table',
      source: 'ChatGPT',
      source_kind: 'chatgpt_export',
      last_human_at: 1796115600000,
      resting: false,
      mcp: false,
    },
    {
      id: 'conv_01JFA2BBBBBBBBBBBBBBBBBBBB',
      title: 'Render settings',
      source: 'Claude Code',
      source_kind: 'claude_code',
      last_human_at: 1796112000000,
      resting: true,
      mcp: true,
    },
  ],
  allow_copy: false,
}

let calls: { url: string; method: string; body: unknown }[] = []
let allow = false
let mcpSource = false

function service(url: string, init?: RequestInit): Promise<Response> {
  const body: unknown = init?.body === undefined ? null : JSON.parse(init.body as string)
  calls.push({ url, method: init?.method ?? 'GET', body })
  if (url === '/api/carry/suggestions') return Promise.resolve(json({ ...SUGGESTIONS, allow_copy: allow }))
  if (url === '/api/tools/recall')
    return Promise.resolve(
      json({
        recall: 'rcl_01JFA2AAAAAAAAAAAAAAAAAAAA',
        packed: BLOCK,
        tokens: 180,
        hidden: null,
        carry: {
          conversation: 'conv_01JFA2AAAAAAAAAAAAAAAAAAAA',
          title: 'Tide table',
          source: 'ChatGPT',
          source_kind: 'chatgpt_export',
          resting: false,
          mcp_source: mcpSource,
          last_words: ['rec_1', 'rec_2'],
          open: ['dir_1'],
        },
      }),
    )
  if (url === '/api/settings/carry.allow_copy') {
    allow = true
    return Promise.resolve(json({ key: 'carry.allow_copy', value: true }))
  }
  if (url.endsWith('/refresh') && init?.method === 'POST')
    return Promise.resolve(json({ plan: PLAN, queued: true, jobs: ['job_1'] }))
  if (url.endsWith('/refresh')) return Promise.resolve(json({ plan: PLAN }))
  return Promise.resolve(json({ error: { code: 'NOT_FOUND', message: 'no route' } }, 404))
}

const PLAN = {
  conversation: 'conv_01JFA2AAAAAAAAAAAAAAAAAAAA',
  steps: ['classify', 'detect_lessons', 'merge_lessons', 'extract_prefs_decisions', 'extract_directions'],
  mode: 'no_ai',
  records: 12,
  tokens: 400,
  cost_usd: 0,
  suggest_wrap_up: false,
  line: 'No AI: rules only · free · 12 entries',
}

let copied: { cmd: string; args: unknown }[] = []

const settle = async (): Promise<void> => {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 20))
  })
}

beforeEach(() => {
  calls = []
  copied = []
  allow = false
  mcpSource = false
  vi.stubGlobal('fetch', vi.fn(service))
  window.__TAURI_INTERNALS__ = {
    invoke: (cmd: string, args?: unknown) => {
      copied.push({ cmd, args })
      return Promise.resolve(true)
    },
  }
  useCarry.getState().close()
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  delete window.__TAURI_INTERNALS__
})

describe('the block as the sheet draws it (spec 25 §3, §7)', () => {
  it('keeps every character and finds every reference', () => {
    const lines = linesOf(BLOCK)
    expect(lines.map(join).join('\n')).toBe(BLOCK)
    expect(lines.filter((l) => l.kind === 'label').map((l) => join(l))).toEqual([
      'FROM:',
      "LAST WORDS (verbatim, the person's own messages):",
      'OPEN (not settled yet):',
      'DECISIONS (do not reopen unless asked):',
    ])
    expect(lines[1]?.kind).toBe('mark')
    expect(
      piecesOf('- x [src: rec_A, rec_B] y [L:ABC123]')
        .filter((p) => p.ref)
        .map((p) => p.text),
    ).toEqual(['[src: rec_A, rec_B]', '[L:ABC123]'])
    expect(linesWithoutRef(BLOCK)).toEqual([])
    expect(linesWithoutRef('- a line with no reference')).toEqual(['- a line with no reference'])
  })

  it('reads the target of a sentence and knows which can fetch it themselves', () => {
    expect(targetOf('carry this over to Claude')).toBe('Claude')
    expect(targetOf('carry over')).toBe(null)
    expect(targetHasMcp('Claude Code')).toBe(true)
    expect(targetHasMcp('ChatGPT')).toBe(false)
    expect(parseCommand('carry this over to Claude')).toEqual({ kind: 'carry', target: 'Claude' })
    expect(parseCommand('Take this conversation to Gemini.')).toEqual({ kind: 'carry', target: 'Gemini' })
    expect(parseCommand('carry over')).toEqual({ kind: 'carry', target: null })
    expect(parseCommand('take a break').kind).toBe('ask')
  })
})

describe('Carry over in the window (spec 25 §5)', () => {
  it('lists the conversations to choose from and chooses none by itself', async () => {
    render(<CarrySheet />)
    await act(async () => {
      await useCarry.getState().choose('Claude', null)
    })
    const dialog = screen.getByRole('dialog', { name: 'Carry over' })
    expect(within(dialog).getByText('Carry over to Claude')).toBeTruthy()
    expect(within(dialog).getByText('Tide table')).toBeTruthy()
    expect(calls.some((c) => c.url === '/api/tools/recall')).toBe(false)
    // the context menu of a row carries it over
    fireEvent.contextMenu(within(dialog).getByText('Render settings'))
    fireEvent.click(screen.getByRole('menuitem', { name: 'Carry over…' }))
    await settle()
    const r = calls.find((c) => c.url === '/api/tools/recall')
    expect(r?.body).toEqual({
      mode: 'carry_over',
      source_conversation: 'conv_01JFA2BBBBBBBBBBBBBBBBBBBB',
      target: 'copy',
    })
  })

  it('shows exactly the text that is copied, and copies it only once copying is on, concealed', async () => {
    render(<CarrySheet />)
    await act(async () => {
      await useCarry.getState().open('conv_01JFA2AAAAAAAAAAAAAAAAAAAA')
    })
    const pre = screen.getByLabelText('The text that is copied')
    const shown = Array.from(pre.querySelectorAll('[data-kind]'))
      .map((e) => e.textContent)
      .join('\n')
    expect(shown).toBe(BLOCK)
    expect(pre.querySelectorAll('span[class*="chip"]').length).toBe(5)
    // test 7: off by default — the first click explains and offers to turn it on, nothing is copied
    const copy = screen.getByRole('button', { name: 'Copy…' })
    expect(copy.getAttribute('data-allowed')).toBe('no')
    fireEvent.click(copy)
    await settle()
    expect(copied).toEqual([])
    expect(screen.getByRole('alert').textContent).toContain('Copying is off.')
    fireEvent.click(screen.getByRole('button', { name: 'Turn on' }))
    await settle()
    expect(calls.find((c) => c.url === '/api/settings/carry.allow_copy')).toMatchObject({
      method: 'PUT',
      body: { value: true },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }))
    await settle()
    // test 6: the copied text is the shown text, byte for byte, through the concealed native copy
    expect(copied).toEqual([{ cmd: 'carry_copy', args: { text: BLOCK } }])
    expect(screen.getByText('Copied · hidden from clipboard managers')).toBeTruthy()
  })

  it('never falls back to the browser clipboard', async () => {
    delete window.__TAURI_INTERNALS__
    allow = true
    const write = vi.fn(() => Promise.resolve())
    vi.stubGlobal('navigator', { clipboard: { writeText: write } })
    render(<CarrySheet />)
    await act(async () => {
      await useCarry.getState().open('conv_01JFA2AAAAAAAAAAAAAAAAAAAA')
    })
    const copy = screen.getByRole('button', { name: 'Copy' })
    expect((copy as HTMLButtonElement).disabled).toBe(true)
    await act(async () => {
      await useCarry.getState().copy()
    })
    expect(write).not.toHaveBeenCalled()
  })

  it('proposes wrap_up_session instead of "Refresh first" for an MCP source (spec 25 §4)', async () => {
    mcpSource = true
    render(<CarrySheet />)
    await act(async () => {
      await useCarry.getState().open('conv_01JFA2AAAAAAAAAAAAAAAAAAAA')
    })
    expect(screen.queryByRole('button', { name: 'Refresh first' })).toBeNull()
    expect(screen.getByText('wrap_up_session')).toBeTruthy()
    expect(screen.getByText('Instead of a refresh:')).toBeTruthy()
  })

  it('opens the context menu under its row, above it at the bottom edge, never over it', () => {
    const win = { w: 1440, h: 900 }
    const row = { top: 400, bottom: 420 }
    expect(menuPlace(1300, 410, 1, win, row)).toEqual({ left: 1220, top: 422 })
    const low = { top: 880, bottom: 898 }
    const p = menuPlace(100, 890, 1, win, low)
    expect(p.top + 30).toBeLessThanOrEqual(low.top)
    expect(menuPlace(100, 890, 1, win)).toEqual({ left: 100, top: 870 })
  })

  it('asks before "Refresh first" and queues only after the yes', async () => {
    render(<CarrySheet />)
    await act(async () => {
      await useCarry.getState().open('conv_01JFA2AAAAAAAAAAAAAAAAAAAA')
    })
    fireEvent.click(screen.getByRole('button', { name: 'Refresh first' }))
    await settle()
    expect(calls.filter((c) => c.url.endsWith('/refresh')).map((c) => c.method)).toEqual(['GET'])
    expect(screen.getByRole('alert').textContent).toContain('No AI: rules only')
    // plain words, never the service's job names (critic round 2)
    expect(screen.getByRole('alert').textContent).toContain('sort the entries, find corrections')
    expect(screen.getByRole('alert').textContent).not.toMatch(/classify|detect_lessons|extract_/)
    fireEvent.click(screen.getByRole('button', { name: 'Run' }))
    await settle()
    expect(calls.filter((c) => c.url.endsWith('/refresh')).map((c) => c.method)).toEqual(['GET', 'POST'])
    expect(screen.getByRole('button', { name: 'Refresh queued' })).toBeTruthy()
  })
})

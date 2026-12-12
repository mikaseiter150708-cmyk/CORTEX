import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { SetupScreen } from './SetupScreen'
import { useSetup } from './store'
import { PARTS } from './model'

const json = (body: unknown, status = 200): Response =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
const HOME = '/tmp/invented'
const DETECT = {
  home: HOME,
  invented: true,
  agents: [
    {
      slug: 'claude-code',
      name: 'Claude Code',
      found: true,
      found_by: '~/.claude',
      config_path: `${HOME}/.claude.json`,
      connected: false,
      running: false,
    },
    {
      slug: 'cursor',
      name: 'Cursor',
      found: true,
      found_by: 'app',
      config_path: `${HOME}/.cursor/mcp.json`,
      connected: false,
      running: false,
    },
    {
      slug: 'windsurf',
      name: 'Windsurf',
      found: false,
      found_by: '',
      config_path: `${HOME}/x`,
      connected: false,
      running: false,
    },
  ],
  hooks: { available: true, installed: false, settings: `${HOME}/.claude/settings.json` },
  setup: { completed_version: null },
}

let calls: { url: string; body: unknown }[] = []
let failCursor = false
beforeEach(() => {
  // jsdom has no scrolling
  Element.prototype.scrollIntoView = () => undefined
  calls = []
  failCursor = false
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string, init?: RequestInit) => {
      const body: unknown = init?.body === undefined ? null : JSON.parse(init.body as string)
      calls.push({ url, body })
      if (url === '/api/agents/detect') return Promise.resolve(json(DETECT))
      if (url === '/api/health') return Promise.resolve(json({ ok: true }))
      if (url.endsWith('/config/preview'))
        return Promise.resolve(
          json({
            path: `${HOME}/.claude.json`,
            diff: '--- a\n+++ b\n@@ -1 +1 @@\n-{}\n+{"mcpServers":{}}\n',
            changed: true,
            existed: true,
          }),
        )
      if (url === '/api/agents/cursor/config/apply' && failCursor)
        return Promise.resolve(
          json({ error: { code: 'INTERNAL', message: 'the written file did not parse' } }, 500),
        )
      if (url.endsWith('/config/apply'))
        return Promise.resolve(json({ path: 'p', applied: true, backup: null, restart: null }))
      if (url === '/api/hooks/install')
        return Promise.resolve(
          json({ settings: `${HOME}/.claude/settings.json`, changed: true, diff: '+hooks', applied: true }),
        )
      if (url === '/api/setup/command') return Promise.resolve(json({ path: '/usr/local/bin/cortex' }))
      if (url.includes('/snippet'))
        return Promise.resolve(json({ snippet: 'claude mcp add …', format: 'bash', target: 'claude-code' }))
      return Promise.resolve(json({ ok: true }))
    }),
  )
  useSetup.setState({
    data: null,
    loading: true,
    error: null,
    on: Object.fromEntries(PARTS.map((p) => [p.key, p.on])),
    connect: {},
    diffs: {},
    snippets: {},
    copied: null,
    steps: [],
    running: false,
  })
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})
const settle = async (ms = 20): Promise<void> => {
  await act(async () => {
    await new Promise((r) => setTimeout(r, ms))
  })
}

describe('Set-Up screen (08 §5.32)', () => {
  it('lists what will be installed and every agent found, never one that was not found', async () => {
    render(<SetupScreen />)
    await settle()
    expect(screen.getByRole('heading', { name: 'Set up cortex' })).toBeTruthy()
    expect(screen.getByText('A background service that keeps your record')).toBeTruthy()
    expect(screen.getByRole('switch', { name: 'Chrome extension' }).getAttribute('aria-checked')).toBe(
      'false',
    )
    expect(screen.getByRole('switch', { name: 'Claude Code hooks' }).getAttribute('aria-checked')).toBe(
      'true',
    )
    expect(screen.getByText('Claude Code')).toBeTruthy()
    expect(screen.getByText('~/.cursor/mcp.json')).toBeTruthy()
    expect(screen.queryByText('Windsurf')).toBeNull()
  })

  it('shows the change before anything is written, then sets up step by step', async () => {
    render(<SetupScreen />)
    await settle()
    fireEvent.click(screen.getByRole('button', { name: 'Show what changes' }))
    await settle()
    // previews only: nothing applied yet; the hooks preview names the invented settings file
    expect(calls.some((c) => c.url.endsWith('/config/apply'))).toBe(false)
    expect(calls.find((c) => c.url === '/api/hooks/install')?.body).toEqual({
      dry_run: true,
      settings: `${HOME}/.claude/settings.json`,
    })
    expect(screen.getAllByLabelText(/^Change to /).length).toBeGreaterThan(0)
    fireEvent.click(screen.getByRole('button', { name: 'Set Up' }))
    await settle(60)
    const run = screen.getByRole('list', { name: 'Set-up steps' })
    expect(within(run).getAllByText('✓')).toHaveLength(7)
    expect(calls.filter((c) => c.url.endsWith('/config/apply')).map((c) => c.url)).toEqual([
      '/api/agents/claude-code/config/apply',
      '/api/agents/cursor/config/apply',
    ])
    expect(calls.some((c) => c.url === '/api/settings/setup.completed_version')).toBe(true)
    expect(screen.getByRole('button', { name: 'Bring in your sources' })).toBeTruthy()
  })

  it('goes on past an optional step that fails, and says so', async () => {
    failCursor = true
    render(<SetupScreen />)
    await settle()
    fireEvent.click(screen.getByRole('button', { name: 'Set Up' }))
    await settle(60)
    expect(screen.getByText('SKIPPED')).toBeTruthy()
    expect(screen.getByText('the written file did not parse')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Bring in your sources' })).toBeTruthy()
    // the end state is honest: the head says what was installed, the row is not connected, and the
    // skipped step can be tried again (critic round 2)
    expect(screen.getByText('Installed:')).toBeTruthy()
    expect(screen.getByRole('heading', { name: 'cortex is set up' })).toBeTruthy()
    expect(screen.getByText('NOT CONNECTED')).toBeTruthy()
    failCursor = false
    fireEvent.click(screen.getByRole('button', { name: 'Try “Connect Cursor” again' }))
    await settle(60)
    expect(screen.queryByText('SKIPPED')).toBeNull()
    expect(screen.queryByRole('button', { name: /again$/ })).toBeNull()
  })

  it('copies the config of one agent', async () => {
    render(<SetupScreen />)
    await settle()
    fireEvent.click(screen.getAllByRole('button', { name: 'Copy config' })[0] as HTMLElement)
    await settle()
    expect(screen.getByLabelText('Config for Claude Code').textContent).toBe('claude mcp add …')
  })

  it('one switch per agent, on = connected; switching a connected agent off disconnects it', async () => {
    const connected = {
      ...DETECT,
      agents: DETECT.agents.map((a) => (a.slug === 'cursor' ? { ...a, connected: true } : a)),
    }
    vi.stubGlobal(
      'fetch',
      vi.fn((url: string, init?: RequestInit) => {
        calls.push({ url, body: init?.body === undefined ? null : JSON.parse(init.body as string) })
        if (url === '/api/agents/detect') return Promise.resolve(json(connected))
        if (url.endsWith('/config/remove'))
          return Promise.resolve(json({ path: `${HOME}/.cursor/mcp.json`, removed: true, backup: null }))
        return Promise.resolve(json({ path: 'p', applied: true, backup: null, restart: null, ok: true }))
      }),
    )
    render(<SetupScreen />)
    await settle()
    const sw = screen.getByRole('switch', { name: 'Cursor connected' })
    expect(sw.getAttribute('aria-checked')).toBe('true')
    // no second control and no "Connect" word beside the switch
    expect(screen.queryByText('Connect')).toBeNull()
    expect(screen.getByText('CONNECTED')).toBeTruthy()
    fireEvent.click(sw)
    expect(screen.getByText('WILL DISCONNECT')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Set Up' }))
    await settle(60)
    expect(calls.some((c) => c.url === '/api/agents/cursor/config/remove')).toBe(true)
    expect(screen.getByText('Disconnect Cursor')).toBeTruthy()
  })
})

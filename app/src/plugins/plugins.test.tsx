// Settings → Plugins (02 §10): rights in plain words before the yes, the yes goes through Touch ID
// (`sendConfirmed`), a stopped plugin says why, and a plugin view is a sandboxed frame without
// same-origin and without any network in its CSP (02 test 35, the window's part).
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { stateLine, VIEW_CSP, viewDocument, type Plugin } from './model'
import { PluginsPart } from './PluginsPart'
import { PluginView } from './PluginView'

const json = (body: unknown, status = 200): Promise<Response> =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
  )

const digest = (over: Partial<Plugin> = {}): Plugin => ({
  id: 'plg_1',
  key: 'com.example.weekly-digest',
  manifest: {
    id: 'com.example.weekly-digest',
    name: 'Weekly Digest',
    version: '1.2.0',
    author: 'Example Person',
    description: 'Writes a weekly summary note every Sunday.',
    permissions: ['read:notes', 'write:notes', 'commands'],
    network: [],
    spaces: [],
  },
  state: 'installed',
  disabled_reason: null,
  files_hash: 'abc123',
  rights: ['read:notes: Read your notes', 'write:notes: Create and change notes (as new versions)'],
  running: false,
  registered: null,
  ...over,
})

let calls: { method: string; path: string; body: unknown }[] = []
let list: Plugin[] = []

beforeEach(() => {
  calls = []
  list = [digest()]
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string, init?: RequestInit) => {
      const path = url.replace(/^https?:\/\/[^/]+/, '')
      calls.push({
        method: init?.method ?? 'GET',
        path,
        body: typeof init?.body === 'string' ? JSON.parse(init.body) : null,
      })
      if (path === '/api/plugins') return json({ plugins: list })
      if (path.endsWith('/grant')) {
        return json(
          { error: { code: 'NEEDS_CONFIRMATION', message: 'Touch ID', details: { touch_id: true } } },
          409,
        )
      }
      return json({})
    }),
  )
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

describe('Settings → Plugins', () => {
  it('shows the rights in plain words and asks for the yes with Touch ID', async () => {
    render(<PluginsPart />)
    await screen.findByText('Weekly Digest')
    expect(screen.getByText('read:notes: Read your notes')).toBeTruthy()
    expect(screen.getByText('waits for your yes')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Allow and switch on…' }))
    await waitFor(() => {
      expect(calls.some((c) => c.path === '/api/plugins/com.example.weekly-digest/grant')).toBe(true)
    })
    const grant = calls.find((c) => c.path.endsWith('/grant'))
    expect(grant?.body).toEqual({ files_hash: 'abc123' })
  })

  it('says why a plugin was switched off', () => {
    expect(stateLine(digest({ state: 'disabled', disabled_reason: 'memory' }))).toBe(
      'switched off: it used more than 64 MB',
    )
    expect(stateLine(digest({ state: 'installed', disabled_reason: 'changed' }))).toBe(
      'changed since your yes: look at its rights again',
    )
  })
})

describe('plugin view', () => {
  it('is a sandboxed frame: scripts only, no same origin, no network in its CSP', () => {
    render(
      <PluginView title="Digest: chart" html="<p id=x>hi</p><script>fetch('https://evil.test')</script>" />,
    )
    const f = screen.getByTitle('Digest: chart')
    expect(f.getAttribute('sandbox')).toBe('allow-scripts')
    expect(f.getAttribute('sandbox')).not.toContain('allow-same-origin')
    expect(VIEW_CSP).toContain("default-src 'none'")
    expect(VIEW_CSP).toContain("connect-src 'none'")
    const doc = f.getAttribute('srcdoc') ?? ''
    expect(doc.indexOf('Content-Security-Policy')).toBeLessThan(doc.indexOf('<p id=x>'))
    expect(viewDocument('x')).toContain(`content="${VIEW_CSP}"`)
  })
})

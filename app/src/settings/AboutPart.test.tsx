import { cleanup, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { AboutPart, NEVER_TRAINING, OWN_LICENSES, buildLine } from './AboutPart'

function serve(updates: boolean): void {
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string) => {
      const body = url.endsWith('/api/health')
        ? { ok: true, version: '0.1.0', api: 3 }
        : url.includes('updates.check')
          ? { key: 'updates.check', value: updates, outbound: true }
          : { error: { code: 'NOT_FOUND', message: 'no' } }
      const ok = !('error' in body)
      return Promise.resolve(new Response(JSON.stringify(body), { status: ok ? 200 : 404 }))
    }),
  )
}

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  delete window.__CORTEX_BUILD__
})

describe('Settings → About (08 §5.31, critic 7A finding 4)', () => {
  it('shows the version, the build, the never-training line, the update switch and the licences', async () => {
    serve(false)
    window.__CORTEX_BUILD__ = 'unsigned'
    render(<AboutPart />)
    expect(await screen.findByText('0.1.0')).toBeTruthy()
    expect(screen.getAllByText('Unsigned test build').length).toBeGreaterThan(0)
    expect(screen.getByText(NEVER_TRAINING)).toBeTruthy()
    const sw = screen.getByRole('switch', { name: /Check for updates/ })
    // the unsigned build has no update address: the switch says so and stays off
    expect(sw.getAttribute('aria-checked')).toBe('false')
    expect((sw as HTMLButtonElement).disabled).toBe(true)
    expect(screen.getByText(/no update address/)).toBeTruthy()
    for (const l of OWN_LICENSES) expect(screen.getByText(l.what)).toBeTruthy()
  })

  it('in a signed build the switch can be turned', async () => {
    serve(true)
    window.__CORTEX_BUILD__ = 'signed'
    render(<AboutPart />)
    const sw = await screen.findByRole('switch', { name: /Check for updates/ })
    await waitFor(() => {
      expect(sw.getAttribute('aria-checked')).toBe('true')
    })
    expect((sw as HTMLButtonElement).disabled).toBe(false)
  })

  it('names each kind of build', () => {
    expect(buildLine('unsigned')).toBe('Unsigned test build')
    expect(buildLine('development')).toBe('Development build')
    expect(buildLine('signed')).toMatch(/Signed/)
    expect(buildLine(undefined)).toBe('Development build')
  })
})

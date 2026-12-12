import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { z } from 'zod'
import {
  getConfirmed,
  getLayoutSnapshot,
  getViewSettings,
  listBookmarks,
  putLayoutSnapshot,
  sendConfirmed,
} from './api'

type Call = { url: string; init: RequestInit | undefined }
const calls: Call[] = []
let answer: (url: string) => Response

beforeEach(() => {
  calls.length = 0
  window.__CORTEX_API__ = { url: 'http://127.0.0.1:7788', token: 'tok' }
  delete window.__CORTEX_EARLY__
  answer = () => new Response('{}', { status: 200 })
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string, init?: RequestInit) => {
      calls.push({ url, init })
      return Promise.resolve(answer(url))
    }),
  )
})
afterEach(() => {
  vi.unstubAllGlobals()
  delete window.__CORTEX_API__
})

const token = (c: Call | undefined): unknown =>
  (c?.init?.headers as Record<string, string> | undefined)?.['x-cortex-token']

describe('the token', () => {
  it('goes out with a plain GET too (view settings, bookmarks)', async () => {
    await getViewSettings()
    expect(calls[0]?.url).toBe('http://127.0.0.1:7788/api/ui/view')
    expect(token(calls[0])).toBe('tok')
    answer = () => new Response('{"bookmarks":[]}', { status: 200 })
    await listBookmarks('anatomy')
    expect(token(calls[1])).toBe('tok')
  })
})

describe('what a reopened window asked for before its code was loaded', () => {
  it('is taken once for the view settings, then the service is asked again', async () => {
    window.__CORTEX_EARLY__ = { view: Promise.resolve({ palette: 'ocean', window: { v: 1 } }) }
    expect(await getViewSettings()).toEqual({ palette: 'ocean', window: { v: 1 } })
    expect(calls).toHaveLength(0)
    answer = () => new Response('{"palette":"lava"}', { status: 200 })
    expect(await getViewSettings()).toEqual({ palette: 'lava' })
    expect(calls).toHaveLength(1)
  })

  it('falls back to asking when the early answer failed', async () => {
    window.__CORTEX_EARLY__ = { view: Promise.resolve(null) }
    answer = () => new Response('{"palette":"mono"}', { status: 200 })
    expect(await getViewSettings()).toEqual({ palette: 'mono' })
    expect(calls).toHaveLength(1)
  })

  it('is taken once for the saved picture', async () => {
    const early = new Uint8Array([1, 2, 3]).buffer
    window.__CORTEX_EARLY__ = { layout: Promise.resolve(early) }
    expect(await getLayoutSnapshot()).toBe(early)
    expect(calls).toHaveLength(0)
    answer = () => new Response(new Uint8Array([9, 9]), { status: 200 })
    expect(new Uint8Array((await getLayoutSnapshot()) ?? new ArrayBuffer(0))).toEqual(new Uint8Array([9, 9]))
    expect(token(calls[0])).toBe('tok')
  })
})

describe('the saved picture', () => {
  it('is nothing when the service has none (204) or refuses', async () => {
    answer = () => new Response(null, { status: 204 })
    expect(await getLayoutSnapshot()).toBeNull()
    answer = () => new Response('{}', { status: 500 })
    expect(await getLayoutSnapshot()).toBeNull()
  })

  it('is handed over as one binary body with the token', async () => {
    await putLayoutSnapshot([new Uint8Array([67, 88, 76, 49]), new Float32Array([1, 2])])
    const c = calls[0]
    expect(c?.url).toBe('http://127.0.0.1:7788/api/viz/layout')
    expect(c?.init?.method).toBe('PUT')
    expect(token(c)).toBe('tok')
    expect((c?.init?.body as Blob).size).toBe(12)
    answer = () => new Response('{}', { status: 400 })
    await expect(putLayoutSnapshot([new Uint8Array(1)])).rejects.toThrow('HTTP 400')
  })
})

describe('a request that needs Touch ID in the app (D-069)', () => {
  const needs = (): Response =>
    new Response(
      JSON.stringify({
        error: {
          code: 'NEEDS_CONFIRMATION',
          message: 'This needs your Touch ID in the CORTEX app.',
          touch_id: true,
          purpose: 'settings:updates.check',
        },
      }),
      { status: 409 },
    )
  afterEach(() => {
    delete window.__TAURI_INTERNALS__
  })

  it('goes once more through the shell, which asks for Touch ID and sends it as the app', async () => {
    answer = needs
    const invoke = vi.fn(() => Promise.resolve({ status: 200, body: { key: 'updates.check', value: true } }))
    window.__TAURI_INTERNALS__ = { invoke }
    const r = await sendConfirmed(z.unknown(), '/api/settings/updates.check', { value: true }, 'PUT')
    expect(r).toEqual({ key: 'updates.check', value: true })
    expect(invoke).toHaveBeenCalledWith('confirmed_call_command', {
      method: 'PUT',
      path: '/api/settings/updates.check',
      body: { value: true },
    })
  })

  it('says so when the person cancelled, and never asks the shell for other errors', async () => {
    answer = needs
    window.__TAURI_INTERNALS__ = {
      invoke: vi.fn(() => Promise.resolve({ status: 0, body: { error: { code: 'CANCELLED' } } })),
    }
    await expect(sendConfirmed(z.unknown(), '/api/export', {})).rejects.toMatchObject({ code: 'CANCELLED' })
    const invoke = vi.fn()
    window.__TAURI_INTERNALS__ = { invoke }
    answer = () =>
      new Response(JSON.stringify({ error: { code: 'INVALID_ARGUMENT', message: 'no' } }), { status: 400 })
    await expect(sendConfirmed(z.unknown(), '/api/export', {})).rejects.toMatchObject({
      code: 'INVALID_ARGUMENT',
    })
    expect(invoke).not.toHaveBeenCalled()
  })

  it('cannot be confirmed in a plain browser (no shell)', async () => {
    answer = needs
    await expect(
      getConfirmed(z.unknown(), '/api/agents/cursor/snippet?transport=http'),
    ).rejects.toMatchObject({
      code: 'NEEDS_CONFIRMATION',
    })
  })
})

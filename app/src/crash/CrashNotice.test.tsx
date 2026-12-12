import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useStartFlow } from '../boot/flow'
import { CrashNotice } from './CrashNotice'
import { useCrashes } from './store'

const calls: { url: string; method: string }[] = []

function answer(crashes: { file: string; at: number }[]): void {
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string, init?: RequestInit) => {
      calls.push({ url, method: init?.method ?? 'GET' })
      const body = url.endsWith('/api/crashes') ? { crashes, log_dir: '/x' } : { ok: true }
      return Promise.resolve(new Response(JSON.stringify(body), { status: 200 }))
    }),
  )
}

describe('CrashNotice', () => {
  beforeEach(() => {
    calls.length = 0
    useCrashes.setState({ newest: null, count: 0 })
    useStartFlow.setState({ stage: 'app' })
  })
  afterEach(() => {
    cleanup()
    vi.unstubAllGlobals()
  })

  it('says nothing without a crash', async () => {
    answer([])
    render(<CrashNotice />)
    await act(async () => {
      await useCrashes.getState().load()
    })
    expect(screen.queryByRole('status')).toBeNull()
  })

  it('shows the newest crash once and forgets it on Dismiss', async () => {
    answer([
      { file: 'crash-20261204-010101.000-daemon.txt', at: Date.UTC(2026, 11, 4) },
      { file: 'crash-1796-app.txt', at: Date.UTC(2026, 11, 3) },
    ])
    render(<CrashNotice />)
    await act(async () => {
      await useCrashes.getState().load()
    })
    expect(screen.getByRole('status').textContent).toContain('stopped unexpectedly 2 times')
    expect(screen.getByRole('button', { name: 'Open log folder' })).toBeTruthy()
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }))
      await Promise.resolve()
    })
    expect(screen.queryByRole('status')).toBeNull()
    expect(calls.some((c) => c.url.endsWith('/api/crashes/seen') && c.method === 'POST')).toBe(true)
  })

  it('asks nothing before the record is open', async () => {
    useStartFlow.setState({ stage: 'film' })
    answer([{ file: 'crash-x.txt', at: 1 }])
    await useCrashes.getState().load()
    expect(calls).toHaveLength(0)
  })
})

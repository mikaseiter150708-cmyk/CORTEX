import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { notePressure, onPressure, pressureLevel, syncPressure, usePressure, watchPressure } from './pressure'

const answer = (body: unknown, status = 200): Response =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })

beforeEach(() => {
  usePressure.setState({ level: 'normal', jobsHeld: false })
})
afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('memory pressure', () => {
  it('holds the level the event carried', () => {
    notePressure({ level: 'warn', jobs_held: false })
    expect(pressureLevel()).toBe('warn')
    expect(usePressure.getState().jobsHeld).toBe(false)
    notePressure({ level: 'critical', jobs_held: true })
    expect(usePressure.getState()).toMatchObject({ level: 'critical', jobsHeld: true })
    notePressure({ level: 'normal', jobs_held: false, more: 1 })
    expect(pressureLevel()).toBe('normal')
  })

  it('reads an event without jobs_held: jobs wait under critical only', () => {
    notePressure({ level: 'critical' })
    expect(usePressure.getState().jobsHeld).toBe(true)
    notePressure({ level: 'warn' })
    expect(usePressure.getState().jobsHeld).toBe(false)
  })

  it('leaves the level alone when the event is not understood', () => {
    notePressure({ level: 'warn' })
    notePressure({ level: 'urgent' })
    notePressure(null)
    notePressure('critical')
    expect(pressureLevel()).toBe('warn')
  })

  it('tells a subscriber every change with the level before, and nothing when it stays', () => {
    const seen: string[] = []
    const stop = onPressure((level, before) => seen.push(`${before}>${level}`))
    notePressure({ level: 'warn' })
    notePressure({ level: 'warn' })
    notePressure({ level: 'critical' })
    notePressure({ level: 'normal' })
    stop()
    notePressure({ level: 'warn' })
    expect(seen).toEqual(['normal>warn', 'warn>critical', 'critical>normal'])
  })

  it('tells a late subscriber right away when the level is already not normal', () => {
    notePressure({ level: 'critical' })
    const seen: string[] = []
    onPressure((level, before) => seen.push(`${before}>${level}`))()
    expect(seen).toEqual(['normal>critical'])
  })

  it('asks the service for its level and survives a service without the route', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.resolve(answer({ total_bytes: 1, service: { pressure: 'warn' } }))),
    )
    await syncPressure()
    expect(pressureLevel()).toBe('warn')
    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.resolve(answer(null, 404))),
    )
    await syncPressure()
    expect(pressureLevel()).toBe('warn')
  })

  it('asks once after the window opened, then again only while the level is not normal', async () => {
    vi.useFakeTimers()
    const fetched = vi.fn(() => Promise.resolve(answer({ service: { pressure: 'warn' } })))
    vi.stubGlobal('fetch', fetched)
    const stop = watchPressure()
    await vi.advanceTimersByTimeAsync(3000)
    expect(fetched).toHaveBeenCalledTimes(1)
    expect(pressureLevel()).toBe('warn')
    // the "normal" event was lost: the next question brings the level back
    fetched.mockImplementation(() => Promise.resolve(answer({ service: { pressure: 'normal' } })))
    await vi.advanceTimersByTimeAsync(30_000)
    expect(fetched).toHaveBeenCalledTimes(2)
    expect(pressureLevel()).toBe('normal')
    await vi.advanceTimersByTimeAsync(120_000)
    expect(fetched).toHaveBeenCalledTimes(2)
    stop()
    notePressure({ level: 'critical' })
    await vi.advanceTimersByTimeAsync(120_000)
    expect(fetched).toHaveBeenCalledTimes(2)
  })
})

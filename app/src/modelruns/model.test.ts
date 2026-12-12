// Critic 8A G15: a running model call shows its stage and time and can be cancelled.
import { describe, expect, it } from 'vitest'
import { apply, elapsed, type Run } from './model'

const run = (id: number, stage: string): Run => ({ id, stage, started_at: 1_000, cancelled: false })

describe('model runs', () => {
  it('adds, updates and ends runs from the service’s events', () => {
    let r = apply([], { run: run(1, 'Starting the built-in model'), state: 'running' })
    expect(r.map((x) => x.stage)).toEqual(['Starting the built-in model'])
    r = apply(r, { run: run(1, 'The built-in model is writing'), state: 'running' })
    expect(r).toHaveLength(1)
    expect(r[0]?.stage).toBe('The built-in model is writing')
    r = apply(r, { run: run(2, 'Starting the built-in model'), state: 'running' })
    expect(r.map((x) => x.id)).toEqual([1, 2])
    r = apply(r, { run: { ...run(1, 'Cancelling'), cancelled: true }, state: 'cancelled' })
    expect(r.map((x) => x.id)).toEqual([2])
    expect(apply(r, { nonsense: true })).toEqual(r)
  })
  it('counts the time since the start', () => {
    expect(elapsed(1_000, 1_000)).toBe('0:00')
    expect(elapsed(1_000, 43_500)).toBe('0:42')
    expect(elapsed(0, 725_000)).toBe('12:05')
  })
})

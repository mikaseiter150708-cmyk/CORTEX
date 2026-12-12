import { describe, expect, it } from 'vitest'
import { shouldReload } from './model'

describe('the brain grows while the first import runs (08 §5.34, 09 §9.2)', () => {
  it('reads the record as soon as the first entries are there', () => {
    expect(shouldReload(null, { records: 0, at: 1000 })).toBe(false)
    expect(shouldReload(null, { records: 12, at: 1000 })).toBe(true)
  })

  it('reads it again when a quarter more arrived or 8 s passed with new entries', () => {
    const last = { records: 400, at: 0 }
    expect(shouldReload(last, { records: 400, at: 60_000 })).toBe(false)
    expect(shouldReload(last, { records: 450, at: 2000 })).toBe(false)
    expect(shouldReload(last, { records: 500, at: 2000 })).toBe(true)
    expect(shouldReload(last, { records: 401, at: 8000 })).toBe(true)
  })

  it('never interrupts the birth while it plays', () => {
    expect(shouldReload({ records: 10, at: 0 }, { records: 900, at: 4000 }, 9500)).toBe(false)
    expect(shouldReload({ records: 10, at: 0 }, { records: 900, at: 9600 }, 9500)).toBe(true)
  })
})

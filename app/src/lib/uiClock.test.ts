import { describe, expect, it } from 'vitest'
import { filmHash } from './uiClock'

// film mode is the `film` parameter, nothing that merely contains the word (agent S, phase 7:
// `#startfilm=off` froze the boot's text scramble and left the sidebar blank after the onboarding)
describe('film mode from the hash', () => {
  it('is on only for the film parameter', () => {
    expect(filmHash('#static&demo=film&motion=full&film')).toBe(true)
    expect(filmHash('#film')).toBe(true)
    expect(filmHash('#startfilm=off&page=onboarding')).toBe(false)
    expect(filmHash('#startfilm=short')).toBe(false)
    expect(filmHash('')).toBe(false)
  })
})

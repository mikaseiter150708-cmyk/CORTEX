import { describe, expect, it } from 'vitest'
import { STEPS, stepOf } from './model'

describe('Tutorial "Talk to it" (08 §5.17)', () => {
  it('has the six steps in order, each with its explanation', () => {
    expect(STEPS).toHaveLength(6)
    expect(STEPS[0]?.sentence).toBe('Show me everything about my thesis from last spring')
    expect(STEPS[5]?.explains).toBe('Notes with newer entries are refreshed, each naming its sources.')
  })
  it('knows which step a sentence completes', () => {
    STEPS.forEach((st, i) => {
      expect(stepOf(st.sentence)).toBe(i)
    })
    expect(stepOf('show me my running from last year')).toBe(0)
    expect(stepOf('what is my rhythm?')).toBe(-1)
  })
})

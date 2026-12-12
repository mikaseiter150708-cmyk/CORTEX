import { describe, expect, it } from 'vitest'
import { scrambled, scrambleMs } from './frames'

describe('pipeline scramble (13 §2.2)', () => {
  it('settles to the text and is the same at the same age (frame-exact films)', () => {
    const t = 'GPT checks CLAUDE: ok'
    expect(scrambled(t, scrambleMs(t.length))).toBe(t)
    expect(scrambled(t, 40, 3)).toBe(scrambled(t, 40, 3))
    expect(scrambled(t, 0, 3)).not.toBe(t)
    expect(scrambled(t, 0, 3)).toHaveLength(t.length)
  })
})

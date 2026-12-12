import { describe, expect, it } from 'vitest'
import { windowGroupsAnswer } from './plaintext'

describe('the lens answer inside a time window', () => {
  it('counts what the window holds and says why circles stand empty', () => {
    const groups = [
      { label: 'atlas', n: 4510 },
      { label: 'CHATGPT', n: 2732 },
      { label: 'quill', n: 0 },
      { label: 'orbit', n: 0 },
    ]
    expect(windowGroupsAnswer('clusters', { p: 1 }, groups)).toBe(
      '4 groups by project, as there are no spaces yet. In this time range the largest is atlas, 4,510 entries. 2 groups have nothing in it; their circles stay empty and unlabelled.',
    )
    expect(windowGroupsAnswer('anatomy', {}, groups)).toBeNull()
    expect(windowGroupsAnswer('spheres', {}, [{ label: 'a', n: 0 }])).toBe(
      '1 group. Nothing of it falls in this time range.',
    )
  })
})

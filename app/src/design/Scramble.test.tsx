// The lens answer's decode (09 §9.15, D-119): a long text stands within DECODE_MS, a short one keeps the
// 18 ms steps, and a scramble cut short by a new motion setting ends on the words, not the noise.
import { act, cleanup, render } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { DECODE_MS, Scramble, settleTimes } from './Scramble'

beforeEach(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
  vi.useFakeTimers({
    toFake: ['setTimeout', 'clearTimeout', 'requestAnimationFrame', 'cancelAnimationFrame', 'performance'],
  })
})
afterEach(() => {
  cleanup()
  vi.useRealTimers()
})

const ANSWER =
  '27 originals from 1 source. Notes will grow as CORTEX reads them. The largest region is atlas, with 19 entries.'

describe('the lens text decodes fast (D-119)', () => {
  it('settles a long answer within DECODE_MS, a short word on the 18 ms steps', () => {
    expect(Math.max(...settleTimes(ANSWER))).toBeLessThanOrEqual(DECODE_MS)
    const short = settleTimes('atlas')
    expect(short[1] ?? 0).toBeGreaterThanOrEqual(18)
  })

  it('never stops on noise when the motion setting changes mid-scramble', () => {
    const view = render(<Scramble text="Counting…" motion="full" />)
    view.rerender(<Scramble text={ANSWER} motion="full" />)
    act(() => {
      vi.advanceTimersByTime(40)
    })
    // calm arrives while the scramble runs: the words stand at once
    view.rerender(<Scramble text={ANSWER} motion="calm" />)
    act(() => {
      vi.advanceTimersByTime(20)
    })
    const overlay = view.container.querySelector('[aria-hidden="true"]')
    expect(overlay?.textContent).toBe(ANSWER)
  })

  it('swaps, does not scramble, when the text changes under the same question', () => {
    const view = render(<Scramble text="21 originals" motion="full" trigger="anatomy" />)
    view.rerender(<Scramble text="27 originals" motion="full" trigger="anatomy" />)
    act(() => {
      vi.advanceTimersByTime(1)
    })
    expect(view.container.querySelector('[aria-hidden="true"]')?.textContent).toBe('27 originals')
  })
})

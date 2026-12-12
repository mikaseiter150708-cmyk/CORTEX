// The split-flap's dimmed leading zeros (09 §9.15): only zeros and their separators, never a sign before
// the first digit (critic p5 finding 2: the "$" of "$1.51" stood grey on Pulse in Full).
import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { SplitFlap } from './SplitFlap'
import s from './splitflap.module.css'

const dimmed = (el: HTMLElement): string =>
  Array.from(el.querySelectorAll(`[aria-hidden="true"] > span`))
    .filter((x) => x.classList.contains(s.lead))
    .map((x) => x.textContent)
    .join('')

describe('SplitFlap', () => {
  it('keeps a currency sign lit and dims only leading zeros', () => {
    const a = render(<SplitFlap value="$1.51" motion="off" initial="$1.51" />)
    expect(dimmed(a.container)).toBe('')
    const b = render(<SplitFlap value="$0.03" motion="off" initial="$0.03" />)
    expect(dimmed(b.container)).toBe('0.0')
    const c = render(<SplitFlap value="0,042" motion="off" initial="0,042" />)
    expect(dimmed(c.container)).toBe('0,0')
  })
})

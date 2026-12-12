import { describe, expect, it } from 'vitest'
import { clearOfPanel, fitBox, type OverlayBox } from './overlayBox'

describe('fitBox', () => {
  it('holds the drawing with room, in whole px and steps of 64', () => {
    const b: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    expect(fitBox(b, 100.3, 200.7, 544.2, 644.9, 1240, 872)).toBe(true)
    expect(b.w % 64).toBe(0)
    expect(b.h % 64).toBe(0)
    expect(Number.isInteger(b.x) && Number.isInteger(b.y)).toBe(true)
    expect(b.x).toBeLessThanOrEqual(100)
    expect(b.x + b.w).toBeGreaterThanOrEqual(545)
  })

  it('does not change for a drawing that moves a little, and keeps its size when it moves far', () => {
    const b: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    fitBox(b, 400, 300, 844, 744, 1240, 872)
    const first = { ...b }
    expect(fitBox(b, 410, 290, 854, 734, 1240, 872)).toBe(false)
    expect(fitBox(b, 600, 300, 1044, 744, 1240, 872)).toBe(true)
    expect([b.w, b.h]).toEqual([first.w, first.h])
  })

  it('grows for a larger drawing and shrinks only well below its size', () => {
    const b: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    fitBox(b, 400, 300, 500, 400, 1240, 872)
    const small = b.w
    fitBox(b, 300, 200, 700, 600, 1240, 872)
    expect(b.w).toBeGreaterThan(small)
    const big = b.w
    expect(fitBox(b, 310, 210, 680, 590, 1240, 872)).toBe(false)
    expect(b.w).toBe(big)
    fitBox(b, 450, 330, 470, 350, 1240, 872)
    expect(b.w).toBeLessThan(big)
  })

  it('counts only the part of the drawing on the canvas, and nothing for a drawing off it', () => {
    const b: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    expect(fitBox(b, -500, -500, -10, -10, 1240, 872)).toBe(false)
    fitBox(b, -500, 100, 60, 200, 1240, 872)
    expect(b.w).toBe(Math.ceil((60 + 80) / 64) * 64)
  })
})

describe('the hover box and the lens (09 §1.11, critic p5 item 14)', () => {
  it('a box that would slip under the lens goes to the other side of its point', () => {
    // lens up to x = 280; point at 400; the box (240 wide) wanted to stand left of it at 136
    expect(clearOfPanel(136, 240, 400, 280, 1240)).toBe(424)
    // clear of the lens already: unchanged
    expect(clearOfPanel(600, 240, 560, 280, 1240)).toBe(600)
    // no room on the other side: just right of the lens
    expect(clearOfPanel(136, 240, 1100, 280, 1240)).toBe(280)
    // no panel
    expect(clearOfPanel(8, 240, 400, 0, 1240)).toBe(8)
  })
})

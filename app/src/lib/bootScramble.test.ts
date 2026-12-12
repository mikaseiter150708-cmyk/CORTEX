// Critic 8A X1: two boot scrambles overlapped (start film and canvas) and the second took the first's
// noise for the true text — "This list comes lX+L2=" stayed in the sidebar for good.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { bootScramble, scramblesRunning } from './bootScramble'
import { scrambling } from './settle'
import { uiClock } from './uiClock'

const TEXT = 'Your folders show in the Brain as Folders (7). This list comes later.'
let now = 0
let frames: FrameRequestCallback[] = []
const run = (ms: number): void => {
  now = ms
  const f = frames
  frames = []
  for (const cb of f) cb(now)
}

beforeEach(() => {
  now = 0
  frames = []
  vi.spyOn(uiClock, 'now').mockImplementation(() => now)
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation((cb) => {
    frames.push(cb)
    return frames.length
  })
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockReturnValue({
    left: 0,
    top: 0,
    right: 200,
    bottom: 20,
    width: 200,
    height: 20,
    x: 0,
    y: 0,
    toJSON: () => ({}),
  })
  document.body.innerHTML = `<aside data-boot-scramble="300"><button>${TEXT}</button><span>42</span></aside>`
})
afterEach(() => {
  vi.restoreAllMocks()
  document.body.innerHTML = ''
})

const shown = (): string => document.querySelector('button')?.textContent ?? ''

describe('boot scramble', () => {
  it('a second run reads the true text, never the noise on screen', () => {
    bootScramble('full')
    run(700) // half way: the end of the sentence is still noise
    expect(shown()).not.toBe(TEXT)
    expect(scramblesRunning()).toBeGreaterThan(0)
    bootScramble('full') // the start film's run, on top of the canvas's
    expect(scrambling()).toBeGreaterThan(0)
    for (let t = 700; t < 4000; t += 16) run(t)
    expect(shown()).toBe(TEXT)
    expect(document.querySelector('span')?.textContent).toBe('42')
    expect(scramblesRunning()).toBe(0)
    expect(scrambling()).toBe(0)
  })

  it('every text stands as written once its time is over, even when frames were skipped', () => {
    bootScramble('full')
    run(500)
    run(60_000) // the page was hidden: one late frame
    expect(shown()).toBe(TEXT)
    expect(scramblesRunning()).toBe(0)
  })

  it('leaves a text alone that React wrote meanwhile', () => {
    bootScramble('full')
    run(400)
    const n = document.querySelector('button')?.firstChild as Text
    n.data = 'Changed by React'
    for (let t = 400; t < 4000; t += 16) run(t)
    expect(shown()).toBe('Changed by React')
    expect(scramblesRunning()).toBe(0)
  })

  it('calm and off never scramble', () => {
    bootScramble('calm')
    expect(shown()).toBe(TEXT)
    expect(scramblesRunning()).toBe(0)
  })
})

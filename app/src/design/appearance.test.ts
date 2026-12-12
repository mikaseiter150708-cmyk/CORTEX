// Theme and palette on the root element (08 §2.2, §2.3): saved choice, "Follow system", colour-blind
// row, a forced theme in the URL, and the sign-in window's theme from the last applied one.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { applyAppearance, applyStoredAppearance, effective, type AppearanceChoice } from './appearance'

let light = false

const BASE: AppearanceChoice = {
  theme: 'original',
  palette: 'violet-nebula',
  followSystem: false,
  colourBlind: false,
}

beforeEach(() => {
  light = false
  window.matchMedia = ((q: string) => ({
    matches: q.includes('light') ? light : false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
  localStorage.clear()
  window.location.hash = ''
  const ds = document.documentElement.dataset
  delete ds['theme']
  delete ds['palette']
})
afterEach(() => {
  window.location.hash = ''
})

describe('applyAppearance', () => {
  it('puts theme and palette on the root and says whether anything changed', () => {
    expect(applyAppearance({ ...BASE, theme: 'blueprint', palette: 'lava' })).toBe(true)
    expect(document.documentElement.dataset['theme']).toBe('blueprint')
    expect(document.documentElement.dataset['palette']).toBe('lava')
    expect(applyAppearance({ ...BASE, theme: 'blueprint', palette: 'lava' })).toBe(false)
  })

  it('follows the system: Original in dark mode, Paper in light mode', () => {
    expect(effective({ ...BASE, theme: 'crt', followSystem: true }).theme).toBe('original')
    light = true
    expect(effective({ ...BASE, theme: 'crt', followSystem: true }).theme).toBe('paper')
    expect(effective({ ...BASE, theme: 'crt' }).theme).toBe('crt')
  })

  it('replaces the palette with the colour-blind row', () => {
    expect(effective({ ...BASE, palette: 'ocean', colourBlind: true }).palette).toBe('colour-blind')
  })

  it('reads saved settings tolerantly', () => {
    const bad = { ...BASE, theme: 'neon', palette: 'rainbow' } as unknown as AppearanceChoice
    expect(effective(bad)).toEqual({ theme: 'original', palette: 'violet-nebula' })
  })

  it('a theme in the URL wins and is not remembered', () => {
    window.location.hash = '#theme=paper&palette=sunset'
    applyAppearance({ ...BASE, theme: 'crt' })
    expect(document.documentElement.dataset['theme']).toBe('paper')
    expect(document.documentElement.dataset['palette']).toBe('sunset')
    expect(localStorage.getItem('cortex.appearance')).toBeNull()
  })

  it('the next start (the sign-in window) stands in the last applied theme', () => {
    applyAppearance({ ...BASE, theme: 'ember', palette: 'forest' })
    delete document.documentElement.dataset['theme']
    delete document.documentElement.dataset['palette']
    applyStoredAppearance()
    expect(document.documentElement.dataset['theme']).toBe('ember')
    expect(document.documentElement.dataset['palette']).toBe('forest')
  })

  it('starts in Original with the Default palette when nothing is stored', () => {
    applyStoredAppearance()
    expect(document.documentElement.dataset['theme']).toBe('original')
    expect(document.documentElement.dataset['palette']).toBe('violet-nebula')
  })
})

describe('theme switch without a half-themed frame (08 §2.2, critic p5 item 8)', () => {
  afterEach(() => {
    delete (document as { startViewTransition?: unknown }).startViewTransition
    delete document.documentElement.dataset['motion']
  })
  it('switches page and canvas in one step of one view transition', async () => {
    applyAppearance({ ...BASE, theme: 'ember' })
    const steps: string[] = []
    let update: (() => void) | null = null
    ;(document as { startViewTransition?: unknown }).startViewTransition = (u: () => void) => {
      update = u
      return { finished: Promise.resolve() }
    }
    const ds = document.documentElement.dataset
    expect(
      applyAppearance({ ...BASE, theme: 'paper' }, undefined, () => {
        steps.push(`canvas:${ds['theme'] ?? ''}`)
      }),
    ).toBe(true)
    // the old frame stands until the update: nothing has switched yet, neither page nor canvas
    expect(ds['theme']).toBe('ember')
    expect(steps).toEqual([])
    expect(update).not.toBeNull()
    ;(update as unknown as () => void)()
    // page tokens and canvas switch in the same step
    expect(ds['theme']).toBe('paper')
    expect(steps).toEqual(['canvas:paper'])
    // no per-element colour transitions any more: the fade is the transition of the whole picture
    await Promise.resolve()
  })
  it('cuts in one frame with Motion Off (no view transition)', () => {
    applyAppearance({ ...BASE, theme: 'ember' })
    let used = false
    ;(document as { startViewTransition?: unknown }).startViewTransition = () => {
      used = true
      return { finished: Promise.resolve() }
    }
    document.documentElement.dataset['motion'] = 'off'
    let canvas = ''
    applyAppearance({ ...BASE, theme: 'blueprint' }, undefined, () => {
      canvas = document.documentElement.dataset['theme'] ?? ''
    })
    expect(used).toBe(false)
    expect(canvas).toBe('blueprint')
  })
})

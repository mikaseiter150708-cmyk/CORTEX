// Watermark behind circle views (09 §9.18) and the searchlight's cluster (09 §9.17).
import { render } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { useViz } from '../vizStore'
import { clusterOf } from './Searchlight'
import { CIRCLE_VIEWS, Watermark } from './Watermark'
import { ANSWER_B_FORMS, isAnswerB, needsRoute } from './names'

// the canvas store asks for "reduce motion" when it loads; jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

describe('watermark', () => {
  it('stands behind the circle views only, and leaves while a morph flies', () => {
    expect(CIRCLE_VIEWS).toEqual(['wheel', 'chord', 'clock'])
    useViz.setState({ form: 'wheel', morphing: false, motion: 'full' })
    const { container, rerender } = render(<Watermark />)
    const el = (): HTMLElement | null => container.querySelector('[data-on]')
    expect(el()?.dataset['on']).toBe('1')
    expect(el()?.textContent).toBe('cortex')
    useViz.setState({ morphing: true })
    rerender(<Watermark />)
    expect(el()?.dataset['on']).toBe('0')
    useViz.setState({ form: 'columns', morphing: false })
    rerender(<Watermark />)
    expect(el()?.dataset['on']).toBe('0')
  })
})

describe('searchlight', () => {
  it('falls on the group that holds most of the hits (ties: the first group)', () => {
    const group = Uint32Array.from([0, 0, 1, 1, 1, 2, 2, 2])
    expect(clusterOf([0, 2, 3, 4, 5], group)).toEqual([2, 3, 4])
    expect(clusterOf([0, 1, 5, 6], group)).toEqual([0, 1])
    expect(clusterOf([], group)).toEqual([])
  })
})

describe('answer names', () => {
  it('knows its eight views and the routes they need', () => {
    expect(ANSWER_B_FORMS.length).toBe(8)
    expect(isAnswerB('seals')).toBe(true)
    expect(isAnswerB('clusters')).toBe(false)
    expect(needsRoute('seals')).toBe('seals')
    expect(needsRoute('strata')).toBe('directions')
    expect(needsRoute('columns')).toBe(null)
  })
})

// the style sheets as they are on disk (`?raw` gives nothing for CSS under vitest)
const FS = 'node:fs'
const fsMod = (await import(/* @vite-ignore */ FS)) as { readFileSync: (p: URL, enc: 'utf8') => string }
const sheet = (f: string): string =>
  fsMod.readFileSync(new URL(f, import.meta.url), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')
const rule = (css: string, sel: string): string => {
  const i = css.indexOf(`${sel} {`)
  return i < 0 ? '' : css.slice(i, css.indexOf('}', i))
}

describe('09 §9.18 and the label counts (critic 5A items 5 and 13, D-095/D-096)', () => {
  it('the watermark is 0.9 × the canvas height, cut off by 18 % of the width to the lower left', () => {
    const css = sheet('./answers.module.css')
    expect(css).toMatch(/\.watermark \{[^}]*container-type: size/)
    const span = rule(css, '.watermark span')
    // 0.9 × height at the lowercase word's 0.72 em: 125 cqh
    expect(span).toContain('font-size: 125cqh')
    expect(span).toContain('translate(-18cqw, 18cqw)')
    expect(rule(css, ".watermark[data-on='1']")).toContain('opacity: 1')
  })
  it('a label count uses tabular figures with a plain zero, not the slashed mono zero', () => {
    const em = rule(sheet('../canvas.module.css'), '.boxLabel em')
    expect(em).toContain('font-family: var(--font-ui)')
    expect(em).toContain('font-variant-numeric: tabular-nums')
  })
})

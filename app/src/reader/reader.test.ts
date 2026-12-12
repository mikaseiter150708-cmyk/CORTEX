import { describe, expect, it } from 'vitest'
import { charLen, isAddress, offsets, progressOf, runs } from './model'

describe('Reader model (02 §8, 08 §5.24)', () => {
  it('cuts a paragraph into plain and highlighted runs by character, not UTF-16 unit', () => {
    const t = 'Café 🙂 works offline and stays fast.'
    const start = charLen('Café 🙂 ')
    const r = runs(t, [{ id: 'hl_1', start, end: start + charLen('works offline') }])
    expect(r).toEqual([
      { text: 'Café 🙂 ', hl: null },
      { text: 'works offline', hl: 'hl_1' },
      { text: ' and stays fast.', hl: null },
    ])
    expect(runs('abc', [])).toEqual([{ text: 'abc', hl: null }])
  })
  it('overlapping highlights: the earlier one owns the shared words', () => {
    const r = runs('one two three', [
      { id: 'b', start: 4, end: 13 },
      { id: 'a', start: 0, end: 7 },
    ])
    expect(r.map((x) => x.hl)).toEqual(['a', 'b'])
  })
  it('turns a selection into the offsets the service counts', () => {
    expect(offsets('Café 🙂 ', 'works')).toEqual({ start: 7, end: 12 })
    expect(offsets('x', '   ')).toBeNull()
  })
  it('reading progress and what the save field takes', () => {
    expect(progressOf(0, 500, 400)).toBe(1)
    expect(progressOf(500, 500, 2000)).toBe(0.5)
    expect(isAddress('https://fieldnotes.example/a')).toBe(true)
    expect(isAddress('Some pasted text')).toBe(false)
  })
})

describe('margin note field (critic 8A D2)', () => {
  it('writes in the body type, not the margin’s small one', async () => {
    // CSS modules import as empty objects under vitest, so the file is read from disk (vitest runs in app/)
    const FS = 'node:fs'
    const fs = (await import(/* @vite-ignore */ FS)) as { readFileSync: (p: string, e: 'utf8') => string }
    const root = (globalThis as unknown as { process: { cwd: () => string } }).process.cwd()
    const css = fs.readFileSync(`${root}/src/reader/reader.module.css`, 'utf8')
    const rule = /\.noteInput\s*\{([^}]*)\}/.exec(css)?.[1] ?? ''
    expect(rule).toContain('font-size: var(--fs-body)')
    expect(rule).toContain('line-height: var(--lh-body)')
    expect(rule).not.toContain('font: inherit')
  })
})

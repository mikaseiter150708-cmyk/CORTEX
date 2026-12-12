// Spec 21 §10 test 2 (real code): every line of the film's code lines exists verbatim in CORTEX's own
// source (`crates/**/*.rs`, `app/src/**/*.ts(x)`), the file is at most 40 KB, and a scan for keys, URLs,
// e-mail and IP addresses and paths with user names finds nothing. The scan here is written apart from
// the filters of scripts/build_codelines.mjs, so a gap in one is caught by the other.
import { describe, expect, it } from 'vitest'
import text from './codelines.txt?raw'

// the whole own source, as text (the test reads files through the bundler, like contexts.test.ts)
const sources = {
  ...import.meta.glob<string>('../../../crates/**/*.rs', { query: '?raw', import: 'default', eager: true }),
  ...import.meta.glob<string>('../**/*.{ts,tsx}', { query: '?raw', import: 'default', eager: true }),
}

describe('start film code lines (21 §3, test 2)', () => {
  const lines = text.split('\n').filter((l) => l !== '')

  it('holds about 600 lines in at most 40 KB, each at most 64 characters', () => {
    expect(new TextEncoder().encode(text).length).toBeLessThanOrEqual(40 * 1024)
    expect(lines.length).toBeGreaterThanOrEqual(500)
    expect(lines.length).toBeLessThanOrEqual(700)
    for (const l of lines) {
      expect(l.length).toBeLessThanOrEqual(64)
      expect(l).toBe(l.trim())
    }
  })

  it('takes every line verbatim from the own source', () => {
    const source = new Set<string>()
    expect(Object.keys(sources).length).toBeGreaterThan(200)
    for (const t of Object.values(sources)) for (const raw of t.split('\n')) source.add(raw.trim())
    const missing = lines.filter((l) => !source.has(l))
    expect(missing).toEqual([])
  })

  it('shows no key, URL, e-mail or IP address, user path or test data', () => {
    const bad: [string, RegExp][] = [
      ['url', /[a-z][a-z0-9+.-]*:\/\/|www\./i],
      ['e-mail', /[^\s@]+@[^\s@]+\.[a-z]{2,}/i],
      ['ipv4', /\b\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}\b/],
      ['user path', /\/Users\/|\/home\/|~\/|[A-Z]:\\/],
      ['key prefix', /\bsk-|ghp_|github_pat_|xox[abp]-|AKIA/],
      ['base64 run', /[A-Za-z0-9+/]{24,}={0,2}/],
      ['hex run', /[0-9a-f]{24,}/i],
      ['comment', /\/\/|\/\*/],
      ['test data', /\btest|fixture|lorem/i],
    ]
    const found = lines.flatMap((l) => bad.filter(([, re]) => re.test(l)).map(([k]) => `${k}: ${l}`))
    expect(found).toEqual([])
  })
})

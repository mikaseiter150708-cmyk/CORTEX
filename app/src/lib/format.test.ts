import { describe, expect, it } from 'vitest'
import { clientName, compactCount, plain } from './format'

describe('compactCount', () => {
  it('keeps small numbers exact', () => {
    expect(compactCount(0)).toBe('0')
    expect(compactCount(999)).toBe('999')
  })
  it('keeps exact counts up to 99999, then shortens (08 §3.13)', () => {
    expect(compactCount(48_210)).toBe('48210')
    expect(compactCount(104_200)).toBe('104.2k')
    expect(compactCount(1_040_000)).toBe('1.04M')
  })
  it('is honest about non-numbers', () => {
    expect(compactCount(Number.NaN)).toBe('–')
  })
})

describe('plain', () => {
  it('drops Markdown marks but keeps the words', () => {
    expect(plain('- Pricing(pricing.md) — one price')).toBe('Pricing — one price')
    expect(plain('Show one price. **Why:** discounts')).toBe('Show one price. Why: discounts')
    expect(plain('see [the spec](https://x.test) now')).toBe('see the spec now')
  })
  it('names agents', () => {
    expect(clientName('cli:claude-code')).toBe('Claude Code')
  })
})

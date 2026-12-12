import { describe, expect, it } from 'vitest'
import { donutPath, duration, hoverText, sparkPath, spanOf, splitUnit, target, tickerParts } from './model'
import { PULSE } from './fixtures'

describe('Pulse model', () => {
  it('lays tiles out in grid units of 12 §1', () => {
    expect(spanOf('1x1')).toEqual({ col: 1, row: 1 })
    expect(spanOf('2x1')).toEqual({ col: 2, row: 1 })
    expect(spanOf('2x2')).toEqual({ col: 2, row: 2 })
  })

  it('sends a click to the view behind the tile, or nowhere when that view is not built', () => {
    expect(target('files:ledger')).toEqual({ page: 'files', tab: 'ledger' })
    expect(target('settings:budget')).toEqual({ page: 'settings' })
    expect(target('brain:range')).toBeNull()
    expect(target('recall_log')).toBeNull()
  })

  it('draws a sparkline that ends at the right edge and a donut from 12 o’clock', () => {
    expect(sparkPath([0, 2, 4], 100, 20)).toBe('M0.0,19.5L50.0,10.0L100.0,0.5')
    expect(sparkPath([], 10, 10)).toBe('')
    expect(donutPath(0, 10, 20)).toBe('')
    expect(donutPath(0.25, 10, 20)).toBe('M20,10A10,10 0 0 1 30.00,20.00')
  })

  it('writes hover text with the source, and the estimate first', () => {
    const t = PULSE.tiles[1]
    expect(t === undefined ? '' : hoverText(t)).toMatch(/^≈ estimate · Source: recall_log\n/)
  })

  it('lets only the number flap and keeps its unit as text', () => {
    expect(splitUnit('72 ms')).toEqual(['72', ' ms'])
    expect(splitUnit('$1,042.88')).toEqual(['$1,042.88', ''])
    expect(splitUnit('3 models')).toEqual(['3', ' models'])
    expect(splitUnit('87 %')).toEqual(['87', ' %'])
    expect(splitUnit('—')).toEqual(['', '—'])
  })

  it('splits ticker lines and durations as shown', () => {
    expect(tickerParts('09:59:00 · Claude Code · recall')).toEqual(['09:59:00', 'Claude Code · recall'])
    expect(duration(40_000)).toBe('40 s')
    expect(duration(12 * 60_000)).toBe('12 min')
    expect(duration(64 * 60_000)).toBe('1 h 04 min')
  })
})

// The CRT retro start (14 §4.2, test 16): the letter is written from the day's real numbers only, it
// types line by line (whole lines with Calm, all at once with Off), and a click ends it at once.
import { act, cleanup, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

import { CrtBoot } from './CrtBoot'
import { letterLines, letterSeconds, localDay, typed, type DayNumbers } from './letter'
import { startCrtBoot, useCrt } from './store'

const DAY: DayNumbers = {
  from: 0,
  to: 1,
  new_entries: 214,
  new_lessons: 3,
  total_entries: 48213,
  total_lessons: 37,
  open_block: ['2026-12-04', 219],
  last_block: { day: '2026-12-03', status: 'stamped', entries: 1204 },
  last_verify: ['ok', Date.UTC(2026, 11, 3, 22)],
  head_seq: 99,
}

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  useCrt.setState({ open: false, ran: false })
  delete document.documentElement.dataset['theme']
})

describe('the letter (14 test 16)', () => {
  it('says the day’s numbers and nothing else', () => {
    const l = letterLines(DAY, new Date(2026, 11, 4, 9))
    expect(l[0]).toBe('Dear Archive,')
    expect(l).toContain('today is Friday, 4 December 2026.')
    expect(l).toContain('214 new entries came in today; you hold 48,213 in all.')
    expect(l).toContain('3 new lessons today (37 active lessons).')
    expect(l).toContain("Today's block is open: 219 ledger rows wait for the seal.")
    expect(l).toContain('The last block, 3 December, is stamped with 1,204 entries.')
    expect(l.some((x) => x.startsWith('The chain was last checked on'))).toBe(true)
    // every number in the letter is one of the day's
    const nums = l.join(' ').match(/\d[\d,]*/g) ?? []
    const allowed = new Set(['214', '48,213', '3', '37', '219', '1,204', '4', '2026'])
    for (const n of nums) if (!allowed.has(n)) expect(['3', '4', '2026']).toContain(n)
  })

  it('a quiet day and an unsealed record', () => {
    const l = letterLines(
      {
        ...DAY,
        new_entries: 0,
        new_lessons: 0,
        total_lessons: 1,
        open_block: null,
        last_block: null,
        last_verify: null,
      },
      new Date(2026, 11, 4),
    )
    expect(l).toContain('No new entry came in today; you hold 48,213 entries.')
    expect(l).toContain('No new lesson today (1 active lesson).')
    expect(l).toContain('No block is sealed yet.')
    expect(l).toContain('The chain has not been checked yet.')
  })

  it('types line by line; Calm shows whole lines, Off everything at once', () => {
    const l = ['Dear Archive,', '', 'today is Friday.']
    expect(typed(l, 0, 'full')).toEqual([0, 0, 0])
    const mid = typed(l, 0.1, 'full')
    expect(mid[0]).toBeGreaterThan(0)
    expect(mid[0]).toBeLessThan(13)
    expect(mid[2]).toBe(0)
    expect(typed(l, letterSeconds(l, 'full'), 'full')).toEqual([13, 0, 16])
    expect(typed(l, 0.19, 'calm')).toEqual([13, 0, 0])
    expect(typed(l, 0, 'off')).toEqual([13, 0, 16])
    expect(letterSeconds(l, 'off')).toBe(0)
  })

  it('asks for the person’s local day', () => {
    const { from, to } = localDay(new Date(2026, 11, 4, 15, 30))
    expect(to - from).toBeGreaterThanOrEqual(23 * 3_600_000)
    expect(new Date(from).getHours()).toBe(0)
  })
})

describe('the retro start on screen', () => {
  it('runs once with the CRT theme only, reads the day and ends with a click', async () => {
    const urls: string[] = []
    vi.stubGlobal(
      'fetch',
      vi.fn((u: string) => {
        urls.push(u)
        return Promise.resolve(new Response(JSON.stringify(DAY), { status: 200 }))
      }),
    )
    startCrtBoot()
    expect(useCrt.getState().open).toBe(false) // not the CRT theme
    document.documentElement.dataset['theme'] = 'crt'
    startCrtBoot()
    expect(useCrt.getState().open).toBe(true)
    render(<CrtBoot />)
    await waitFor(() => {
      expect(screen.getByRole('dialog', { name: 'Letter of the day' })).toBeTruthy()
    })
    expect(urls.some((u) => u.includes('/api/crt/day?from='))).toBe(true)
    act(() => {
      window.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))
    })
    expect(useCrt.getState().open).toBe(false)
    expect(screen.queryByRole('dialog')).toBeNull()
    // once per window
    startCrtBoot()
    expect(useCrt.getState().open).toBe(false)
  })
})

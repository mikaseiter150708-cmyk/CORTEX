// Critic 8A D1: the Reader's "Highlighted. Press N …" stayed on the Daily Review page.
import { cleanup, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { DailyReviewPage } from './DailyReviewPage'
import { useReader } from './store'

// the canvas store (motion mode) asks for "reduce motion" when it loads; jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
})

describe('Reader lines and the note field', () => {
  it('Daily Review does not show the Reader’s last line', () => {
    vi.spyOn(useReader.getState(), 'loadReview').mockResolvedValue()
    useReader.setState({ notice: 'Highlighted. Press N to add a note in the margin.' })
    render(<DailyReviewPage />)
    expect(screen.queryByText(/Press N to add a note/)).toBeNull()
    expect(useReader.getState().notice).toBeNull()
  })
})

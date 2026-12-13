import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

// the canvas store asks for "reduce motion" when it loads, and jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})
import { useViz, VIEW_DEFAULTS } from '../canvas/vizStore'
import { ViewDrawer } from './ViewDrawer'

afterEach(() => {
  cleanup()
  act(() => {
    useViz.setState({ drawerOpen: false, view: VIEW_DEFAULTS })
  })
})

// VIEW → MOTION → Flow (09 §1.6): the points keep travelling along their form; a saved view setting
describe('VIEW drawer: Flow', () => {
  it('is Gentle by default and offers Off, Gentle and Strong', () => {
    expect(VIEW_DEFAULTS.flow).toBe('gentle')
    act(() => {
      useViz.setState({ drawerOpen: true })
    })
    render(<ViewDrawer />)
    const group = screen.getByRole('group', { name: 'Flow' })
    expect([...group.querySelectorAll('button')].map((b) => b.textContent)).toEqual([
      'Off',
      'Gentle',
      'Strong',
    ])
    expect(group.querySelector('button[aria-pressed="true"]')?.textContent).toBe('Gentle')
  })

  it('a click sets the view setting (saved with the others)', () => {
    act(() => {
      useViz.setState({ drawerOpen: true })
    })
    render(<ViewDrawer />)
    const group = within(screen.getByRole('group', { name: 'Flow' }))
    fireEvent.click(group.getByRole('button', { name: 'Strong' }))
    expect(useViz.getState().view.flow).toBe('strong')
    fireEvent.click(group.getByRole('button', { name: 'Off' }))
    expect(useViz.getState().view.flow).toBe('off')
  })
})

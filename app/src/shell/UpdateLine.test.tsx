import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { UpdateLine } from './UpdateLine'

describe('UpdateLine (07 §8.7)', () => {
  afterEach(() => {
    cleanup()
    delete window.__TAURI_INTERNALS__
  })

  it('shows nothing until the app says an update is ready', () => {
    const { container } = render(<UpdateLine />)
    expect(container.textContent).toBe('')
  })

  it('shows "Update x ready · Restart" and asks the app to install on Restart', () => {
    const invoke = vi.fn(() => Promise.resolve(undefined))
    window.__TAURI_INTERNALS__ = { invoke }
    render(<UpdateLine />)
    act(() => {
      window.dispatchEvent(new CustomEvent('cortex:update-ready', { detail: { version: '1.2.0' } }))
    })
    expect(screen.getByText('Update 1.2.0 ready')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Restart' }))
    expect(invoke).toHaveBeenCalledWith('update_restart')
  })

  it('ignores a version that is not a plain version', () => {
    const { container } = render(<UpdateLine />)
    act(() => {
      window.dispatchEvent(new CustomEvent('cortex:update-ready', { detail: { version: '<img src=x>' } }))
    })
    expect(container.textContent).toBe('')
  })
})

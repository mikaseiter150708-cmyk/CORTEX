// When the CRT retro start runs: once per window, after the sign-in, when the CRT theme is on (14 §4.2);
// or on demand for its demo film. The letter reads the day's numbers itself (CrtBoot.tsx).
import { create } from 'zustand'

interface CrtState {
  /** the letter is on screen */
  open: boolean
  /** it already ran in this window */
  ran: boolean
  start: () => void
  close: () => void
}

export const useCrt = create<CrtState>((set) => ({
  open: false,
  ran: false,
  start: () => {
    set({ open: true, ran: true })
  },
  close: () => {
    set({ open: false })
  },
}))

/** Start the letter: when the theme is CRT and it has not run yet, or always (`force`, the demo). */
export function startCrtBoot(force = false): void {
  const st = useCrt.getState()
  if (force || (!st.ran && document.documentElement.dataset['theme'] === 'crt')) st.start()
}

declare global {
  interface Window {
    /** starts the retro letter, for the film and screenshot scripts (scripts/p8_views.mjs) */
    __cortexCrt?: () => void
  }
}
if (typeof window !== 'undefined')
  window.__cortexCrt = () => {
    startCrtBoot(true)
  }

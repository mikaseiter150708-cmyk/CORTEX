// The first start's brain is born from nothing (09 §9.2, critic 7A finding 6). After "Start" in the
// onboarding, the canvas holds back what the start film left standing — the template's structure, a full
// brain with no originals in it — until the birth plays over the record's own points. Without this the
// person saw a full brain, then nothing, then the brain growing again.
import { create } from 'zustand'

interface BirthHold {
  /** The canvas and its overlays are held back until the birth starts. */
  held: boolean
}

export const useBirthHold = create<BirthHold>(() => ({ held: false }))

export function holdForBirth(): void {
  useBirthHold.setState({ held: true })
}

export function releaseBirth(): void {
  useBirthHold.setState({ held: false })
}

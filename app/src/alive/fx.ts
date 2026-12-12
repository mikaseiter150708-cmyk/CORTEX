// The state of the phase-6 sequences on screen (09 §9.11 seal crystallisation, §9.12 time-stamp beam,
// §9.13 proof fold, §9.22 screensaver): written every frame by the engine's clock
// (canvas/signatures/alive.ts), read by the DOM parts (AliveOverlay, SealStatus). On the engine clock a
// film records each one frame-exactly.
import { create } from 'zustand'
import type { MotionMode } from './motion'

export interface SealFx {
  /** ms since the seal started */
  t: number
  mode: MotionMode
  /** the crystal's centre and its 8 corners on screen (CSS px): 6 round the middle, top, bottom */
  center: [number, number] | null
  corners: [number, number][]
  fingerprint: string
  day: string
}

export interface StampFx {
  t: number
  mode: MotionMode
  day: string
  fingerprint: string
}

export interface ProofFx {
  t: number
  mode: MotionMode
  excerpt: string
  /** where the card starts and where the seal flies to (CSS px of the window) */
  from: [number, number]
  to: [number, number]
  file: string
}

export interface IdleFx {
  /** ms since the flight started */
  t: number
  mode: MotionMode
  /** an old thought on screen and its opacity (0–1) */
  quote: { text: string; day: string } | null
  alpha: number
}

interface FxState {
  seal: SealFx | null
  /** the status line after a seal (and the only sign of it in Off): "Sealed · 2 Dec 2026 · 4f9a1c2e" */
  sealLine: string | null
  stamp: StampFx | null
  proof: ProofFx | null
  /** "Proof saved · proof-48211.zip" once the seal has landed */
  proofNote: string | null
  idle: IdleFx | null
}

export const useAliveFx = create<FxState>(() => ({
  seal: null,
  sealLine: null,
  stamp: null,
  proof: null,
  proofNote: null,
  idle: null,
}))

/** "2 Dec 2026" from `YYYY-MM-DD`. */
export function shortDay(iso: string): string {
  const d = new Date(`${iso}T12:00:00Z`)
  if (Number.isNaN(d.getTime())) return iso
  return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })
}

/** The status line of a sealed day (09 §9.11 Off). */
export function sealedLine(day: string, fingerprint: string): string {
  return `Sealed · ${shortDay(day)} · ${fingerprint.slice(0, 8)}`
}

// The anatomy polish's controls (spec 16 §2.5, phase 6): the cut plane (DRAWN → Section), the
// explosion view (key X), the forced level of detail (tests and films), the one-time message of the
// fallback on weak hardware, and the region card a click pins. Hash for films and tests:
// `#section=sagittal|coronal|axial&secpos=0.2&explode&lod=near|far&weak`.
import { create } from 'zustand'
import { SECTION_AXES, type SectionAxis } from '../layouts/anatomyFx'

/** What hover or a click on a region or nerve shows (16 §2.5): the anatomical name small, the
 *  folder or source large, with its count. */
export interface RegionCard {
  anat: string
  label: string
  count: number
  unit: string
}

interface AnatState {
  section: SectionAxis
  sectionPos: number
  explode: boolean
  lod: 'auto' | 'near' | 'far'
  /** the fallback switched on (16 §2.4): the status line says it once */
  weakNote: string | null
  pinned: RegionCard | null
  setSection: (a: SectionAxis) => void
  setSectionPos: (p: number) => void
  toggleExplode: () => void
  setExplode: (on: boolean) => void
  setLod: (l: 'auto' | 'near' | 'far') => void
  setWeakNote: (n: string | null) => void
  pin: (c: RegionCard | null) => void
}

const HASH =
  typeof window === 'undefined' ? new URLSearchParams() : new URLSearchParams(window.location.hash.slice(1))
const hashSection = HASH.get('section')
const hashLod = HASH.get('lod')

export const useAnat = create<AnatState>((set) => ({
  section: SECTION_AXES.includes(hashSection as SectionAxis) ? (hashSection as SectionAxis) : 'off',
  sectionPos: Number.isFinite(Number(HASH.get('secpos'))) ? Number(HASH.get('secpos') ?? 0) : 0,
  explode: HASH.has('explode'),
  lod: hashLod === 'near' || hashLod === 'far' ? hashLod : 'auto',
  weakNote: null,
  pinned: null,
  setSection: (section) => {
    set({ section })
  },
  setSectionPos: (sectionPos) => {
    set({ sectionPos: Math.max(-1, Math.min(1, sectionPos)) })
  },
  toggleExplode: () => {
    set((st) => ({ explode: !st.explode }))
  },
  setExplode: (explode) => {
    set({ explode })
  },
  setLod: (lod) => {
    set({ lod })
  },
  setWeakNote: (weakNote) => {
    set({ weakNote })
  },
  pin: (pinned) => {
    set({ pinned })
  },
}))

/** The plain text of the fallback's one message (16 §2.4: said once, honestly). */
export const WEAK_NOTE = 'Simpler brain: fewer details, smooth turning'

declare global {
  interface Window {
    /** tests and films (scripts/p6a_shots.mjs) */
    __cortexAnat?: typeof useAnat
    /** films and tests: recall firing for these particles (anatomy/anatomyView.ts) */
    __cortexFireRecall?: (oids: readonly number[]) => Promise<Float32Array[]>
    /** films and tests: the Pulse hero scene's engine (frame times, pulse/hero/HeroScene.tsx) */
    __cortexHero?: import('../engine/Engine').Engine
  }
}

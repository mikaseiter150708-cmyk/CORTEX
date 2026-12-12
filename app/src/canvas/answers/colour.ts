// One colour per category across every ANSWERS view (D-061; 08 §2.3.2): a space, project, source,
// kind or speaker keeps its colour from Stream to Strata, "Not in a space" and "unsorted" are always
// the neutral grey, "Other" the dim colour. The twelve data colours are handed out in a
// neighbour-contrast order, so two categories next in line never get two violets.
import { NONE16, type VizMeta } from '../data/columns'
import type { GroupBy } from '../layouts/forms'

/** palette rows outside the twelve data colours (engine/palette.ts) */
export const UNSORTED = 13
export const MACHINE = 15
export const HUMAN = 16
export const OTHER = 17
/** data colour i tinted half towards the text colour */
export const tint = (i: number): number => 18 + (((i % 12) + 12) % 12)

/** The data colours in hand-out order: violet, green, magenta, pale, pink, lilac, mint, periwinkle,
 *  plum, lavender, rose, orchid (Default palette). The palette is violet-heavy (five of twelve): the
 *  first five categories get only one violet, and a violet never follows a violet. */
export const ORDER = [0, 4, 1, 2, 5, 3, 11, 6, 7, 8, 9, 10] as const

/** The n-th colour of the hand-out order. */
export const slot = (n: number): number => ORDER[((n % 12) + 12) % 12] ?? 0

/** The grouping a view really uses: Space falls back to Project while the record has no spaces. */
export const effectiveBy = (meta: VizMeta, by: GroupBy): GroupBy =>
  by === 'space' && meta.spaces.length === 0 ? 'project' : by

/** Is this group the absence of one ("Not in a space", "unsorted", "Other")? Never an answer's hero. */
export function isNeutral(meta: VizMeta, by: GroupBy, key: number): boolean {
  const eff = effectiveBy(meta, by)
  if (key === -1) return true
  if (eff === 'space') return key === NONE16
  if (eff === 'kind') return (meta.kinds[key] ?? 'none') === 'none'
  return false
}

/** Kinds by name in hand-out order: the common ones get colours far apart (critic 5A: plan, error and
 *  answer were three near-equal pinks when the colour followed the kind's index). */
export const KIND_ORDER = [
  'answer',
  'question',
  'idea',
  'plan',
  'error',
  'decision',
  'code',
  'log',
  'correction',
  'praise',
  'fact',
  'note',
] as const

/** The colour of a kind by its name (unknown kinds after the known ones). */
export function kindColour(name: string, key: number): number {
  const k = (KIND_ORDER as readonly string[]).indexOf(name)
  return slot(k >= 0 ? k : KIND_ORDER.length + key)
}

/** The fixed colour (palette row) of a category, the same in every view. */
export function categoryColour(meta: VizMeta, by: GroupBy, key: number): number {
  if (key === -1) return OTHER
  const eff = effectiveBy(meta, by)
  switch (eff) {
    case 'space':
      return key === NONE16 ? UNSORTED : slot(key)
    case 'project':
      return key >= 0x8000 ? slot(meta.projects.length + key - 0x8000) : slot(key)
    case 'source':
      return slot(key)
    case 'speaker':
      return [HUMAN, MACHINE, tint(0), UNSORTED][key] ?? UNSORTED
    default: {
      const name = meta.kinds[key] ?? 'none'
      return name === 'none' ? UNSORTED : kindColour(name, key)
    }
  }
}

/** CSS colour of a palette row, for swatches and lines over the canvas. */
export function cssColour(c: number): string {
  if (c >= 0 && c < 12) return `var(--data-${String(c)})`
  if (c === 12) return 'var(--text)'
  if (c === UNSORTED) return 'var(--unsorted)'
  if (c === 14) return 'var(--lesson)'
  if (c === MACHINE) return 'var(--machine)'
  if (c === HUMAN) return 'var(--human)'
  if (c === OTHER) return 'var(--text-3)'
  if (c >= 18 && c < 30) return `color-mix(in srgb, var(--data-${String(c - 18)}) 50%, var(--text))`
  // the forgetting map's dark and faint rows (engine/palette.ts COLOR.forgotten, COLOR.faint)
  if (c === 46) return 'color-mix(in srgb, var(--data-0) 50%, var(--bg))'
  if (c === 47) return 'var(--data-dim)'
  const extra = ['--pale', '--periwinkle', '--green', '--pink', '--danger', '--quoted'][c - 40]
  return extra === undefined ? 'var(--text-3)' : `var(${extra})`
}

/** The colour of a space by its index in `meta.spaces` (the snapshot's `space` column): the same as
 *  `categoryColour(meta, 'space', key)` wherever the record has spaces. */
export const spaceColour = (key: number): number => (key === NONE16 ? UNSORTED : slot(key))

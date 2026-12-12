// Palette lookup for the particles (08 §2.3, 09 §1.5): the colours come only from the CSS tokens of
// the active theme and palette, read once per change into an RGBA8 LUT row.

/** Fixed indices after the 12 data colours. */
export const COLOR = {
  data: (i: number): number => i % 12,
  text: 12,
  unsorted: 13,
  lesson: 14,
  machine: 15,
  human: 16,
  dim: 17,
  /** 18 + i: data colour i tinted half towards --text */
  tint: (i: number): number => 18 + (i % 12),
  /** Learn's forgetting map (15 A6): what is being forgotten goes dark — --data-0 half on --bg */
  forgotten: 46,
  /** points no card rests on: --data-dim laid on --bg, a faint ground the coloured points stand on */
  faint: 47,
} as const

const TOKENS = [
  ...Array.from({ length: 12 }, (_, i) => `--data-${String(i)}`),
  '--text',
  '--unsorted',
  '--lesson',
  '--machine',
  '--human',
  '--text-3',
]

/** Rows 40–45 (answers/answersB.ts EXTRA_COLOR): open, tested, held, failed, broken, quoted. */
const EXTRA_TOKENS = ['--pale', '--periwinkle', '--green', '--pink', '--danger', '--quoted']

/** Parse `#rrggbb`, `#rgb` or `rgb()/rgba()` into 0–255 components. */
export function parseColor(v: string): [number, number, number, number] {
  const s = v.trim()
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(s)
  if (hex !== null) {
    const h = hex[1] ?? ''
    const full = h.length === 3 ? h.replace(/./g, '$&$&') : h
    const n = Number.parseInt(full, 16)
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255, 255]
  }
  const rgb = /^rgba?\(([^)]+)\)$/i.exec(s)
  if (rgb !== null) {
    const parts = (rgb[1] ?? '').split(/[\s,/]+/).filter((x) => x !== '')
    const n = parts.map((x) => Number.parseFloat(x))
    const a = n[3] === undefined ? 1 : n[3]
    return [n[0] ?? 0, n[1] ?? 0, n[2] ?? 0, Math.round(a * 255)]
  }
  return [255, 255, 255, 255]
}

/** Build the LUT row (256 × 1 RGBA8) from the computed style of `el`. */
export function paletteRow(el: Element): Uint8Array {
  const cs = getComputedStyle(el)
  return paletteRowFrom((t) => cs.getPropertyValue(t))
}

/** The LUT row from a token reader (the computed style, or a token table in tests). */
export function paletteRowFrom(get: (token: string) => string): Uint8Array {
  const row = new Uint8Array(256 * 4)
  TOKENS.forEach((t, i) => {
    const [r, g, b] = parseColor(get(t) || 'rgb(255, 255, 255)')
    row.set([r, g, b, 255], i * 4)
  })
  // 18–29: the twelve data colours mixed half with --text, a light region tint for structure nodes
  const [tr, tg, tb] = parseColor(get('--text') || 'rgb(255, 255, 255)')
  for (let i = 0; i < 12; i++) {
    const [r, g, b] = parseColor(get(`--data-${String(i)}`) || 'rgb(255, 255, 255)')
    row.set([(r + tr) >> 1, (g + tg) >> 1, (b + tb) >> 1, 255], (18 + i) * 4)
  }
  // 40–45: status and seal colours of the answer views (09 §6.15–6.17, tokens of 08)
  EXTRA_TOKENS.forEach((t, k) => {
    const [r, g, b] = parseColor(get(t) || 'rgb(255, 255, 255)')
    row.set([r, g, b, 255], (40 + k) * 4)
  })
  // 46–47: the forgetting map's dark and faint rows (alpha of a token laid on the background)
  const [br, bg, bb] = parseColor(get('--bg') || 'rgb(0, 0, 0)')
  const [d0r, d0g, d0b] = parseColor(get('--data-0') || 'rgb(255, 255, 255)')
  row.set([(d0r + br) >> 1, (d0g + bg) >> 1, (d0b + bb) >> 1, 255], COLOR.forgotten * 4)
  const [fr, fg, fb, fa] = parseColor(get('--data-dim') || 'rgba(255, 255, 255, 0.22)')
  const a = fa / 255
  const mix = (x: number, y: number): number => Math.round(x * a + y * (1 - a))
  row.set([mix(fr, br), mix(fg, bg), mix(fb, bb), 255], COLOR.faint * 4)
  return row
}

/** How a theme draws the particles (08 §2.2, 09 §1.9, 14 §4). */
export interface ThemeLook {
  /** `--particle-blend: normal`: premultiplied "over" instead of adding light, no bloom, no DOF */
  ink: boolean
  /** `--glow-strength` (0 = no bloom chain at all) */
  glow: number
  /** `--grain-strength` relative to Original's 0.03 */
  grain: number
  /** CRT: scanlines, curvature, flicker, colour fringe in px */
  crt: [number, number, number, number]
  /** `--particle-size`: points × this (Paper and Blueprint 1.3: a dark dot needs more area to read on
   *  paper than a light one on black, D-062) */
  size: number
}

/** Read the look from the tokens of `el` (null: Original's look, before any style is read). */
export function themeLook(el: Element | null): ThemeLook {
  if (el === null) return { ink: false, glow: 1, grain: 1, crt: [0, 0, 0, 0], size: 1 }
  const cs = getComputedStyle(el)
  return themeLookFrom((t) => cs.getPropertyValue(t))
}

export function themeLookFrom(get: (token: string) => string): ThemeLook {
  const num = (t: string, d: number): number => {
    const v = Number.parseFloat(get(t))
    return Number.isFinite(v) ? v : d
  }
  return {
    ink: get('--particle-blend').trim() === 'normal',
    glow: num('--glow-strength', 1),
    grain: num('--grain-strength', 0.03) / 0.03,
    crt: [
      num('--crt-scanlines', 0),
      num('--crt-curvature', 0),
      num('--crt-flicker', 0),
      num('--crt-fringe', 0),
    ],
    size: num('--particle-size', 1),
  }
}

/** CRT post effects of a frame (14 §4.2): Calm and Off keep scanlines and fringes, but neither
 *  curvature nor flicker. */
export function crtFor(look: ThemeLook, motion: 'full' | 'calm' | 'off'): [number, number, number, number] {
  const c = look.crt
  const full = motion === 'full'
  return [c[0], full ? c[1] : 0, full ? c[2] : 0, c[3]]
}

/** Background colour of the theme as linear-ish floats for the composite. */
export function backgroundOf(el: Element): [number, number, number] {
  const [r, g, b] = parseColor(getComputedStyle(el).getPropertyValue('--bg') || 'rgb(0, 0, 0)')
  return [r / 255, g / 255, b / 255]
}

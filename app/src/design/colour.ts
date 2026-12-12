// Colour arithmetic of 08 §2.2–§2.3: WCAG contrast, sRGB ↔ OKLCH and the ink variant of a data colour
// for light themes (08 §2.3.3). Pure functions; the theme tests and the token generator use them.

export type Rgb = [number, number, number]

/** `#rrggbb` → 0–255 components. */
export function hexRgb(hex: string): Rgb {
  const h = hex.replace('#', '')
  const full = h.length === 3 ? h.replace(/./g, '$&$&') : h
  const n = Number.parseInt(full, 16)
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255]
}

/** 0–255 components → `#rrggbb` (upper case, as the spec writes them). */
export function rgbHex([r, g, b]: Rgb): string {
  const c = (v: number): string =>
    Math.max(0, Math.min(255, Math.round(v)))
      .toString(16)
      .padStart(2, '0')
  return `#${c(r)}${c(g)}${c(b)}`.toUpperCase()
}

const lin = (c: number): number => {
  const v = c / 255
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
}
const gam = (v: number): number => 255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055)

/** WCAG 2 relative luminance. */
export function luminance([r, g, b]: Rgb): number {
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/** WCAG 2 contrast ratio of two opaque colours (1–21). */
export function contrast(a: Rgb, b: Rgb): number {
  const la = luminance(a)
  const lb = luminance(b)
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05)
}

/** A colour with alpha (0–1) painted over an opaque background, as the screen shows it. */
export function over([r, g, b]: Rgb, alpha: number, [br, bg, bb]: Rgb): Rgb {
  return [r * alpha + br * (1 - alpha), g * alpha + bg * (1 - alpha), b * alpha + bb * (1 - alpha)]
}

/** Parse a token value (`#rgb`, `#rrggbb`, `rgb()`, `rgba()`) into components and alpha 0–1. */
export function parseToken(v: string): { rgb: Rgb; a: number } | null {
  const s = v.trim()
  if (/^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(s)) return { rgb: hexRgb(s), a: 1 }
  const m = /^rgba?\(([^)]+)\)$/i.exec(s)
  if (m === null) return null
  const n = (m[1] ?? '')
    .split(/[\s,/]+/)
    .filter((x) => x !== '')
    .map(Number)
  return { rgb: [n[0] ?? 0, n[1] ?? 0, n[2] ?? 0], a: n[3] ?? 1 }
}

/** sRGB (0–255) → OKLCH [L 0–1, C, h in radians]. */
export function toOklch([r, g, b]: Rgb): [number, number, number] {
  const R = lin(r)
  const G = lin(g)
  const B = lin(b)
  const l = Math.cbrt(0.4122214708 * R + 0.5363325363 * G + 0.0514459929 * B)
  const m = Math.cbrt(0.2119034982 * R + 0.6806995451 * G + 0.1073969566 * B)
  const s = Math.cbrt(0.0883024619 * R + 0.2817188376 * G + 0.6299787005 * B)
  const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s
  const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s
  const Bb = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s
  return [L, Math.hypot(A, Bb), Math.atan2(Bb, A)]
}

/** OKLCH → sRGB (0–255), each channel clipped into the gamut. */
export function fromOklch([L, C, h]: [number, number, number]): Rgb {
  const A = C * Math.cos(h)
  const B = C * Math.sin(h)
  const l = (L + 0.3963377774 * A + 0.2158037573 * B) ** 3
  const m = (L - 0.1055613458 * A - 0.0638541728 * B) ** 3
  const s = (L - 0.0894841775 * A - 1.291485548 * B) ** 3
  const R = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s
  const G = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s
  const Bl = -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s
  const clip = (v: number): number => Math.round(gam(Math.max(0, Math.min(1, v))))
  return [clip(R), clip(G), clip(Bl)]
}

/**
 * Ink variant of a data colour for a light background (08 §2.3.3): same chroma and hue in OKLCH, L
 * lowered in steps of 0.01 until the colour reaches `target` against the background.
 */
export function ink(hex: string, bg: string, target = 3.2): string {
  const back = hexRgb(bg)
  const [L, C, h] = toOklch(hexRgb(hex))
  for (let k = 0; k <= 100; k++) {
    const c = fromOklch([L - 0.01 * k, C, h])
    if (contrast(c, back) >= target) return rgbHex(c)
  }
  return rgbHex(fromOklch([0, 0, 0]))
}

/** Mono on a light background: the steps keep their order of lightness, mapped onto the dark half. */
export function inkMono(hex: string, bg: string, target = 3.2): string {
  const [L] = toOklch(hexRgb(hex))
  const top = toOklch(hexRgb(ink('#FFFFFF', bg, target)))[0]
  // white → the lightest grey that still reads, black-ish greys → near black
  const l = 0.18 + (top - 0.18) * (1 - (1 - L) / 0.6)
  return rgbHex(fromOklch([Math.max(0.18, Math.min(top, l)), 0, 0]))
}

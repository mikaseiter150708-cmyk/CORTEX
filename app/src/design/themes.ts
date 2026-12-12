// Themes and palettes (08 §2.2, §2.3; spec/14 §4): the names the interface shows and the keys the
// tokens are selected by (`:root[data-theme=…]`, `:root[data-palette=…]`). The colours live only in
// the CSS token files (tokens.css, themes.css, palettes-ink.css).

export const THEMES = [
  { key: 'original', name: 'Original', light: false, note: 'Pure black' },
  { key: 'graphite', name: 'Graphite', light: false, note: 'Soft charcoal' },
  { key: 'pine', name: 'Pine', light: false, note: 'Near-black fir green' },
  { key: 'ember', name: 'Ember', light: false, note: 'Glowing coal' },
  { key: 'paper', name: 'Paper', light: true, note: 'Light, ink on paper' },
  { key: 'high-contrast', name: 'High Contrast', light: false, note: 'Strong lines, no glow' },
  { key: 'blueprint', name: 'Blueprint', light: true, note: 'Technical poster, orange accent' },
  { key: 'crt', name: 'CRT', light: false, note: 'Tube screen, phosphor text' },
] as const

export type ThemeKey = (typeof THEMES)[number]['key']

/** The seven palettes in the order of the VIEW drawer (08 §2.3.1); `violet-nebula` is "Default". */
export const PALETTES = [
  { key: 'violet-nebula', name: 'Default' },
  { key: 'lava', name: 'Lava' },
  { key: 'ocean', name: 'Ocean' },
  { key: 'forest', name: 'Forest' },
  { key: 'aurora', name: 'Aurora' },
  { key: 'mono', name: 'Mono' },
  { key: 'sunset', name: 'Sunset' },
] as const

export type PaletteKey = (typeof PALETTES)[number]['key']

export { COLOUR_BLIND } from './palettes'

/**
 * Tokens every theme must set itself (08 §2.2: themes change surfaces, lines, text and the particle
 * mixing; plus the post effects of CRT and the accent tokens). A test checks each theme block for all.
 */
export const THEMED_TOKENS = [
  'color-scheme',
  '--bg',
  '--panel',
  '--panel-raised',
  '--scrim',
  '--hover-bg',
  '--press-bg',
  '--selected-bg',
  '--line',
  '--line-soft',
  '--line-strong',
  '--line-control',
  '--line-focus',
  '--focus-w',
  '--text',
  '--text-2',
  '--text-label',
  '--text-3',
  '--text-inverse',
  '--active-bg',
  '--active-fg',
  '--human',
  '--data-dim',
  '--watermark',
  '--search-gradient',
  '--selection-bg',
  '--selection-fg',
  '--scroll-thumb',
  '--scroll-thumb-hover',
  '--text-glow',
  '--particle-blend',
  '--glow-strength',
  '--grain-strength',
  '--crt-scanlines',
  '--crt-curvature',
  '--crt-flicker',
  '--crt-fringe',
] as const

export function isTheme(v: unknown): v is ThemeKey {
  return THEMES.some((t) => t.key === v)
}

export function isPalette(v: unknown): v is PaletteKey {
  return PALETTES.some((p) => p.key === v)
}

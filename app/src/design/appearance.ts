// Theme and palette on the page (08 §2.2, §2.3): `:root[data-theme]` and `:root[data-palette]` select
// the token blocks; the particle engine re-reads the tokens after a change (Engine.refreshTheme).
//
// Where the choice comes from: `settings.ui.view` (saved with the other view settings, VIEW drawer and
// Settings → Appearance). The sign-in window stands before the record (and so the saved settings) can
// be read; it shows the last theme this window applied, kept in localStorage as a per-device
// convenience (the theme names nothing personal). A `#theme=` / `#palette=` in the URL (tests,
// screenshots, films) wins over both and is never saved.
import { COLOUR_BLIND, isPalette, isTheme, type PaletteKey, type ThemeKey } from './themes'

export interface AppearanceChoice {
  theme: ThemeKey
  palette: PaletteKey
  /** "Follow system: Original in dark mode, Paper in light mode" (off by default) */
  followSystem: boolean
  /** "Colour-blind safe colours": a fixed 8-colour row replaces the palette */
  colourBlind: boolean
}

const KEY = 'cortex.appearance'

const hash = (): URLSearchParams =>
  typeof window === 'undefined' ? new URLSearchParams() : new URLSearchParams(window.location.hash.slice(1))

/** A theme or palette forced by the URL (tests and screenshots); null when none. */
export function forced(): { theme: ThemeKey | null; palette: PaletteKey | null } {
  const h = hash()
  const t = h.get('theme')
  const p = h.get('palette')
  return { theme: isTheme(t) ? t : null, palette: isPalette(p) ? p : null }
}

function systemLight(): boolean {
  return typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: light)').matches
}

/** The theme and palette key that apply for a choice (URL first, then "Follow system"). */
export function effective(c: AppearanceChoice): { theme: ThemeKey; palette: string } {
  const f = forced()
  // saved settings are read tolerantly: an unknown key falls back to the defaults
  const own = isTheme(c.theme) ? c.theme : 'original'
  const theme = f.theme ?? (c.followSystem ? (systemLight() ? 'paper' : 'original') : own)
  const palette =
    f.palette ?? (c.colourBlind ? COLOUR_BLIND : isPalette(c.palette) ? c.palette : 'violet-nebula')
  return { theme, palette }
}

type StartViewTransition = (update: () => void) => { finished: Promise<void> }

/**
 * Put the choice on the root element. Returns true when the theme or palette changed. `then` runs in
 * the same step as the change (the engine re-reads the tokens there), so the page and the canvas
 * switch together.
 *
 * A change of theme cross-fades for 240 ms (08 §2.2) as ONE picture: the browser keeps the old frame
 * and fades it into the new one (a view transition). The earlier per-element colour transitions let
 * the canvas switch at once while panels, fields and text followed at their own pace — a half-themed
 * frame (critic p5 item 8). Without view transitions, with Motion Off and in film mode the switch is
 * a cut in one frame.
 */
export function applyAppearance(
  c: AppearanceChoice,
  root: HTMLElement = document.documentElement,
  then?: () => void,
): boolean {
  const { theme, palette } = effective(c)
  const ds = root.dataset
  const was = ds['theme'] ?? 'original'
  if (was === theme && ds['palette'] === palette) return false
  const apply = (): void => {
    ds['theme'] = theme
    ds['palette'] = palette
    then?.()
  }
  // older WebKit (macOS before Safari 18) has no view transitions: then the switch is a cut
  const vt = root.ownerDocument as unknown as { startViewTransition?: StartViewTransition }
  const start = typeof vt.startViewTransition === 'function' ? vt.startViewTransition.bind(vt) : undefined
  const fade =
    was !== theme && ds['motion'] !== 'off' && ds['film'] === undefined && ds['theme'] !== undefined
  if (fade && start !== undefined) {
    ds['themeSwitch'] = ''
    try {
      void start(apply)
        .finished.catch(() => undefined)
        .finally(() => {
          delete ds['themeSwitch']
        })
    } catch {
      delete ds['themeSwitch']
      apply()
    }
  } else apply()
  if (forced().theme === null) {
    try {
      localStorage.setItem(KEY, JSON.stringify({ theme, palette }))
    } catch {
      // storage may be unavailable: the sign-in window then shows Original
    }
  }
  return true
}

/** At start, before anything is drawn: the URL's or the last applied theme, so the sign-in window
 *  already stands in it. */
export function applyStoredAppearance(root: HTMLElement = document.documentElement): void {
  const f = forced()
  let theme: string | null = f.theme
  let palette: string | null = f.palette
  if (theme === null || palette === null) {
    try {
      const v = JSON.parse(localStorage.getItem(KEY) ?? 'null') as {
        theme?: unknown
        palette?: unknown
      } | null
      if (theme === null && isTheme(v?.theme)) theme = v.theme
      if (palette === null && (isPalette(v?.palette) || v?.palette === COLOUR_BLIND)) palette = v.palette
    } catch {
      // nothing stored
    }
  }
  root.dataset['theme'] = theme ?? 'original'
  root.dataset['palette'] = palette ?? 'violet-nebula'
}

/** Calls `f` when macOS switches between light and dark (only matters with "Follow system"). */
export function onSystemScheme(f: () => void): () => void {
  const mq = window.matchMedia('(prefers-color-scheme: light)')
  mq.addEventListener('change', f)
  return () => {
    mq.removeEventListener('change', f)
  }
}

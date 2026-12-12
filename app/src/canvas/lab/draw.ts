// Pure helpers of LabLines.tsx: the counter's words, how much of the cut share is shown while the cut
// threads leave, and the stroke of each curve class from the theme's tokens (tokens only, 08 §2).
import { sentenceCount } from '../../lib/format'
import { CLS, type LabMark, type LabOverlay } from './names'

/** `8,214 CANDIDATES · CUT 71 %` (13 §2.3). */
export function counterText(examined: number, cutPct: number): string {
  return `${sentenceCount(examined)} CANDIDATES · CUT ${pct(cutPct)} %`
}

/** A share in percent, whole unless rounding would hide that something was kept or cut. */
export function pct(p: number): string {
  const r = Math.round(p)
  if ((r === 100 && p < 100) || (r === 0 && p > 0)) return p.toFixed(2)
  return String(r)
}

/** The cut share at animation time `t`: the share of cut threads gone so far times the run's share,
 *  so it ends exactly on the run's number (13 test 14). */
export function cutShown(cutPct: number, t: number, o: Pick<LabOverlay, 'cls' | 'at'>): number {
  let cut = 0
  let gone = 0
  for (let k = 0; k < o.cls.length; k++) {
    if (o.cls[k] !== CLS.cut) continue
    cut++
    if (t >= (o.at[k] ?? 0)) gone++
  }
  return cut === 0 ? cutPct : (cutPct * gone) / cut
}

export interface Stroke {
  color: string
  alpha: number
  width: number
  dash: number[]
  glow: number
}

const tok = (css: Pick<CSSStyleDeclaration, 'getPropertyValue'>, name: string, d: string): string =>
  css.getPropertyValue(name).trim() || d

/** The theme's text colour (every theme defines it; `white` only before any style is read). */
export const inkOf = (css: Pick<CSSStyleDeclaration, 'getPropertyValue'>): string =>
  tok(css, '--text', 'white')

/** The stroke of a curve class. Candidates' threads warm white/gold of the palette, the tree's branches
 *  muted green (`--data-green`, 13 §3), axes and rings the hairline token. */
export function curveStyle(cls: number, css: Pick<CSSStyleDeclaration, 'getPropertyValue'>): Stroke {
  const text = inkOf(css)
  const line = tok(css, '--line-strong', text)
  const green = tok(css, '--data-green', text)
  const warm = tok(css, '--data-2', text)
  switch (cls) {
    case CLS.cut:
      return { color: warm, alpha: 0.07, width: 0.5, dash: [], glow: 0 }
    case CLS.kept:
      return { color: warm, alpha: 0.55, width: 0.8, dash: [], glow: 0 }
    case CLS.hot:
      return { color: text, alpha: 0.95, width: 1.6, dash: [], glow: 8 }
    case CLS.feed:
      return { color: text, alpha: 0.16, width: 0.6, dash: [], glow: 0 }
    case CLS.branch:
      return { color: green, alpha: 0.22, width: 0.5, dash: [], glow: 0 }
    case CLS.model:
      return { color: text, alpha: 0.95, width: 1.5, dash: [], glow: 0 }
    case CLS.dashed:
      return { color: line, alpha: 1, width: 1, dash: [3, 3], glow: 0 }
    default:
      return { color: line, alpha: 0.7, width: 1, dash: [], glow: 0 }
  }
}

/** A mark's own colour (data colour index), if it has one. */
export function markStyle(m: LabMark): Record<string, string> | undefined {
  return m.color === undefined ? undefined : { color: `var(--data-${String(m.color)})` }
}

/** The animation time of the view: engine seconds since its overlay arrived, by motion mode. */
export function viewTime(simTime: number, since: number, motion: 'full' | 'calm' | 'off'): number {
  if (motion === 'off') return 1e9
  const t = Math.max(0, simTime - since)
  return motion === 'calm' ? t * 2 : t
}

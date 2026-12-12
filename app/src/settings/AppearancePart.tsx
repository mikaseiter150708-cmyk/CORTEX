// Settings → Appearance (08 §5.31, §2.2, §2.3; spec/14 §4): theme, data colours, "Colour-blind safe
// colours", "Follow system", motion. Everything is saved with the other view settings
// (`settings.ui.view`) and acts at once on the page and the particles (canvas/CanvasView.tsx applyView).
import type { KeyboardEvent, ReactElement } from 'react'
import { useViz } from '../canvas/vizStore'
import { PALETTES, THEMES, type PaletteKey, type ThemeKey } from '../design/themes'
import { Toggle } from '../design/Toggle'
import a from './appearance.module.css'
import s from './settings.module.css'
import x from './security.module.css'

const MOTION: ['full' | 'calm' | 'off', string][] = [
  ['full', 'Full'],
  ['calm', 'Calm'],
  ['off', 'Off'],
]

/** Arrow keys move the choice inside a radio group (as the segment buttons of 08 §3.2). */
function arrows<T>(list: readonly T[], at: number, pick: (v: T) => void, cols = 1) {
  return (e: KeyboardEvent): void => {
    const step =
      e.key === 'ArrowRight'
        ? 1
        : e.key === 'ArrowLeft'
          ? -1
          : e.key === 'ArrowDown'
            ? cols
            : e.key === 'ArrowUp'
              ? -cols
              : 0
    if (step === 0) return
    e.preventDefault()
    const next = list[(at + step + list.length) % list.length]
    if (next !== undefined) pick(next)
    // the focus follows the choice
    const group = (e.currentTarget as HTMLElement).parentElement
    window.requestAnimationFrame(() => {
      group?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus()
    })
  }
}

function ThemeCard({
  t,
  on,
  onPick,
  onKey,
}: {
  t: (typeof THEMES)[number]
  on: boolean
  onPick: () => void
  onKey: (e: KeyboardEvent) => void
}): ReactElement {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={on}
      tabIndex={on ? 0 : -1}
      className={a.card}
      onClick={onPick}
      onKeyDown={onKey}
    >
      {/* the preview stands in the theme's own tokens */}
      <span className={a.preview} data-theme-preview={t.key} aria-hidden="true">
        <span className={a.pvHead}>
          <i className={a.pvLabel} />
          <i className={a.pvActive} />
        </span>
        <span className={a.pvDots}>
          {[0, 1, 2, 3, 4, 5].map((i) => (
            <i key={i} style={{ background: `var(--data-${String(i)})` }} />
          ))}
        </span>
        <span className={a.pvText}>Aa</span>
      </span>
      <span className={a.cardName}>{t.name}</span>
      <span className={a.cardNote}>{t.note}</span>
    </button>
  )
}

export function AppearancePart(): ReactElement {
  const view = useViz((st) => st.view)
  const setView = useViz((st) => st.setView)
  const motion = useViz((st) => st.motion)
  const setMotion = useViz((st) => st.setMotion)
  const themeAt = Math.max(
    0,
    THEMES.findIndex((t) => t.key === view.theme),
  )
  const paletteAt = Math.max(
    0,
    PALETTES.findIndex((p) => p.key === view.palette),
  )
  const pickTheme = (k: ThemeKey): void => {
    setView({ theme: k })
  }
  const pickPalette = (k: PaletteKey): void => {
    setView({ palette: k })
  }
  return (
    <>
      <section className={s.section} aria-label="Theme">
        <div className={s.sectionHead}>
          <h2 className="label">Theme</h2>
          <span className={s.note}>settings.ui.view · the particles follow</span>
        </div>
        <div className={a.cards} role="radiogroup" aria-label="Theme">
          {THEMES.map((t, i) => (
            <ThemeCard
              key={t.key}
              t={t}
              on={!view.followSystem && i === themeAt}
              onPick={() => {
                pickTheme(t.key)
              }}
              onKey={arrows(
                THEMES.map((x) => x.key),
                themeAt,
                pickTheme,
                4,
              )}
            />
          ))}
        </div>
        <div className={x.rows}>
          <Toggle
            label="Follow system: Original in dark mode, Paper in light mode"
            checked={view.followSystem}
            onChange={(v) => {
              setView({ followSystem: v })
            }}
          />
        </div>
      </section>
      <section className={s.section} aria-label="Data colours">
        <div className={s.sectionHead}>
          <h2 className="label">Data colours</h2>
          <span className={s.note}>light themes darken them to ink</span>
        </div>
        <div className={a.palettes} role="radiogroup" aria-label="Data colours">
          {PALETTES.map((p, i) => (
            <button
              key={p.key}
              type="button"
              role="radio"
              aria-checked={!view.colourBlind && i === paletteAt}
              tabIndex={i === paletteAt ? 0 : -1}
              disabled={view.colourBlind}
              className={a.paletteRow}
              onClick={() => {
                pickPalette(p.key)
              }}
              onKeyDown={arrows(
                PALETTES.map((y) => y.key),
                paletteAt,
                pickPalette,
              )}
            >
              <span>{p.name}</span>
              <span className={a.strip} data-palette={p.key} aria-hidden="true">
                {Array.from({ length: 12 }, (_, k) => (
                  <i key={k} style={{ background: `var(--data-${String(k)})` }} />
                ))}
              </span>
            </button>
          ))}
        </div>
        <div className={x.rows}>
          <Toggle
            label="Colour-blind safe colours"
            checked={view.colourBlind}
            hint="A fixed row of eight colours that stay apart for every kind of colour vision"
            onChange={(v) => {
              setView({ colourBlind: v })
            }}
          />
        </div>
      </section>
      <section className={s.section} aria-label="Motion">
        <div className={s.sectionHead}>
          <h2 className="label">Motion</h2>
          <span className={s.note}>Calm and Off: CRT without flicker and curvature</span>
        </div>
        <div className={x.segRow}>
          <span>Motion</span>
          <div className={x.seg} role="radiogroup" aria-label="Motion">
            {MOTION.map(([v, label], i) => (
              <button
                key={v}
                type="button"
                role="radio"
                aria-checked={motion === v}
                tabIndex={motion === v ? 0 : -1}
                onClick={() => {
                  setMotion(v)
                }}
                onKeyDown={arrows(
                  MOTION.map(([m]) => m),
                  i,
                  setMotion,
                )}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
      </section>
    </>
  )
}

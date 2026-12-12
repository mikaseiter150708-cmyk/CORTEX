// Themes and palettes (08 §2.2, §2.3; spec/14 §4, tests 13 and 15): every theme sets every themed
// token, the contrasts 08 demands hold, the ink variants match the spec's reference values, the
// generated ink file is current, and the particle engine gets a LUT row and a look for each theme.
import { describe, expect, it } from 'vitest'
import { COLOR, crtFor, paletteRowFrom, parseColor, themeLookFrom } from '../canvas/engine/palette'
import { contrast, hexRgb, ink, over, parseToken, type Rgb } from './colour'
import { inkCss, inkPalette } from './inkCss'
import { COLOUR_BLIND, INK, PALETTE_HEX } from './palettes'
import { PALETTES, THEMED_TOKENS, THEMES, type ThemeKey } from './themes'

// the files as they are on disk (`?raw` gives nothing for CSS under vitest); the types of node are not
// part of this project, so fs is reached through a dynamic import
const FS = 'node:fs'
const fs = (await import(/* @vite-ignore */ FS)) as {
  readFileSync: (p: URL, enc: 'utf8') => string
  writeFileSync: (p: URL, s: string) => void
}
const read = (f: string): string => fs.readFileSync(new URL(f, import.meta.url), 'utf8')
const tokensFile = read('./tokens.css')
const themesFile = read('./themes.css')
const inkFile = read('./palettes-ink.css')
const licence = read('../../public/licenses/OFL-PressStart2P.txt')

/** Top-level rule blocks of a CSS file (at-rules and their contents are skipped). */
function blocks(css: string): { sel: string[]; vars: Map<string, string> }[] {
  const out: { sel: string[]; vars: Map<string, string> }[] = []
  const text = css.replace(/\/\*[\s\S]*?\*\//g, '')
  let i = 0
  while (i < text.length) {
    const open = text.indexOf('{', i)
    if (open < 0) break
    const head = text.slice(i, open).trim()
    // find the matching close brace
    let depth = 1
    let j = open + 1
    while (j < text.length && depth > 0) {
      if (text[j] === '{') depth++
      else if (text[j] === '}') depth--
      j++
    }
    const body = text.slice(open + 1, j - 1)
    if (!head.startsWith('@')) {
      const vars = new Map<string, string>()
      for (const decl of body.split(';')) {
        const k = decl.indexOf(':')
        if (k < 0) continue
        const name = decl.slice(0, k).trim()
        if (name.startsWith('--') || name === 'color-scheme')
          vars.set(
            name,
            decl
              .slice(k + 1)
              .trim()
              .replace(/\s+/g, ' '),
          )
      }
      out.push({ sel: head.split(',').map((x) => x.trim()), vars })
    }
    i = j
  }
  return out
}

const TOKENS = blocks(tokensFile)
const THEME_CSS = blocks(themesFile)
const INK_CSS = blocks(inkFile)
const ALL = [...TOKENS, ...THEME_CSS, ...INK_CSS]

/** Variables a selector sets, merged over every block that lists it. */
function vars(sel: string, list = ALL): Map<string, string> {
  const m = new Map<string, string>()
  for (const b of list) if (b.sel.includes(sel)) for (const [k, v] of b.vars) m.set(k, v)
  return m
}

/** What `:root` resolves to for a theme and a palette, in the order of the cascade. */
function resolved(theme: ThemeKey, palette: string): Map<string, string> {
  const m = new Map<string, string>()
  const layer = (x: Map<string, string>): void => {
    for (const [k, v] of x) m.set(k, v)
  }
  layer(vars(':root', TOKENS))
  layer(vars(`:root[data-palette='${palette}']`, TOKENS))
  layer(vars(`:root[data-theme='${theme}']`))
  layer(vars(`:root[data-theme='${theme}'][data-palette='${palette}']`))
  return m
}

const opaque = (v: string | undefined, bg: Rgb): Rgb => {
  const t = parseToken(v ?? '')
  if (t === null) throw new Error(`not a colour: ${String(v)}`)
  return over(t.rgb, t.a, bg)
}

const PALETTE_KEYS = [...PALETTES.map((p) => p.key), COLOUR_BLIND] as const

describe('every theme is a complete token set (08 §2.2)', () => {
  it('has eight themes: the six of 08 and Blueprint and CRT of spec/14', () => {
    expect(THEMES.map((t) => t.name)).toEqual([
      'Original',
      'Graphite',
      'Pine',
      'Ember',
      'Paper',
      'High Contrast',
      'Blueprint',
      'CRT',
    ])
  })

  it.each(THEMES.map((t) => t.key))('%s sets every themed token itself', (theme) => {
    const own =
      theme === 'original'
        ? vars(":root[data-theme='original']", TOKENS)
        : vars(`:root[data-theme='${theme}']`)
    const missing = THEMED_TOKENS.filter((t) => !own.has(t))
    expect(missing).toEqual([])
  })

  it('Original keeps every token it had (the default theme does not change)', () => {
    const o = vars(':root', TOKENS)
    expect(o.get('--bg')).toBe('#000000')
    expect(o.get('--text')).toBe('#ffffff')
    expect(o.get('--particle-blend')).toBe('additive')
    expect(o.get('--glow-strength')).toBe('1')
    expect(o.get('--grain-strength')).toBe('0.03')
    expect(o.get('--selection-bg')).toBe('#7b5cff')
    expect(o.get('--scroll-thumb')).toBe('rgba(255, 255, 255, 0.16)')
  })

  it('takes the values of the 08 §2.2 table', () => {
    const t = (k: ThemeKey, n: string): string | undefined => resolved(k, 'violet-nebula').get(n)
    expect(t('graphite', '--bg')).toBe('#111113')
    expect(t('pine', '--bg')).toBe('#06100c')
    expect(t('ember', '--bg')).toBe('#170a07')
    expect(t('paper', '--bg')).toBe('#f4f2ec')
    expect(t('paper', '--text')).toBe('#0b0b0c')
    expect(t('paper', '--particle-blend')).toBe('normal')
    expect(t('high-contrast', '--particle-blend')).toBe('normal')
    expect(t('high-contrast', '--focus-w')).toBe('2px')
    expect(t('high-contrast', '--line')).toBe('rgba(255, 255, 255, 0.6)')
    expect(t('ember', '--glow-strength')).toBe('0.8')
    // spec/14 §4.1, §4.2
    expect(t('blueprint', '--bg')).toBe('#f4f1ea')
    expect(t('blueprint', '--text')).toBe('#141414')
    expect(t('blueprint', '--line')).toBe('rgba(20, 20, 20, 0.85)')
    // the selected control is ink on paper (08 rule 6, D-062); orange stays the accent of hover and focus
    expect(t('blueprint', '--active-bg')).toBe('#141414')
    expect(t('crt', '--bg')).toBe('#2e3238')
  })
})

describe('contrast (08 §2.2, spec/14 test 13)', () => {
  it.each(THEMES.map((t) => t.key))('%s: text pairings ≥ 4.5:1, control lines ≥ 3:1', (theme) => {
    const m = resolved(theme, 'violet-nebula')
    const bg = hexRgb(m.get('--bg') ?? '')
    for (const t of ['--text', '--text-2', '--text-label'])
      expect(contrast(opaque(m.get(t), bg), bg), `${theme} ${t}`).toBeGreaterThanOrEqual(4.5)
    expect(
      contrast(opaque(m.get('--line-control'), bg), bg),
      `${theme} --line-control`,
    ).toBeGreaterThanOrEqual(3)
    // the selected control: its text on its fill
    const fill = opaque(m.get('--active-bg'), bg)
    expect(contrast(opaque(m.get('--active-fg'), fill), fill), `${theme} active`).toBeGreaterThanOrEqual(4.5)
    // the focus ring is a control boundary (WCAG 1.4.11)
    expect(contrast(opaque(m.get('--line-focus'), bg), bg), `${theme} focus`).toBeGreaterThanOrEqual(3)
  })

  it('High Contrast: --text-2 ≥ 7:1', () => {
    const m = resolved('high-contrast', 'violet-nebula')
    const bg = hexRgb(m.get('--bg') ?? '')
    expect(contrast(opaque(m.get('--text-2'), bg), bg)).toBeGreaterThanOrEqual(7)
  })

  it('the measured values of 08 §2.2 hold', () => {
    const at = (theme: ThemeKey, t: string): number => {
      const m = resolved(theme, 'violet-nebula')
      const bg = hexRgb(m.get('--bg') ?? '')
      return contrast(opaque(m.get(t), bg), bg)
    }
    expect(at('original', '--text')).toBeCloseTo(21, 0)
    expect(at('original', '--text-label')).toBeCloseTo(4.89, 1)
    expect(at('graphite', '--text')).toBeCloseTo(18.9, 0)
    expect(at('paper', '--text')).toBeCloseTo(17.6, 0)
  })

  it.each(THEMES.filter((t) => t.light).map((t) => t.key))(
    '%s: every data colour of every palette reads on the paper (≥ 3.2:1, graphics ≥ 3:1)',
    (theme) => {
      const bg = hexRgb(resolved(theme, 'violet-nebula').get('--bg') ?? '')
      for (const p of PALETTE_KEYS) {
        const m = resolved(theme, p)
        for (let i = 0; i < 12; i++) {
          const c = opaque(m.get(`--data-${String(i)}`), bg)
          expect(contrast(c, bg), `${theme} ${p} ${String(i)}`).toBeGreaterThanOrEqual(3.2)
        }
        // the semantic colours too: lessons, verified, machine
        for (const t of ['--lesson', '--ok', '--machine', '--unsorted'])
          expect(contrast(opaque(m.get(t), bg), bg), `${theme} ${t}`).toBeGreaterThanOrEqual(3)
      }
    },
  )

  it('dark themes: every data colour stands ≥ 3:1 on the background (Mono and Lava red excepted)', () => {
    // 08 §2.3.1: all colours ≥ 3:1 on black; Mono is told apart by lightness and shape (rule 5).
    // Lava's #D4243F (4.06:1 on black) drops below 3:1 on the lighter grey-blue of CRT and on Ember.
    const below: string[] = []
    for (const t of THEMES.filter((x) => !x.light)) {
      const bg = hexRgb(resolved(t.key, 'violet-nebula').get('--bg') ?? '')
      for (const p of PALETTES.filter((x) => x.key !== 'mono')) {
        const m = resolved(t.key, p.key)
        for (let i = 0; i < 12; i++) {
          const v = m.get(`--data-${String(i)}`) ?? ''
          if (contrast(opaque(v, bg), bg) < 3) below.push(`${t.key} ${p.key} ${v}`)
        }
      }
    }
    expect(below.every((b) => /^(crt|ember) /.test(b))).toBe(true)
    expect(below.length).toBeLessThanOrEqual(12)
  })
})

describe('ink variants for light themes (08 §2.3.3)', () => {
  // D-062: Paper's ink reaches 4.5 : 1 (08 §2.3.3 had 3.2 : 1); the references are the generator's at 4.5
  it('reproduces the reference values for Default, Lava and Forest on Paper exactly', () => {
    expect(inkPalette('violet-nebula', 'paper')).toEqual(
      '#704EF1 #C900A7 #6D6D76 #9344DC #007F20 #C6356E #6F5DCC #C42B9B #7463A3 #9C5887 #A148B9 #147C54'.split(
        ' ',
      ),
    )
    expect(inkPalette('lava', 'paper')).toEqual(
      '#D32D00 #976400 #D1007E #007C70 #D4243F #954AC8 #AE5700 #BC3D7E #776B53 #B64B28 #007A8D #856A2F'.split(
        ' ',
      ),
    )
    expect(inkPalette('forest', 'paper')).toEqual(
      '#007F20 #A55D00 #007D59 #756C50 #567800 #0C759A #B05224 #3C7864 #6F5DCC #7F6E00 #00800F #B34B62'.split(
        ' ',
      ),
    )
  })

  it('Blueprint has its own, darker variants (spec/14 §4.1)', () => {
    const bp = inkPalette('violet-nebula', 'blueprint')
    const pa = inkPalette('violet-nebula', 'paper')
    expect(bp).not.toEqual(pa)
    const bg = hexRgb(INK.blueprint?.bg ?? '')
    for (const c of bp) expect(contrast(hexRgb(c), bg)).toBeGreaterThanOrEqual(5)
  })

  it('Mono keeps its order of lightness on paper', () => {
    const src = PALETTE_HEX.mono.map((c) => hexRgb(c)[0])
    const out = inkPalette('mono', 'paper').map((c) => hexRgb(c)[0])
    src.forEach((a, i) => {
      src.forEach((b, j) => {
        if (a > b) expect(out[i] ?? 0).toBeGreaterThanOrEqual(out[j] ?? 0)
      })
    })
  })

  it('palettes-ink.css is the generator output (regenerate: CORTEX_WRITE_INK=1)', () => {
    const want = inkCss()
    const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env
    if (env?.['CORTEX_WRITE_INK'] === '1') {
      fs.writeFileSync(new URL('./palettes-ink.css', import.meta.url), want)
      return
    }
    const squash = (s: string): string => s.replace(/\/\*[\s\S]*?\*\//g, '').replace(/\s+/g, '')
    expect(squash(inkFile)).toBe(squash(want))
  })

  it('the ink helper leaves colours that already read alone', () => {
    expect(ink('#7B5CFF', '#F4F2EC')).toBe('#7B5CFF')
  })
})

describe('palette rows and looks for the particle engine (09 §1.5, §1.9)', () => {
  it.each(THEMES.flatMap((t) => PALETTE_KEYS.map((p) => [t.key, p] as const)))(
    '%s × %s: the LUT row carries the tokens',
    (theme, palette) => {
      const m = resolved(theme, palette)
      const row = paletteRowFrom((t) => m.get(t) ?? '')
      for (let i = 0; i < 12; i++) {
        const [r, g, b] = parseColor(m.get(`--data-${String(i)}`) ?? '')
        expect([...row.slice(COLOR.data(i) * 4, COLOR.data(i) * 4 + 3)]).toEqual([r, g, b])
      }
      const [tr, tg, tb] = parseColor(m.get('--text') ?? '')
      expect([...row.slice(COLOR.text * 4, COLOR.text * 4 + 3)]).toEqual([tr, tg, tb])
      const [lr, lg, lb] = parseColor(m.get('--lesson') ?? '')
      expect([...row.slice(COLOR.lesson * 4, COLOR.lesson * 4 + 3)]).toEqual([lr, lg, lb])
    },
  )

  it('Original draws exactly as before: additive, glow 1, grain 1, no CRT', () => {
    const m = resolved('original', 'violet-nebula')
    expect(themeLookFrom((t) => m.get(t) ?? '')).toEqual({
      ink: false,
      glow: 1,
      grain: 1,
      crt: [0, 0, 0, 0],
      size: 1,
    })
  })

  it('light themes and High Contrast mix normally, without bloom (09 §1.9, 14 test 13)', () => {
    for (const k of ['paper', 'blueprint', 'high-contrast'] as const) {
      const m = resolved(k, 'violet-nebula')
      const look = themeLookFrom((t) => m.get(t) ?? '')
      expect(look.ink, k).toBe(true)
      expect(look.glow, k).toBe(0)
    }
    // ink needs more area than light: the points of Paper and Blueprint are 30 % larger (D-062)
    for (const k of ['paper', 'blueprint'] as const)
      expect(themeLookFrom((t) => resolved(k, 'violet-nebula').get(t) ?? '').size, k).toBeCloseTo(1.3, 6)
    const p = resolved('paper', 'violet-nebula')
    // grain 0.8 % on paper: 0.015 × (0.016 / 0.03)
    expect(0.015 * themeLookFrom((t) => p.get(t) ?? '').grain).toBeCloseTo(0.008, 6)
  })

  it('CRT: scanlines and curvature on with Full; Calm and Off keep no flicker and no curvature (14 test 15)', () => {
    const m = resolved('crt', 'violet-nebula')
    const look = themeLookFrom((t) => m.get(t) ?? '')
    const [scan, curve, flick, fringe] = crtFor(look, 'full')
    expect(scan).toBeGreaterThan(0)
    expect(curve).toBeGreaterThan(0)
    expect(flick).toBeGreaterThan(0)
    expect(fringe).toBeGreaterThan(0)
    for (const mo of ['calm', 'off'] as const) {
      const c = crtFor(look, mo)
      expect(c[1], mo).toBe(0)
      expect(c[2], mo).toBe(0)
    }
    expect(look.ink).toBe(false)
    expect(look.glow).toBeGreaterThan(1)
  })

  it('the CRT pixel font ships with its OFL licence', () => {
    expect(licence).toContain('SIL OPEN FONT LICENSE Version 1.1')
    expect(licence).toContain('Reserved Font Name "Press Start 2P"')
    expect(themesFile).toContain("url('./fonts/PressStart2P-Regular.ttf')")
  })
})

describe('the sign-in window in CRT, Paper and Blueprint (critic p5 item 8)', () => {
  const login = read('../boot/login.module.css')
  const film = read('../boot/filmLayer.ts')
  it('CRT: the tube frame lies over the whole window and the sign-in canvas fills it (14 test 15)', () => {
    const after = [
      ...themesFile.replace(/\n/g, ' ').matchAll(/:root\[data-theme='crt'\] body::after \{[^}]*\}/g),
    ]
    expect(after.some((m) => m[0].includes('border-radius'))).toBe(true)
    expect(themesFile).toMatch(
      /:root\[data-theme='crt'\] body::before,\s*:root\[data-theme='crt'\] body::after \{[^}]*position: fixed;[^}]*inset: 0;/,
    )
    // while the start runs there is no sidebar column: the canvas (and its tube) is the window
    expect(login).toMatch(/\.startZones\.startZones \{\s*grid-template-columns: 1fr;/)
  })
  it('light themes: the welcome and the code lines are ink "over" the paper, not added light', () => {
    expect(film).toMatch(/if \(this\.ink\) gl\.blendFunc\(gl\.ONE, gl\.ONE_MINUS_SRC_ALPHA\)/)
  })
})

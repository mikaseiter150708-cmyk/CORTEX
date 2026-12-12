// "Export picture" of the table builder (08 §5.1 item 10: PNG 2×, SVG, Transparent PNG): the table as it
// stands on screen (same camera, values fully grown), headed by its question and answer, written through
// the service into the record's `exports/` folder.
import { drawCanvas, readPalette, toSvg } from './draw'
import type { Form, Scale, Table } from './model'
import { buildScene, project, type Cam } from './scene'

export interface OnScreen {
  table: Table
  form: Form
  scale: Scale
  smoothing: number
  cam: Cam
  w: number
  h: number
}

/** What the stage shows now (set by the stage, read by the exports). */
export const onScreen: { current: OnScreen | null } = { current: null }

export type PictureKind = 'png' | 'svg' | 'png-transparent'

const HEAD = 48

function projected(s: OnScreen): ReturnType<typeof project> {
  const sc = buildScene({
    table: s.table,
    form: s.form,
    scale: s.scale,
    smoothing: s.smoothing,
    w: s.w,
    h: s.h,
    grow: 1,
    fade: 1,
  })
  return project(sc, s.cam, s.w, s.h)
}

/** The SVG text of the picture on screen. */
export function svgOf(s: OnScreen, transparent = false): string {
  return toSvg(projected(s), readPalette(), {
    background: !transparent,
    title: s.table.question,
    caption: s.table.answer,
  })
}

/** A PNG of the picture on screen at `scale` (2 = PNG 2×). */
export async function pngOf(s: OnScreen, scale = 2, transparent = false): Promise<Blob> {
  const pal = readPalette()
  const pr = projected(s)
  const c = document.createElement('canvas')
  c.width = Math.round(s.w * scale)
  c.height = Math.round((s.h + HEAD) * scale)
  const ctx = c.getContext('2d')
  if (ctx === null) throw new Error('no 2D context')
  ctx.scale(scale, scale)
  if (!transparent) {
    ctx.fillStyle = pal.bg
    ctx.fillRect(0, 0, s.w, s.h + HEAD)
  }
  ctx.textBaseline = 'alphabetic'
  ctx.fillStyle = pal.text2
  ctx.font = `12px ${pal.fontUi}`
  ctx.fillText(s.table.question, 16, 16)
  ctx.fillStyle = pal.text
  ctx.font = `13px ${pal.fontUi}`
  ctx.fillText(s.table.answer, 16, 36)
  ctx.translate(0, HEAD)
  drawCanvas(ctx, pr, pal, { background: false, clear: false })
  return new Promise((resolve, reject) => {
    c.toBlob((b) => {
      if (b === null) reject(new Error('the picture could not be made'))
      else resolve(b)
    }, 'image/png')
  })
}

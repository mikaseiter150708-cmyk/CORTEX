// Birth sparks (09 §9.2): every imported entry is a spark that flies from its source — a mono glyph
// in a boxed label at the screen edge — across the screen on a cubic Bézier and lands on its slot
// with a flash (3× → 1 in 300 ms). At most ~600 sparks/s; one spark then stands for several entries,
// counters stay exact. Drawn on a 2D overlay, timed on the engine clock (frame-exact in film mode).
import { useEffect, useMemo, useRef, type ReactElement } from 'react'
import { project } from './engine/math'
import { useViz } from './vizStore'
import { vizIndex } from './vizIndex'
import s from './canvas.module.css'

/** Own mono glyphs per source kind (no foreign logos, Grundlage §0). */
const GLYPH: Record<string, string> = {
  claude_code: 'CC',
  chatgpt_export: 'GPT',
  claude_export: 'CL',
  gemini_takeout: 'GEM',
  codex_cli: 'CDX',
  markdown_vault: 'MD',
  quick_capture: 'QC',
  apple_notes: 'AN',
  whatsapp: 'WA',
  kindle: 'KDL',
  voice_memos: 'VM',
}

export interface SparkPlan {
  /** engine time the delays count from */
  t0: number
  oids: Int32Array
  arrive: Float32Array // seconds after t0
  dur: Float32Array
}

export const sparkState: { plan: SparkPlan | null } = { plan: null }

export function glyphFor(kind: string | null | undefined): string {
  return GLYPH[kind ?? ''] ?? (kind ?? '?').slice(0, 3).toUpperCase()
}

const NO_SOURCES: { id: string; kind: string | null; label: string }[] = []

export function Sparks(): ReactElement | null {
  const on = useViz((st) => st.birthCounts !== null)
  const sources = useViz((st) => st.meta?.sources ?? NO_SOURCES)
  const ref = useRef<HTMLCanvasElement>(null)
  const boxes = useRef<(HTMLDivElement | null)[]>([])
  // one box per source kind (two Claude Code sources share "CC"); sources map onto their kind's box
  const kinds = useMemo(() => [...new Set(sources.map((x) => glyphFor(x.kind)))], [sources])
  const boxOf = useMemo(() => sources.map((x) => kinds.indexOf(glyphFor(x.kind))), [sources, kinds])

  useEffect(() => {
    const e = vizIndex.engine
    const c = ref.current
    if (!on || e === null || c === null) return undefined
    const g = c.getContext('2d')
    if (g === null) return undefined
    const cs = getComputedStyle(c)
    const colors = Array.from({ length: 12 }, (_, i) => cs.getPropertyValue(`--data-${String(i)}`).trim())
    const fallback = cs.getPropertyValue('--text').trim()
    const draw = (): void => {
      const plan = sparkState.plan
      const w = c.clientWidth
      const h = c.clientHeight
      const dpr = window.devicePixelRatio || 1
      if (c.width !== Math.round(w * dpr)) c.width = Math.round(w * dpr)
      if (c.height !== Math.round(h * dpr)) c.height = Math.round(h * dpr)
      g.setTransform(dpr, 0, 0, dpr, 0, 0)
      g.clearRect(0, 0, w, h)
      const l = vizIndex.layout
      if (plan === null || l === null) return
      const tau = e.simTime - plan.t0
      // source anchors: the glyph boxes at the screen edges
      const cr = c.getBoundingClientRect()
      const anchors = boxes.current.slice(0, kinds.length).map((b) => {
        if (b === null) return [0, h / 2] as [number, number]
        const r = b.getBoundingClientRect()
        return [r.left - cr.left + r.width / 2, r.top - cr.top + r.height / 2] as [number, number]
      })
      g.globalCompositeOperation = 'lighter'
      for (let k = 0; k < plan.oids.length; k++) {
        const arrive = plan.arrive[k] ?? 0
        const dur = plan.dur[k] ?? 1
        const u = (tau - (arrive - dur)) / dur
        if (u < 0 || tau > arrive + 0.3) continue
        const oid = plan.oids[k] ?? 0
        const src = vizIndex.source[oid] ?? 0
        const a = anchors[boxOf[src] ?? 0] ?? [0, h / 2]
        const q = project(e.camera.viewProj, [
          l.target[oid * 4] ?? 0,
          l.target[oid * 4 + 1] ?? 0,
          l.target[oid * 4 + 2] ?? 0,
        ])
        if (q[3] <= 0) continue
        const tx = ((q[0] / q[3]) * 0.5 + 0.5) * w
        const ty = (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * h
        // only sparks that land where one can see them (critic: arcs off-screen to the cord tip)
        if (tx < 8 || tx > w - 8 || ty < 8 || ty > h - 8) continue
        const col = colors[src % 12] ?? fallback
        if (u >= 1) {
          // arrival flash: 3× → 1 in 300 ms
          const f = 1 - (tau - arrive) / 0.3
          g.globalAlpha = Math.max(0, f) * 0.9
          g.fillStyle = col
          g.beginPath()
          g.arc(tx, ty, 1.2 + 2.4 * f, 0, Math.PI * 2)
          g.fill()
          continue
        }
        // cubic Bézier: out of the box towards the middle, then down onto the slot
        // each spark its own arc (critic round 5: sparks ran on a few identical rails per glyph)
        const j1 = (((oid * 2654435761) >>> 0) / 4294967296 - 0.5) * 2
        const j2 = (((oid * 1597334677) >>> 0) / 4294967296 - 0.5) * 2
        const p1x = a[0] + (w / 2 - a[0]) * (0.45 + 0.2 * j1)
        const p1y = a[1] - h * (0.12 + 0.1 * j2)
        const p2x = tx + (a[0] < w / 2 ? -1 : 1) * w * (0.06 + 0.05 * j2)
        const p2y = ty - h * (0.1 + 0.08 * j1)
        const bez = (v: number): [number, number] => {
          const m = 1 - v
          return [
            m * m * m * a[0] + 3 * m * m * v * p1x + 3 * m * v * v * p2x + v * v * v * tx,
            m * m * m * a[1] + 3 * m * m * v * p1y + 3 * m * v * v * p2y + v * v * v * ty,
          ]
        }
        const e2 = u * u * (3 - 2 * u)
        const [x, y] = bez(e2)
        const [px, py] = bez(Math.max(0, e2 - 0.05))
        g.globalAlpha = 0.35
        g.strokeStyle = col
        g.lineWidth = 1
        g.beginPath()
        g.moveTo(px, py)
        g.lineTo(x, y)
        g.stroke()
        g.globalAlpha = 0.95
        g.fillStyle = col
        g.beginPath()
        g.arc(x, y, 1.3, 0, Math.PI * 2)
        g.fill()
      }
      g.globalAlpha = 1
      g.globalCompositeOperation = 'source-over'
    }
    e.frameListeners.add(draw)
    return () => {
      e.frameListeners.delete(draw)
      g.clearRect(0, 0, c.width, c.height)
    }
  }, [on, kinds, boxOf])

  if (!on) return null
  return (
    <>
      <canvas ref={ref} className={s.sparks} aria-hidden="true" />
      <div className={s.sparkSources} aria-hidden="true">
        {kinds.map((glyph, i) => (
          <div
            key={glyph}
            ref={(el) => {
              boxes.current[i] = el
            }}
            className={`${s.sparkGlyph} ${i % 2 === 0 ? s.sparkLeft : s.sparkRight}`}
            style={{ top: `${String(22 + Math.floor(i / 2) * 9)}%` }}
          >
            {glyph}
          </div>
        ))}
      </div>
    </>
  )
}

// Engine lab (development and acceptance runs only): `#engine&n=100000&form=cloud|grid&auto=1`
// (`&flow=off|gentle|strong&flowMode=0…4` runs the Flow of the VIEW drawer on the synthetic forms;
// `&trails=off` turns its Trails off).
// Synthetic forms with N particles, morphing every 3 s when `auto` is set; frame stats on screen and
// on `window.__cortexStats()` for scripted measurement.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { Engine, type Layout } from './engine/Engine'
import { cloud, grid } from './labForms'
import s from './lab.module.css'

declare global {
  interface Window {
    __cortexStats?: () => unknown
    __cortexEngine?: Engine
    __cortexReady?: boolean
    __cortexMesh?: boolean
    __cortexViz?: unknown
    __cortexStore?: unknown
    __cortexStep?: (dt: number) => void | Promise<void>
    __cortexDepth?: () => number
    __cortexMemory?: () => unknown
  }
}

export function EngineLab(): ReactElement {
  const ref = useRef<HTMLCanvasElement>(null)
  const [text, setText] = useState('starting…')
  useEffect(() => {
    const canvas = ref.current
    if (canvas === null) return undefined
    const params = new URLSearchParams(window.location.hash.slice(1))
    const n = Number(params.get('n') ?? '100000')
    const auto = params.get('auto') === '1'
    const motion = params.get('motion')
    let engine: Engine
    try {
      engine = new Engine(canvas, n)
    } catch (e) {
      const msg = e instanceof Error ? e.message : 'engine failed'
      window.setTimeout(() => {
        setText(msg)
      }, 0)
      return undefined
    }
    if (motion === 'calm' || motion === 'off') engine.motion = motion
    const flow = params.get('flow')
    if (flow === 'off' || flow === 'gentle' || flow === 'strong') engine.flow = flow
    engine.flowMode = Number(params.get('flowMode') ?? '0')
    engine.trails = params.get('trails') !== 'off'
    window.__cortexEngine = engine
    window.__cortexStats = () => engine.stats()
    // GPU-synced cost per frame: k engine steps back to back, then a readback (in a morph if asked)
    window.__cortexBench = (k: number, inMorph: boolean): Promise<number> => {
      if (inMorph) {
        which = 1 - which
        engine.setLayout(forms[which] as Layout, { cause: [-1.6, 0, 0] })
      }
      // a 1-pixel readPixels waits for the GPU (gl.finish does not under ANGLE/Metal)
      const gl = engine.gl
      const px = new Uint8Array(4)
      const sync = (): void => {
        gl.bindFramebuffer(gl.FRAMEBUFFER, null)
        gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px)
      }
      sync()
      const t0 = performance.now()
      for (let i = 0; i < k; i++) engine.step(1 / 60)
      sync()
      return Promise.resolve((performance.now() - t0) / k)
    }
    const aspect = Math.max(1, canvas.clientWidth) / Math.max(1, canvas.clientHeight)
    const forms = [cloud(n), grid(n, aspect)]
    let which = params.get('form') === 'grid' ? 1 : 0
    engine.setLayout(forms[which] as Layout)
    engine.start()
    const tick = window.setInterval(() => {
      const st = engine.stats()
      setText(
        `${String(n)} pts · ${st.level} · p50 ${st.p50.toFixed(1)} ms · p95 ${st.p95.toFixed(1)} ms · max ${st.max.toFixed(1)} ms · missed ${(st.missed * 100).toFixed(1)} %`,
      )
    }, 500)
    const flip = auto
      ? window.setInterval(() => {
          which = 1 - which
          engine.setLayout(forms[which] as Layout, { cause: [-1.6, 0, 0] })
        }, 3000)
      : 0
    const onMove = (e: PointerEvent): void => {
      const r = canvas.getBoundingClientRect()
      const w = engine.worldAt(e.clientX - r.left, e.clientY - r.top)
      engine.mouse = [w[0], w[1], w[2], 0.6]
    }
    const onLeave = (): void => {
      engine.mouse = [0, 0, 0, 0]
    }
    const onClick = (e: MouseEvent): void => {
      const r = canvas.getBoundingClientRect()
      engine.shock(engine.worldAt(e.clientX - r.left, e.clientY - r.top))
    }
    canvas.addEventListener('pointermove', onMove)
    canvas.addEventListener('pointerleave', onLeave)
    canvas.addEventListener('click', onClick)
    return () => {
      window.clearInterval(tick)
      if (flip !== 0) window.clearInterval(flip)
      canvas.removeEventListener('pointermove', onMove)
      canvas.removeEventListener('pointerleave', onLeave)
      canvas.removeEventListener('click', onClick)
      engine.dispose()
    }
  }, [])
  return (
    <div className={s.lab}>
      <canvas ref={ref} className={s.canvas} aria-label="Particle engine test" />
      <div className={s.stats}>{text}</div>
    </div>
  )
}

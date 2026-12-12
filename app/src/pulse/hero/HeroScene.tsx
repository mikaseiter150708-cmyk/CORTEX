// The hero scenes of Pulse on the particle engine (12 §4, 09; owner item b7): a canvas of its own with
// an engine of its own — springs, morph flow, bloom, exposure and the motion modes of the brain — that
// shows Core, Flow, Beams, Terrain, Burst or Clock, and in "Auto" changes scene every 45 s with the
// morph. Burst lays itself over the scene at an event (new lesson, block stamped, budget reached).
// Numbers from `GET /api/p6b/pulse/hero` (polled every 5 s once the record is open, 21 §0.2); film mode
// steps this engine with the page's film clock (canvas/vizIndex.filmEngines).
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { whenRecordOpen } from '../../boot/flow'
import { Engine } from '../../canvas/engine/Engine'
import { project } from '../../canvas/engine/math'
import { vizIndex } from '../../canvas/vizIndex'
import { useViz } from '../../canvas/vizStore'
import { getJson } from '../../lib/api'
import { HERO_DEMO } from './heroDemo'
import {
  HERO_N,
  HERO_SCENES,
  autoScene,
  heroLayout,
  move,
  terrainPeaks,
  type HeroScene as Scene,
} from './particles'
import { Hero } from './scenes'
import s from '../pulse.module.css'

const POLL_MS = 5_000
const HASH =
  typeof window === 'undefined' ? new URLSearchParams() : new URLSearchParams(window.location.hash.slice(1))
/** films and the critic's stills: the seeded demo numbers (heroDemo.ts), named as such on screen */
const DEMO = HASH.has('herodemo')
const HASH_SCENE = HASH.get('hero')
/** the Auto film only: a shorter slot so one film shows every change (the app keeps 45 s, 12 §4) */
const EVERY = Number(HASH.get('heroevery') ?? '0')

const NAMES: Record<Scene | 'auto', string> = {
  auto: 'Auto',
  core: 'Core',
  flow: 'Flow',
  beams: 'Beams',
  terrain: 'Terrain',
  burst: 'Burst',
  clock: 'Clock',
}

export function HeroScene(): ReactElement {
  const ref = useRef<HTMLCanvasElement>(null)
  const labels = useRef<HTMLDivElement>(null)
  const engineRef = useRef<Engine | null>(null)
  const [hero, setHero] = useState<Hero | null>(DEMO ? HERO_DEMO : null)
  const [pick, setPick] = useState<Scene | 'auto'>(
    HASH_SCENE !== null && (HERO_SCENES as readonly string[]).includes(HASH_SCENE)
      ? (HASH_SCENE as Scene)
      : 'auto',
  )
  const [shown, setShown] = useState<Scene>('core')
  const motion = useViz((st) => st.motion)

  // the numbers: polled from the service once the record is open
  useEffect(() => {
    if (DEMO) return undefined
    let stop = false
    let since: number | null = null
    const poll = async (): Promise<void> => {
      await whenRecordOpen()
      while (!stop) {
        try {
          const q: string = since === null ? '' : `?since=${String(since)}`
          const v = await getJson(Hero, `/api/p6b/pulse/hero${q}`)
          since = v.cursor
          setHero((h) => (h === null ? v : { ...v, events: v.events.length > 0 ? v.events : h.events }))
          if (v.events.length > 0) {
            const e = engineRef.current
            if (e !== null && e.motion === 'full') e.burst([0, 0, 0])
          }
        } catch {
          // the scene keeps its last numbers; the next poll tries again
        }
        await new Promise((r) => setTimeout(r, POLL_MS))
      }
    }
    void poll()
    return () => {
      stop = true
    }
  }, [])

  // the engine: once
  useEffect(() => {
    const canvas = ref.current
    if (canvas === null) return undefined
    let e: Engine
    try {
      e = new Engine(canvas, HERO_N + 1024)
    } catch {
      return undefined
    }
    engineRef.current = e
    // the Pulse page covers the brain: its engine holds still while the scene runs (it drew 60 frames a
    // second behind the page, measured; spec 20 §2 "hidden")
    const brain = vizIndex.engine
    brain?.setHidden(true)
    e.breathing = false
    e.dof = false
    e.mouseRadius = 0
    vizIndex.filmEngines.add(e)
    window.__cortexHero = e
    if (!HASH.has('film')) e.start()
    return () => {
      vizIndex.filmEngines.delete(e)
      delete window.__cortexHero
      brain?.setHidden(document.hidden)
      engineRef.current = null
      e.dispose()
    }
  }, [])

  useEffect(() => {
    const e = engineRef.current
    if (e !== null) e.motion = motion
  }, [motion])

  // the scene: Auto every 45 s with the morph, or the one picked; moving scenes follow their targets
  useEffect(() => {
    const e = engineRef.current
    if (e === null || hero === null) return undefined
    const t0 = e.simTime
    let current: Scene | null = null
    const buf = new Float32Array(HERO_N * 4)
    const show = (sc: Scene): void => {
      const first = current === null
      current = sc
      setShown(sc)
      e.setLayout(heroLayout(sc, hero, e.simTime - t0), first ? { instant: true } : {})
      // the terrain is flown over slowly (12 §4); the other scenes stand
      e.camera.turning = sc === 'terrain' && e.motion !== 'off' ? 0.05 : 0
      // the clock's hands and the beams stand straight: little idle drift there
      e.restScale = sc === 'clock' ? 0.15 : sc === 'beams' ? 0.4 : 1
      if (sc === 'burst' && e.motion === 'full') e.burst([0, 0, 0])
    }
    const tick = (): void => {
      const t = e.simTime - t0
      const want =
        pick === 'auto'
          ? autoScene(t, EVERY > 0 ? EVERY : hero.auto_seconds > 0 ? hero.auto_seconds : 45)
          : pick
      if (want !== current) show(want)
      if (current !== null && e.motion !== 'off' && current !== 'terrain' && current !== 'burst') {
        move(current, hero, t, buf)
        e.drift(buf)
      }
      // the terrain's boxed peak labels and the clock's caption follow the camera
      const box = labels.current
      if (box !== null) {
        const w = e.canvas.clientWidth
        const h = e.canvas.clientHeight
        const items = box.children
        const peaks = current === 'terrain' ? terrainPeaks(hero) : []
        for (let i = 0; i < items.length; i++) {
          const el = items[i] as HTMLElement
          const p = peaks[i]
          if (p === undefined || e.isMorphing()) {
            el.style.opacity = '0'
            continue
          }
          const c = project(e.camera.viewProj, [p.x, p.y, p.z])
          if (c[3] <= 1e-4) continue
          el.textContent = p.text
          el.style.opacity = '1'
          el.style.transform = `translate3d(${String(Math.round(((c[0] / c[3]) * 0.5 + 0.5) * w))}px, ${String(Math.round((1 - ((c[1] / c[3]) * 0.5 + 0.5)) * h) - 22)}px, 0)`
        }
      }
    }
    tick()
    e.frameListeners.add(tick)
    return () => {
      e.frameListeners.delete(tick)
    }
  }, [hero, pick])

  const now = new Date()
  const clock = `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`
  return (
    <figure className={s.heroScene} aria-label="Pulse hero scene">
      <canvas ref={ref} className={s.heroCanvas} aria-label={`Activity as particles: ${NAMES[shown]}`} />
      <div ref={labels} className={s.heroPeaks} aria-hidden="true">
        {[0, 1, 2, 3].map((i) => (
          <span key={i} className={s.heroPeak} />
        ))}
      </div>
      {shown === 'clock' && hero !== null ? (
        <span className={s.heroClock} aria-live="polite">
          {clock}
          <small>{hero.core.tokens_per_min.toLocaleString('en-US')} TOKENS / MIN</small>
        </span>
      ) : null}
      <figcaption className={s.heroBar}>
        <span className={s.heroScenes} role="group" aria-label="Scene">
          {(['auto', ...HERO_SCENES] as const).map((k) => (
            <button
              key={k}
              type="button"
              aria-pressed={pick === k}
              onClick={() => {
                setPick(k)
              }}
            >
              {NAMES[k]}
              {k === 'auto' && pick === 'auto' ? ` · ${NAMES[shown]}` : ''}
            </button>
          ))}
        </span>
        <span className={s.heroTicker} aria-live="polite">
          {DEMO ? 'Demo numbers · ' : ''}
          {hero?.events[0]?.line ?? ''}
        </span>
      </figcaption>
    </figure>
  )
}

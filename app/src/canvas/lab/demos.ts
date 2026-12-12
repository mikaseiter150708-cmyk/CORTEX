// Demo films of the phase-8 views (`cortex demo candidates|tree|scoreboard|spectrum|crt-boot`,
// `node scripts/demo.mjs <name> --record …`), on the engine clock so film mode records them
// frame-exactly: the view arrives (threads thin out, the tree grows, the fan fills), its question is
// answered, the view is turned in space (spec 16) and comes back.
import { director } from '../director/Director'
import type { Engine } from '../engine/Engine'
import { useViz } from '../vizStore'
import type { LabName } from './names'
import { useLab } from './store'
import { startCrtBoot } from '../../crt/store'
import { z } from 'zod'
import { sendJson } from '../../lib/api'

export const LAB_DEMO_SECONDS: Record<string, number> = {
  candidates: 11,
  tree: 10,
  scoreboard: 9,
  spectrum: 14,
  'crt-boot': 14,
}

/** Turn the view in space and back (spec 16): 35° to the side, tilted, then home. */
function turn(e: Engine, at: number): void {
  director.after(at, () => {
    e.camera.orbitStep(35, -20, e.simTime)
  })
  director.after(at + 2.4, () => {
    e.camera.resetToHome()
  })
}

/** Run `f` once the view's picture stands (its overlay arrived and no morph flies). */
function whenShown(form: LabName, f: () => void, tries = 300): void {
  const l = useLab.getState()
  if ((l.overlayForm === form && l.overlay !== null && !useViz.getState().morphing) || tries <= 0) f()
  else
    director.after(0.1, () => {
      whenShown(form, f, tries - 1)
    })
}

export function runLabDemo(name: string, e: Engine): boolean {
  if (!(name in LAB_DEMO_SECONDS)) return false
  if (name === 'crt-boot') {
    // the letter belongs to the CRT theme: the film shows it there (never saved, like a `#theme=`)
    document.documentElement.dataset['theme'] = 'crt'
    e.refreshTheme()
    director.after(0.3, () => {
      startCrtBoot(true)
    })
    return true
  }
  const form = name as LabName
  useLab.getState().setMultiples(false)
  // the Scoreboard's film: the marked demo council rows of a development record (the route exists
  // only in a debug service with CORTEX_DEV; anywhere else the view shows what the record has)
  const ready =
    form === 'scoreboard'
      ? sendJson(z.unknown(), '/api/lab/demo-council', {}).catch(() => null)
      : Promise.resolve(null)
  void ready.then(() => {
    show(form, e)
  })
  return true
}

function show(form: LabName, e: Engine): void {
  director.after(0.2, () => {
    useViz.getState().setForm(form)
    director.after(0.3, () => {
      whenShown(form, () => {
        if (form === 'candidates') turn(e, 4.6)
        else if (form === 'tree') turn(e, 3.4)
        else if (form === 'scoreboard') turn(e, 2.6)
        else {
          // one session's fan, its log running; then all sessions side by side
          director.after(4.2, () => {
            useLab.getState().setMultiples(true)
            useViz.getState().request?.('spectrum')
          })
          director.after(6.2, () => {
            turn(e, 0)
          })
        }
      })
    })
  })
}

// Demo films of the Range views (`node scripts/demo.mjs range-<view> --record …`), on the engine clock
// so film mode records them frame-exactly: the view arrives, its question is answered, the view is
// turned in space (spec 16) and comes back; Range zooms into a field and out again, Bridges shows a
// bridge's evidence under the pointer.
import { director } from '../director/Director'
import type { Engine } from '../engine/Engine'
import { useViz } from '../vizStore'
import { RANGE_FORMS, type RangeName } from './names'
import { zoomTo } from './RangeLines'
import { useRange } from './store'

export const RANGE_DEMO_SECONDS: Record<string, number> = {
  'range-range': 13,
  'range-bridges': 12,
  'range-fieldtime': 10,
  'range-transfers': 10,
  'range-lineage': 10,
  // all five in turn, for the promo cut of 19 §6
  'range-tour': 16,
  // Clusters as filled bubbles with the field as colour (19 §5)
  'range-bubbles': 8,
}

/** Turn the view in space and back (spec 16): 35° to the side, tilted, then home. */
function turn(e: Engine, at: number): void {
  director.after(at, () => {
    e.camera.orbitStep(35, -22, e.simTime)
  })
  director.after(at + 2.2, () => {
    e.camera.resetToHome()
  })
}

/** Run `f` once the view's own picture stands (its overlay arrived and no morph flies): the layout
 *  waits for the service's reads, so a fixed time would act on the form before it. */
function whenShown(form: RangeName, f: () => void, tries = 200): void {
  const r = useRange.getState()
  if ((r.overlayForm === form && r.overlay !== null && !useViz.getState().morphing) || tries <= 0) f()
  else
    director.after(0.1, () => {
      whenShown(form, f, tries - 1)
    })
}

export function runRangeDemo(name: string, e: Engine): void {
  if (!(name in RANGE_DEMO_SECONDS)) return
  const v = useViz.getState()
  if (name === 'range-bubbles') {
    director.after(0.2, () => {
      useViz.getState().setSpec({ groupBy: 'field', colorBy: 'field', dims: 2 })
      useViz.getState().setForm('clusters')
    })
    director.after(4.5, () => {
      useViz.getState().setSpec({ dims: 3 })
    })
    return
  }
  if (name === 'range-tour') {
    RANGE_FORMS.forEach((f, k) => {
      director.after(0.2 + k * 3.1, () => {
        useViz.getState().setForm(f)
      })
    })
    return
  }
  const form = name.slice('range-'.length) as RangeName
  useRange.getState().setZoom(null)
  director.after(0.2, () => {
    v.setForm(form)
    director.after(0.3, () => {
      whenShown(form, () => {
        steps(form, e)
      })
    })
  })
}

/** What each view's film shows once its picture stands (times from then). */
function steps(form: RangeName, e: Engine): void {
  if (form === 'range') {
    // a click into the largest field, a look, and back out
    director.after(1.5, () => {
      const top = useRange.getState().overlay?.rects.find((r) => r.field !== undefined)
      if (top?.field !== undefined) zoomTo(top.field)
    })
    director.after(4.2, () => {
      zoomTo(null)
    })
    turn(e, 6.4)
    return
  }
  if (form === 'bridges') {
    // the pointer comes to rest on the strongest bridge: its evidence from both fields
    director.after(1.2, () => {
      const d = useRange.getState().overlay?.dots.find((x) => x.bridge === 0)
      if (d !== undefined) useViz.getState().setDemoCursor([d.x, d.y, d.z])
    })
    director.after(4.4, () => {
      useViz.getState().setDemoCursor(null)
    })
    turn(e, 5.0)
    return
  }
  turn(e, 2.0)
}

// Demo films of the views 6.10–6.17 (09 §12, `node scripts/demo.mjs answer-<view> --record …`): the
// view morphs in from the brain, holds so its answer can be read, turns in 3D to show its depth
// (spec 16: columns become cuboids, layers a drill core), comes back to the readable start view
// (key 0) and morphs on to Clusters. Seals and Quiet use the record's own time: `#now=` fixes "now".
import { useStore } from '../../lib/store'
import { director } from '../director/Director'
import type { Engine } from '../engine/Engine'
import { useViz } from '../vizStore'
import { ANSWER_B_FORMS, isAnswerB } from './names'

export const ANSWER_B_DEMO_SECONDS: Record<string, number> = {
  ...Object.fromEntries(ANSWER_B_FORMS.map((f) => [`answer-${f}`, 9.6])),
  // the watermark behind a circle view (09 §9.18) and the searchlight on a search (09 §9.17)
  'answer-watermark': 4,
  'answer-searchlight': 6.5,
}

/** Plays `answer-<view>`; false for any other name. */
export function runAnswerDemo(name: string, e: Engine): boolean {
  if (name === 'answer-watermark') {
    useViz.getState().setForm('wheel')
    return true
  }
  if (name === 'answer-searchlight') {
    // a search in an answer view: the hits light up, the light falls on the cluster holding most
    useViz.getState().setForm('strata')
    director.after(2.4, () => {
      useStore.getState().setQuery('sync')
      void useStore.getState().search('sync')
    })
    return true
  }
  const f = name.startsWith('answer-') ? name.slice(7) : ''
  if (!isAnswerB(f)) return false
  useViz.getState().setForm(f)
  director.after(3.2, () => {
    e.camera.orbitStep(38, -24, e.simTime)
  })
  director.after(5.6, () => {
    e.camera.resetToHome()
  })
  director.after(7.6, () => {
    useViz.getState().setForm('clusters')
  })
  return true
}

// Demo films of the ANSWERS 6.1–6.9 (`answer-<view>`, scripts/demo.mjs, film mode): the brain morphs
// into the view, the plain answer scrambles in, the camera turns it to show its depth (16 §1.1) and
// springs back to the readable front view; Flow's particles flow all the while. On the engine clock.
import { director } from '../director/Director'
import type { Engine } from '../engine/Engine'
import { useViz } from '../vizStore'
import { ANSWERS_A, isAnswerA } from './index'

export const ANSWER_DEMO_SECONDS: Record<string, number> = Object.fromEntries(
  ANSWERS_A.map((f) => [`answer-${f}`, 8.4]),
)

/** True when `name` was an answer demo (and it has been started). */
export function runAnswerDemo(name: string, e: Engine): boolean {
  const f = name.startsWith('answer-') ? name.slice(7) : ''
  if (!isAnswerA(f)) return false
  useViz.getState().setSpec({ dims: 3 })
  useViz.getState().setForm(f)
  director.after(3.0, () => {
    e.camera.orbitStep(38, -24, performance.now() / 1000)
  })
  director.after(5.6, () => {
    e.camera.resetToHome()
  })
  return true
}

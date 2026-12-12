// Camera acceptance (spec 16 tests 2, 3, 4, 5, 22) in headless Chrome on the film clock.
//   node scripts/camera_tests.mjs        prints JSON and exits 1 if a test fails
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const probe = `(async () => {
  const e = window.__cortexEngine, cam = e.camera, step = (s) => { for (let i = 0; i < Math.round(s * 60); i++) window.__cortexStep(1 / 60) }
  const w = e.canvas.clientWidth, h = e.canvas.clientHeight
  const proj = (p) => { const m = cam.viewProj; const x = m[0]*p[0]+m[4]*p[1]+m[8]*p[2]+m[12], y = m[1]*p[0]+m[5]*p[1]+m[9]*p[2]+m[13], q = m[3]*p[0]+m[7]*p[1]+m[11]*p[2]+m[15]; return [(x/q*0.5+0.5)*w, (1-(y/q*0.5+0.5))*h] }
  const out = {}
  step(2)
  // 2: zoom onto the point under the cursor
  const sx = w * 0.62, sy = h * 0.35, P = e.worldAt(sx, sy)
  cam.zoomAt(0.45, P, 2.4, 100); step(2)
  const q = proj(P); out.zoomCursorPx = Math.hypot(q[0] - sx, q[1] - sy)
  cam.resetToHome(); step(2)
  // 3: inertia — a flick, then standstill (yaw change < 0.0005 rad per frame); Turning off for the measurement
  const turning = cam.turning; cam.turning = 0
  cam.beginDrag(0); cam.rotateBy(-24, 0, 0.016, 0.016); cam.endDrag(0.016)
  let t = 0, last = cam.state.yaw
  for (; t < 4; t += 1 / 60) { window.__cortexStep(1 / 60); const y = cam.state.yaw; if (Math.abs(y - last) < 0.0005 && t > 0.1) break; last = y }
  out.inertiaStopS = t
  cam.turning = turning
  // 4: pitch limit and hull distance
  cam.beginDrag(0); for (let i = 0; i < 40; i++) cam.rotateBy(0, -400, 0.1 * i, 0.1); cam.endDrag(1); step(1)
  out.pitchDeg = Math.abs(cam.state.pitch) * 180 / Math.PI
  for (let i = 0; i < 60; i++) cam.zoomBy(0.5, 2.4, 2); step(2)
  out.distOverHull = cam.state.distance / cam.hull
  cam.resetToHome(); step(2)
  // 5: cube face L (lateral left) within 700 ms
  const face = [...document.querySelectorAll('[aria-label="Lateral left view"]')][0]
  face.click(); step(0.7)
  out.cubeLeftYawErrDeg = Math.abs(((cam.state.yaw % (2*Math.PI)) + 3*Math.PI) % (2*Math.PI) - Math.PI) * 180 / Math.PI
  // 22: bookmark save and restore exactly
  cam.fixedView('top'); step(1.5)
  const want = cam.goalState
  const r = await fetch('/api/camera/bookmarks', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ view: 'test', name: 'top', camera: want }) }).then(x => x.json())
  cam.resetToHome(); step(1.5)
  const list = await fetch('/api/camera/bookmarks?view=test').then(x => x.json())
  const b = list.bookmarks.find((x) => x.id === r.id)
  cam.set(b.camera); const got = cam.goalState
  out.bookmarkMaxDiff = Math.max(...['distance','yaw','pitch','fovY','panX','panY','roll'].map(k => Math.abs((got[k] ?? 0) - (want[k] ?? 0))), ...[0,1,2].map(i => Math.abs(got.target[i] - want.target[i])))
  await fetch('/api/camera/bookmarks/' + r.id, { method: 'DELETE' })
  return out
})()`

const dir = mkdtempSync(join(tmpdir(), 'cxcam-'))
const res = execFileSync('perl', ['-e', 'alarm 150; exec @ARGV', 'node', 'scripts/cdp_shot.mjs', 'http://localhost:5178/#film&motion=full', join(dir, 'c.png'),
  '--size', '1440x900', '--wait', 'window.__cortexReady===true', '--delay', '1500', '--probe', probe], { encoding: 'utf8' })
const line = res.split('\n').find((l) => l.startsWith('probe '))
const r = JSON.parse(line.slice(6))
const checks = {
  '2 zoom on the cursor < 2 px': r.zoomCursorPx < 2,
  '3 inertia stops in 1.0–1.5 s': r.inertiaStopS >= 1.0 && r.inertiaStopS <= 1.5,
  '4 pitch ≤ 89°': r.pitchDeg <= 89.0001,
  '4 never inside the hull': r.distOverHull >= 1.049,
  '5 cube L within 700 ms (±2°)': r.cubeLeftYawErrDeg <= 2,
  '22 bookmark restored exactly': r.bookmarkMaxDiff < 1e-9,
}
console.log(JSON.stringify({ measured: r, checks }, null, 1))
process.exit(Object.values(checks).every(Boolean) ? 0 : 1)

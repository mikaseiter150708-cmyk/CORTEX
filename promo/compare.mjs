#!/usr/bin/env node
// Side-by-side sheet: frames of reference videos next to ours at the same times, one row per time.
//   node promo/compare.mjs out.png --times 0.5,2,4 <ref.mp4> <ours.mp4> [<ref2.mp4> <ours2.mp4> …]
//   --step a:b:s   times from a to b every s seconds (0.2 s steps show the motion between frames)
//   --offset k     every second video (ours) is taken k seconds later than the reference (default 0)
//   --band         a portrait video shows only its middle band (where the app window sits, y 30–70 %)
// Every video of a row is scaled to the same height (540 px) and the pairs are set side by side with a
// thin grey gap; the rows stack top to bottom. Only ffmpeg (no drawtext needed).
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const args = process.argv.slice(2)
const out = args.shift()
const ti = args.indexOf('--times')
let times = (ti >= 0 ? args.splice(ti, 2)[1] : '0.5,2,4,6,7.2,9,11,13').split(',').map(Number)
const si = args.indexOf('--step')
if (si >= 0) {
  const [a, b, st] = args.splice(si, 2)[1].split(':').map(Number)
  times = []
  for (let t = a; t <= b + 1e-9; t += st) times.push(+t.toFixed(3))
}
const oi = args.indexOf('--offset')
const offset = oi >= 0 ? Number(args.splice(oi, 2)[1]) : 0
const bi = args.indexOf('--band')
const band = bi >= 0
if (band) args.splice(bi, 1)
const vids = args
if (!out || vids.length < 2) {
  console.error('usage: compare.mjs out.png [--times a,b,c] <ref.mp4> <ours.mp4> […]')
  process.exit(2)
}
const H = band ? 520 : 540
const tmp = mkdtempSync(join(tmpdir(), 'cxcompare-'))
const ff = (a) => execFileSync('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-y', ...a])
try {
  const rows = times.map((t, r) => {
    const cells = vids.map((v, k) => {
      const f = join(tmp, `c-${r}-${k}.png`)
      const crop = band ? "crop=iw:'if(gt(ih,iw),ih*0.4,ih)':0:'if(gt(ih,iw),ih*0.3,0)'," : ''
      ff(['-ss', String(t + (k % 2 === 1 ? offset : 0)), '-i', v, '-frames:v', '1', '-vf', `${crop}scale=-2:${H}:flags=lanczos,pad=iw+${k % 2 === 1 ? 24 : 6}:ih:0:0:0x303030`, f])
      return f
    })
    const f = join(tmp, `r-${r}.png`)
    ff([...cells.flatMap((c) => ['-i', c]), '-filter_complex', `${cells.map((_, k) => `[${k}:v]`).join('')}hstack=inputs=${cells.length},pad=iw:ih+6:0:0:0x303030`, f])
    return f
  })
  ff([...rows.flatMap((x) => ['-i', x]), '-filter_complex', `${rows.map((_, k) => `[${k}:v]`).join('')}vstack=inputs=${rows.length}`, out])
  console.log(`${out}: ${times.length} rows × ${vids.length} videos`)
} finally {
  rmSync(tmp, { recursive: true, force: true })
}

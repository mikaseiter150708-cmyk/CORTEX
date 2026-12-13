#!/usr/bin/env node
// Motion of a window + quote film, measured as in CORTEX_Promo_Referenzen/STIL_ANALYSE.md: the mean
// frame-to-frame difference (scale 360 px wide, tblend difference, signalstats YAVG) and the share of
// still frames (YAVG < 0.15), for the whole frame and inside the app band only (the window's place in a
// 9:16 film: its sidecar's `band`, else the template's measured box).
//   node promo/bandmotion.mjs <video.mp4> [more.mp4 …]
import { existsSync, readFileSync } from 'node:fs'
import { basename } from 'node:path'
import { ffmpegLog, probe } from './lib/ff.mjs'
import { bandBox } from './lib/windowquote.mjs'

function diffs(video, crop) {
  const vf = `${crop ? `crop=${crop},` : ''}scale=360:-2,tblend=all_mode=difference,signalstats,metadata=print:key=lavfi.signalstats.YAVG`
  const log = ffmpegLog(['-i', video, '-map', '0:v:0', '-vf', vf, '-an', '-f', 'null', '-'])
  return [...log.matchAll(/lavfi\.signalstats\.YAVG=([\d.]+)/g)].map((m) => Number(m[1]))
}

const stats = (d) => ({ mean: d.reduce((a, b) => a + b, 0) / Math.max(1, d.length), still: d.filter((x) => x < 0.15).length / Math.max(1, d.length), n: d.length })

for (const v of process.argv.slice(2)) {
  const side = v.replace(/\.mp4$/, '.json')
  const meta = existsSync(side) ? JSON.parse(readFileSync(side, 'utf8')) : null
  const s = probe(v).streams.find((x) => x.codec_type === 'video')
  const portrait = s.height > s.width
  const b = meta?.band ?? (portrait ? bandBox('9x16') : null)
  const whole = stats(diffs(v))
  const band = b ? stats(diffs(v, `${b.w}:${b.h}:${b.x}:${b.y}`)) : null
  console.log(
    `${basename(v).padEnd(34)} whole ${whole.mean.toFixed(3)} (${(whole.still * 100).toFixed(1)} % still)` +
      (band ? `   band ${band.mean.toFixed(3)} (${(band.still * 100).toFixed(1)} % still)` : '') +
      `   ${whole.n} frames`,
  )
}

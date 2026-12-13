#!/usr/bin/env node
// How much a video moves, measured as in the reference analysis (STIL_ANALYSE.md, "too still"):
// every frame scaled to 360 px wide, the absolute difference to the frame before (tblend difference),
// its mean luma (signalstats YAVG, 0–255). Prints the mean over all frames and the share of "still"
// frames (YAVG under 0.15).
//   node promo/motion.mjs <video.mp4> […]   (--json for one JSON object per video)
import { execFileSync } from 'node:child_process'
import { basename } from 'node:path'
import { pathToFileURL } from 'node:url'

export const STILL = 0.15

/** Per-frame YAVG of the frame difference, and its summary. */
export function motionOf(video) {
  const log = execFileSync(
    'ffmpeg',
    ['-hide_banner', '-v', 'error', '-i', video, '-map', '0:v:0', '-vf', 'scale=360:-2,tblend=all_mode=difference,signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-', '-an', '-f', 'null', '-'],
    { encoding: 'utf8', maxBuffer: 1 << 26 },
  )
  const y = [...log.matchAll(/YAVG=([\d.]+)/g)].map((m) => Number(m[1]))
  const mean = y.reduce((a, v) => a + v, 0) / Math.max(1, y.length)
  const still = y.filter((v) => v < STILL).length / Math.max(1, y.length)
  return { frames: y.length, mean: +mean.toFixed(3), still: +still.toFixed(3), perFrame: y }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2)
  const json = args.includes('--json')
  for (const v of args.filter((a) => a !== '--json')) {
    const m = motionOf(v)
    if (json) console.log(JSON.stringify({ video: basename(v), frames: m.frames, mean: m.mean, still: m.still }))
    else console.log(`${basename(v).padEnd(34)} mean frame difference ${m.mean.toFixed(3)}   still frames ${(m.still * 100).toFixed(1)} %   (${m.frames} frames)`)
  }
}

// ffmpeg / ffprobe helpers of the Promo Studio (no ffmpeg build with drawtext is needed: text is
// rendered by Chrome, ffmpeg only scales, crops, overlays, encodes and measures).
import { execFileSync, spawnSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { master, renderTrack, wav } from './music.mjs'

export function ffmpeg(args, opts = {}) {
  return execFileSync('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-y', ...args], {
    maxBuffer: 1 << 30,
    ...opts,
  })
}

/** ffmpeg's stderr of a run whose analysis filters print there (ebur128, blackdetect, …). */
export function ffmpegLog(args) {
  const r = spawnSync('ffmpeg', ['-hide_banner', '-nostats', ...args], { maxBuffer: 1 << 30, encoding: 'utf8' })
  if (r.status !== 0) throw new Error(`ffmpeg failed: ${r.stderr.slice(-600)}`)
  return r.stderr
}

export function probe(file) {
  const out = execFileSync(
    'ffprobe',
    ['-v', 'error', '-show_entries', 'stream=codec_type,codec_name,width,height,r_frame_rate,nb_frames,duration,sample_rate,channels:format=duration', '-of', 'json', file],
    { encoding: 'utf8' },
  )
  return JSON.parse(out)
}

/** Integrated loudness (LUFS), loudness range and true peak (dBTP) of a file's audio (EBU R128). */
export function loudness(file) {
  const log = ffmpegLog(['-i', file, '-map', '0:a:0', '-af', 'ebur128=peak=true:framelog=quiet', '-f', 'null', '-'])
  const sum = log.slice(log.lastIndexOf('Summary:'))
  const num = (re) => {
    const m = sum.match(re)
    return m ? Number(m[1]) : NaN
  }
  return {
    integrated: num(/I:\s+(-?[\d.]+) LUFS/),
    range: num(/LRA:\s+(-?[\d.]+) LU/),
    truePeak: num(/Peak:\s+(-?[\d.]+) dBFS/),
  }
}

/**
 * Build the mastered WAV of a track at the target loudness: render, then master with a gain that is
 * corrected from the measured loudness until it lands within ±0.2 LU of the target (at most 5 rounds).
 */
export function buildTrack(opts, outWav, target = -14) {
  const raw = renderTrack(opts)
  let gain = 1
  let lu = null
  for (let round = 0; round < 5; round++) {
    const m = master(raw.left, raw.right, gain)
    writeFileSync(outWav, wav(m.left, m.right, opts.seed))
    lu = loudness(outWav)
    if (Math.abs(lu.integrated - target) <= 0.2) break
    gain *= 10 ** ((target - lu.integrated) / 20)
  }
  return { beats: raw.beats, key: raw.key, gain: +gain.toFixed(5), loudness: lu }
}

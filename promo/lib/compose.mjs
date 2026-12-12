// Composition (spec 18 §2.4): the recorded app frames cut on the beat into the output format, the type
// layer on top, the glitch frames, the music under it, encoded as H.264 for Reels/TikTok.
//
// Framing per shot: `punch` crops the canvas from the 2x source (09 §11.2: ≤ 1.07× at zoom 1 for 9:16),
// `window` shows the whole app window centred on black with rounded corners. Motion inside a shot comes
// from the app itself (its camera, morphs, turning); the compositor only adds an optional scale kick on
// the cut (`kick`: 106 % → 100 % in 150 ms).
import { mkdirSync, writeFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { ffmpeg } from './ff.mjs'
import { launch } from './cdp.mjs'
import { SIZES } from './overlay.mjs'
import { WINDOW } from './record.mjs'

const SRC_W = WINDOW.width * WINDOW.scale
const SRC_H = WINDOW.height * WINDOW.scale

/** The window frame of a format: where the scaled app window sits (09 §11.2). */
export function windowBox(format) {
  const [W, H] = SIZES[format]
  if (format === '9x16') {
    const w = 1000
    const h = Math.round((w * SRC_H) / SRC_W / 2) * 2
    return { x: (W - w) / 2, y: Math.round((H * 0.47 - h / 2) / 2) * 2, w, h }
  }
  if (format === '16x9') return { x: 160, y: 40, w: 1600, h: 1000 }
  const w = 1000
  const h = Math.round((w * SRC_H) / SRC_W / 2) * 2
  return { x: 40, y: (H - h) / 2, w, h }
}

/** The crop of a punch shot in source pixels: the format's aspect, `zoom` ≥ 1, centred on `focus`. */
export function punchCrop(format, focus = [0.5, 0.5], zoom = 1, size = null) {
  const [W, H] = size ?? SIZES[format]
  const aspect = W / H
  let ch = SRC_H / zoom
  let cw = ch * aspect
  if (cw > SRC_W) {
    cw = SRC_W / zoom
    ch = cw / aspect
  }
  cw = Math.round(cw / 2) * 2
  ch = Math.round(ch / 2) * 2
  const x = Math.round(Math.min(SRC_W - cw, Math.max(0, focus[0] * SRC_W - cw / 2)))
  const y = Math.round(Math.min(SRC_H - ch, Math.max(0, focus[1] * SRC_H - ch / 2)))
  return { x, y, w: cw, h: ch }
}

/** The rounded-corner mask of the window frame (black outside, a hairline border), drawn by Chrome. */
async function windowMask(format, file) {
  const [W, H] = SIZES[format]
  const b = windowBox(format)
  const r = Math.round(b.w * 0.014)
  const html = file.replace(/\.png$/, '.html')
  writeFileSync(
    html,
    `<!doctype html><html><body style="margin:0;width:${W}px;height:${H}px;background:transparent;overflow:hidden">
<div style="position:absolute;left:${b.x}px;top:${b.y}px;width:${b.w}px;height:${b.h}px;border-radius:${r}px;
box-shadow:0 0 0 ${W * 2}px #000, inset 0 0 0 1px rgba(255,255,255,.14)"></div></body></html>`,
  )
  const br = await launch({ width: W, height: H })
  try {
    await br.send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false })
    await br.send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } })
    await br.send('Page.navigate', { url: pathToFileURL(html).href })
    await br.waitFor('document.readyState === "complete"')
    writeFileSync(file, await br.screenshot('png'))
  } finally {
    br.close()
  }
}

/** The filter of one shot: source frames → output frames of the format. */
export function shotFilter(format, shot) {
  const [W, H] = SIZES[format]
  // the kick: 106 % → 100 % in 150 ms, the composed frame scaled about its centre
  const kick = shot.kick ? `,scale=w='trunc(${W}*(1+0.06*max(0\\,1-n/9))/2)*2':h=-2:eval=frame:flags=lanczos,crop=${W}:${H}` : ''
  // the drift keeps a still part of the app moving, so no frame repeats: a punch pans its crop across
  // the 2x source, a window grows inside its frame by two pixels a frame
  const drift = shot.drift !== undefined && shot.drift !== 0
  if (shot.split !== undefined) {
    // split screen: top/bottom in a tall frame, left/right in a wide one, a hairline between
    const tall = H > W
    const [hw, hh] = tall ? [W, H / 2] : [W / 2, H]
    const half = (k, p) => {
      const c = punchCrop(format, p.focus ?? [0.5, 0.5], p.zoom ?? 1, [hw, hh])
      return `[${k}:v]crop=${c.w}:${c.h}:${c.x}:${c.y},scale=${hw}:${hh}:flags=lanczos[h${k}]`
    }
    const line = tall ? `drawbox=x=0:y=${hh - 2}:w=${W}:h=4:color=black@1:t=fill` : `drawbox=x=${hw - 2}:y=0:w=4:h=${H}:color=black@1:t=fill`
    return `${half(0, shot.split[0])};${half(1, shot.split[1])};[h0][h1]${tall ? 'vstack' : 'hstack'},${line}${kick}[v]`
  }
  if (shot.frame === 'window') {
    const b = windowBox(format)
    if (drift) {
      const cx = b.x + b.w / 2
      const cy = b.y + b.h / 2
      return `[0:v]split[a][b];[a]scale=${W}:${H},drawbox=x=0:y=0:w=iw:h=ih:color=black:t=fill[bg];[b]scale=w='trunc((${b.w}+2*n)/2)*2':h=-2:eval=frame:flags=lanczos[s];[bg][s]overlay=x='${cx}-w/2':y='${cy}-h/2':eval=frame[o];[o][1:v]overlay=0:0${kick}[v]`
    }
    return `[0:v]scale=${b.w}:${b.h}:flags=lanczos,pad=${W}:${H}:${b.x}:${b.y}:black${kick}[s];[s][1:v]overlay=0:0[v]`
  }
  const c = punchCrop(format, shot.focus, shot.zoom ?? 1)
  if (drift) {
    // two source pixels a frame, towards the side with more room (some answer views move their
    // particles on every second frame; the pan keeps every frame of the cut moving)
    // (one pixel a frame over a long shot, so the subject stays in the frame; always whole pixels, a
    // fraction would repeat a crop position and with it the frame; RGB first, as a 4:2:0 picture can
    // only be cropped at even pixels)
    const maxX = 2880 - c.w
    const frames = Math.max(1, (shot.to ?? 60) - (shot.from ?? 0))
    const speed = frames > 150 ? 1 : 2
    const dir = maxX - c.x >= c.x ? speed : -speed
    return `[0:v]format=rgb24,crop=${c.w}:${c.h}:'min(${maxX}\\,max(0\\,${c.x}+${dir}*n))':${c.y},scale=${W}:${H}:flags=lanczos${kick}[v]`
  }
  return `[0:v]crop=${c.w}:${c.h}:${c.x}:${c.y},scale=${W}:${H}:flags=lanczos${kick}[v]`
}

/**
 * Compose one format. `shots`: [{ from, to, src, frame, focus, zoom, kick }] in output frames, `src`
 * the first take frame; `overlayDir` holds o-%05d.png; `glitches` [{ from, frames }]; `audio` a WAV.
 */
export async function compose({ format, shots, frames, takeDir, overlayDir, glitches, audio, out, work, fps = 60, ext = 'jpg' }) {
  const [W, H] = SIZES[format]
  mkdirSync(work, { recursive: true })
  const mask = join(work, `mask-${format}.png`)
  await windowMask(format, mask)
  const list = []
  shots.forEach((s, i) => {
    const seg = join(work, `seg-${format}-${String(i).padStart(3, '0')}.mkv`)
    const second = s.split !== undefined ? Math.round(s.split[1].src * fps) : null
    ffmpeg([
      '-framerate', String(fps), '-start_number', String(s.split !== undefined ? Math.round(s.split[0].src * fps) : s.src), '-i', join(takeDir, `t-%05d.${ext}`),
      ...(second !== null ? ['-framerate', String(fps), '-start_number', String(second), '-i', join(takeDir, `t-%05d.${ext}`)] : ['-i', mask]),
      '-filter_complex', shotFilter(format, s), '-map', '[v]',
      '-frames:v', String(s.to - s.from),
      '-c:v', 'libx264rgb', '-crf', '0', '-preset', 'ultrafast', seg,
    ])
    list.push(`file '${seg}'`)
  })
  const concat = join(work, `concat-${format}.txt`)
  writeFileSync(concat, list.join('\n') + '\n')
  // the glitch: the app's picture torn into its colour channels with grain, ≤ 4 frames on a beat
  const g = glitches
    .map((x) => {
      const en = `enable='between(n\\,${x.from}\\,${x.from + x.frames - 1})'`
      return `,rgbashift=rh=-${Math.round(W * 0.012)}:bh=${Math.round(W * 0.012)}:gv=${Math.round(H * 0.004)}:${en},noise=c0s=38:c0f=t:${en}`
    })
    .join('')
  ffmpeg([
    '-f', 'concat', '-safe', '0', '-i', concat,
    '-framerate', String(fps), '-i', join(overlayDir, 'o-%05d.png'),
    '-i', audio,
    '-filter_complex',
    `[0:v]setpts=N/(${fps}*TB)[b];[1:v]setpts=N/(${fps}*TB)[o];[b][o]overlay=0:0:format=auto${g},scale=${W}:${H}:out_color_matrix=bt709:out_range=tv,format=yuv420p[v]`,
    '-map', '[v]', '-map', '2:a',
    '-frames:v', String(frames), '-t', (frames / fps).toFixed(4),
    '-c:v', 'libx264', '-profile:v', 'high', '-preset', 'medium', '-crf', '18', '-g', String(fps * 2), '-threads', '6',
    '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709', '-color_range', 'tv',
    '-r', String(fps), '-c:a', 'aac', '-b:a', '320k', '-ar', '48000',
    '-movflags', '+faststart', '-fflags', '+bitexact', '-flags:v', '+bitexact', '-map_metadata', '-1',
    out,
  ])
  for (let i = 0; i < shots.length; i++) rmSync(join(work, `seg-${format}-${String(i).padStart(3, '0')}.mkv`), { force: true })
  return out
}

/** The poster frame: frame `n` of the finished video as PNG. */
export function poster(video, n, file) {
  ffmpeg(['-i', video, '-vf', `select=eq(n\\,${n})`, '-frames:v', '1', file])
}

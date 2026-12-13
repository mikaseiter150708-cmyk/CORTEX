// Template "window + one quote" (the owner's reference TikToks, format A; measured in
// docs/reviews/phase12_ref.md): the WHOLE app window as a band on black, one small quote in curly
// quotes that stays, hard cuts through many views every 0.6–1.0 s, the wordmark once in the middle,
// no end card, a clean loop. Every picture is the real app on the invented demo record, recorded in
// one take by record.mjs; nothing here draws app content.
//
// Script keys (promo/scripts/<name>.yaml, `template: window-quote`):
//   quote: the one line (lowercase chat voice, no product name, no number)
//   music: { seed, bpm, arrangement: 'drop:N', loop: true, lufs }  → own track, N whole bars = the length
//   take:  { clock, settle, lead, window: [w, h], before: [cmd] }
//   shots: [{ beats, cmd: 'form clock' | [cmds], lead }]  one view each, back to back on the eighth grid;
//          a command "+0.9 <cmd>" runs 0.9 s after the switch
//   mark:  { beat, beats }  the wordmark "cortex", large, once (the quote steps aside meanwhile)
//   comments: { beats, step, items: [{ name, text }] }  format B ("reply to the haters", ref7): the
//          film opens with white comment cards over the window, one more every `step` beats, for
//          `beats` beats; then the quote. Invented, generic comments with initials only (no real
//          user's name or picture).
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { launch } from './cdp.mjs'
import { ffmpeg } from './ff.mjs'
import { beatsOf } from './music.mjs'
import { WINDOW } from './record.mjs'

const FONTS = resolve(import.meta.dirname, '../../app/node_modules/@fontsource/inter/files')

/** Output sizes: the portrait references (ref2–5, 9) and the landscape ones (ref6, ref8: 1664 × 1080). */
export const WQ_SIZES = { '9x16': [1080, 1920], wide: [1664, 1080] }

/**
 * Measured on the references (frames of ref8, ref9, ref6 at full size):
 * - ref9 (9:16): the window spans x 14–1067 (97.5 % of the width), y 627–1289 (34.5 % of the height),
 *   centred; a 1 px grey border, the three window buttons top left.
 * - ref8 / ref6 (1664 × 1080): the app fills the frame.
 * - the quote: centred on the window, cap height 37 px in ref8 (font ≈ 51 px = 4.7 % of the app's
 *   height), 30 px in ref9 (4.5 % of the window's height): the portrait is the landscape picture in a
 *   window. Medium weight, white, curly quotes, one line.
 */
export const MEASURED = {
  bandX: 14,
  bandWidthShare: 1052 / 1080,
  bandHeightShare: { ref9: 662 / 1920 },
  quoteEm: 0.047, // font size / height of the app picture
  markEm: 0.15, // the wordmark (ref4, ref5: about 40 % of the window's width)
  cutSeconds: [0.6, 1.0],
}

/** Where the app picture sits in a format, for a take window of `win` logical px. */
export function bandBox(format, win = [WINDOW.width, WINDOW.height]) {
  const [W, H] = WQ_SIZES[format]
  const aspect = win[0] / win[1]
  if (format === 'wide') {
    // fill the frame like ref8: as wide as the frame, centred (a take at the frame's shape fills it)
    const h = Math.min(H, Math.round(W / aspect / 2) * 2)
    return { x: 0, y: Math.round((H - h) / 4) * 2, w: W, h, chrome: false }
  }
  const w = W - 2 * MEASURED.bandX
  const h = Math.round(w / aspect / 2) * 2
  return { x: MEASURED.bandX, y: Math.round((H - h) / 4) * 2, w, h, chrome: true }
}

/** The quote's font size in a format: 4.7 % of the app picture's height (ref9), of the frame (ref8). */
export const quotePx = (format, win) => Math.round((format === 'wide' ? WQ_SIZES.wide[1] : bandBox(format, win).h) * MEASURED.quoteEm)

/**
 * The pointer's short words of a shot (cursor.mjs): `tap <button>` = the pointer glides to the button
 * and clicks it at the switch; `pick <dropdown> > <option>` = it opens the dropdown at the switch,
 * glides down its menu and chooses the option 0.5 s later (the morph starts then).
 */
export function expandPointer(cmds) {
  return cmds.flatMap((c) => {
    const m = String(c).match(/^([+-][\d.]+\s+)?(tap|pick)\s+(.*)$/)
    if (!m) return [c]
    const base = Number((m[1] ?? '0').trim())
    const t = (d) => { const v = +(base + d).toFixed(3); return v === 0 ? '' : `${v > 0 ? '+' : ''}${v} ` }
    if (m[2] === 'tap') return [`${t(-0.32)}move ${m[3]} 0.3`, `${t(0)}click`]
    const [label, opt] = m[3].split('>').map((x) => x.trim())
    return [`${t(-0.32)}move sel:${label} 0.3`, `${t(0)}menu ${label}`, `${t(0.1)}move opt:${opt} 0.32`, `${t(0.5)}choose ${opt}`]
  })
}

/**
 * A continuous pointer (`take.cursor.continuous`, cursor.mjs): it never jumps, also not across a cut.
 * So the way to a button is made in the shot BEFORE the click (after that shot's own click), on the
 * film's clock; the shot of the click starts with the pointer on the button. `tap X` becomes a glide
 * in the shot before plus a click here; `pick L > O` a glide to the dropdown before, then the menu, a
 * short glide down to O and the choice here. The first shot's way is made before the film starts.
 */
export function continuousPointer(shots, { moveAt = 0.25, moveSecs = 0.42 } = {}) {
  const out = shots.map((sh) => ({ ...sh, orig: sh.cmd, cmd: [...(Array.isArray(sh.cmd) ? sh.cmd : [sh.cmd])] }))
  out.forEach((sh, i) => {
    const k = sh.cmd.findIndex((c) => /^(tap|pick)\s/.test(String(c)))
    if (k < 0) return
    const m = String(sh.cmd[k]).match(/^(tap|pick)\s+(.*)$/)
    const [label, opt] = m[2].split('>').map((x) => x.trim())
    const target = m[1] === 'tap' ? label : `sel:${label}`
    sh.cmd.splice(k, 1, ...(m[1] === 'tap' ? ['click'] : [`menu ${label}`, `+0.1 move opt:${opt} 0.2`, `+0.55 choose ${opt}`]))
    if (i === 0) sh.cmd.push(`-0.4 move ${target} 0.01`)
    else {
      // after a menu choice (at +0.55) the way to the next button starts later and is quicker
      const afterPick = (out[i - 1].cmd ?? []).some((c) => /^\+[\d.]+ choose /.test(String(c)))
      out[i - 1].cmd.push(afterPick ? `+0.62 move ${target} 0.26` : `+${moveAt} move ${target} ${moveSecs}`)
    }
  })
  return out
}

/**
 * The timeline of a window-quote script in frames: shots back to back on the track's eighth-note grid,
 * the take events that make them (each view switched `lead` s before its shot, so the morph is over
 * when the shot starts), the quote and the wordmark, the total = the track's whole bars (a loop).
 */
export function wqTimeline(s, fps = 60) {
  if (s.take.cursor?.continuous === true && !s.continuousDone) s = { ...s, shots: continuousPointer(s.shots), continuousDone: true }
  const grid = beatsOf(s.music)
  const spb = grid.spb
  const fr = (beat) => Math.round(beat * spb * fps)
  const total = fr(grid.bars * 4)
  const lead0 = s.take.lead ?? 1.2
  // the app runs `speed` times faster than the film (the references look sped up): a shot of n film
  // frames holds n take frames, which are n * speed / fps seconds of app time
  const speed = s.take.speed ?? 1
  const gap = s.take.gap ?? 0.1
  // `take.each`: commands every shot adds (a camera push and turn, so no frame stands still), unless
  // the shot says `each: false`
  const cmdsOf = (sh) => expandPointer([...(Array.isArray(sh.cmd) ? sh.cmd : [sh.cmd]), ...(sh.each === false ? [] : (s.take.each ?? []))])
  // a command may start later (or earlier) than the switch: "+0.9 fly …" runs 0.9 s after it, "-0.3
  // move …" 0.3 s before it (the pointer travels to the button it clicks at the switch)
  const timed = (c) => {
    const m = String(c).match(/^([+-][\d.]+)\s+(.*)$/)
    return m ? { off: Number(m[1]), cmd: m[2] } : { off: 0, cmd: String(c) }
  }
  const events = []
  const shots = []
  let beat = 0
  let at = Math.max(0, ...s.shots.slice(0, 1).flatMap((sh) => cmdsOf(sh).map((c) => -timed(c).off)))
  for (const [i, sh] of s.shots.entries()) {
    if (!(sh.beats > 0) || Math.round(sh.beats * 2) !== sh.beats * 2) throw new Error(`shot ${i}: beats must be a multiple of 1/2`)
    const cmds = cmdsOf(sh).map(timed)
    for (const c of cmds) events.push({ at: +(at + c.off).toFixed(4), cmd: c.cmd })
    events.sort((a, z) => a.at - z.at)
    const lead = sh.lead ?? lead0
    const from = fr(beat)
    const to = fr(beat + sh.beats)
    shots.push({
      i,
      from,
      to,
      switchAt: Math.round((at * fps) / speed),
      src: Math.round(((at + lead) * fps) / speed),
      // what the shot shows, in the script's own words (`tap Wheel`, `form clock`)
      view: [sh.orig ?? sh.cmd].flat().filter((c) => !/^[+-][\d.]+\s/.test(String(c))).join(' · '),
    })
    // the next view is switched after this shot's last frame (and after the pointer's way to it)
    const next = s.shots[i + 1]
    const pre = next === undefined ? 0 : Math.max(0, ...cmdsOf(next).map((c) => -timed(c).off))
    at += lead + ((to - from) / fps) * speed + gap + pre
    beat += sh.beats
  }
  if (beat !== grid.bars * 4) throw new Error(`the shots fill ${beat} beats, the track has ${grid.bars * 4}`)
  const cards = []
  const quote = { style: 'quote', text: s.quote }
  // format B: the comment cards first, one more on each `step` beats; the quote starts after them
  let q0 = 0
  if (s.comments) {
    const items = s.comments.items ?? []
    const step = s.comments.step ?? 1
    for (let k = 0; k < items.length; k++) {
      const from = fr(k * step)
      const to = k + 1 < items.length ? fr((k + 1) * step) : fr(s.comments.beats)
      if (to > from) cards.push({ style: 'comments', text: items.slice(0, k + 1).map((c) => c.text).join(' / '), items: items.slice(0, k + 1), from, to })
    }
    q0 = fr(s.comments.beats)
  }
  if (s.mark) {
    const mf = fr(s.mark.beat)
    const mt = fr(s.mark.beat + s.mark.beats)
    if (mf > q0) cards.push({ ...quote, from: q0, to: mf })
    cards.push({ style: 'mark', text: 'cortex', from: mf, to: mt })
    if (mt < total) cards.push({ ...quote, from: mt, to: total })
  } else cards.push({ ...quote, from: q0, to: total })
  const beatFrames = []
  for (let k = 0; k <= grid.bars * 8; k++) beatFrames.push(fr(k / 2))
  return { fps, total, bpm: s.music.bpm, spb, grid, shots, cuts: shots.slice(1).map((x) => x.from), cards, events, speed, seconds: Math.ceil(at + 1), takeFrames: Math.ceil(((at + 1) * fps) / speed), beatFrames }
}

/** Every take frame the edit uses. */
export function wqNeeded(tl) {
  const need = new Set()
  for (const sh of tl.shots) for (let k = 0; k < sh.to - sh.from; k++) need.add(sh.src + k)
  return need
}

function page(W, H) {
  const ff = (w) => pathToFileURL(join(FONTS, `inter-latin-${w}-normal.woff2`)).href
  return `<!doctype html><html><head><meta charset="utf-8"><style>
@font-face{font-family:I;font-weight:400;src:url(${ff(400)})}
@font-face{font-family:I;font-weight:500;src:url(${ff(500)})}
@font-face{font-family:I;font-weight:700;src:url(${ff(700)})}
html,body{margin:0;width:${W}px;height:${H}px;background:transparent;overflow:hidden}
#t{position:absolute;left:0;top:0;white-space:nowrap;color:#fff;font-family:I;line-height:1}
.quote{font-weight:500;letter-spacing:-0.012em;text-shadow:0 1px 2px rgba(0,0,0,.45),0 0 14px rgba(0,0,0,.55)}
.mark{font-weight:400;letter-spacing:-0.03em;text-shadow:0 0 18px rgba(0,0,0,.35)}
.mark b{font-weight:700}
.mark span{display:inline-block}
.comments{white-space:normal;color:#161823;text-shadow:none}
.comments .c{display:flex;align-items:center;gap:.55em;background:#fff;border-radius:.62em;padding:.55em .8em .6em .6em;margin:.42em 0;box-shadow:0 .2em .9em rgba(0,0,0,.35);transform-origin:left center}
.comments .av{flex:none;width:1.9em;height:1.9em;border-radius:50%;background:#c9ccd3;color:#fff;font-weight:700;font-size:.9em;display:flex;align-items:center;justify-content:center}
.comments .h{font-size:.62em;color:#8a8b91;font-weight:500;line-height:1.25}
.comments .t{font-size:1em;font-weight:600;line-height:1.2;color:#161823}
</style></head><body><div id="t"></div>
<script>
// one state: { cls, html, px, cx, cy } → the text centred on (cx, cy); returns its tight box
window.show = async (st) => {
  await document.fonts.ready
  const t = document.getElementById('t')
  t.className = st.cls ?? ''
  t.innerHTML = st.html ?? ''
  t.style.fontSize = (st.px ?? 10) + 'px'
  if (!st.html) return null
  const r0 = t.getBoundingClientRect()
  t.style.left = (st.cx - r0.width / 2) + 'px'
  t.style.top = (st.cy - r0.height / 2) + 'px'
  const r = t.getBoundingClientRect()
  return { x0: r.left, y0: r.top, x1: r.right, y1: r.bottom }
}
</script></body></html>`
}

const esc = (x) => String(x).replace(/&/g, '&amp;').replace(/</g, '&lt;')

/** The wordmark: bold "cor", regular "tex"; its letters come in left to right over `REVEAL` frames. */
const REVEAL = 18
function markHtml(k) {
  const letters = ['cor', 'tex'].flatMap((part, p) => [...part].map((ch) => ({ ch, b: p === 0 })))
  return letters
    .map((l, i) => {
      const a = Math.max(0.22, Math.min(1, (k - i * 2.4) / 4))
      const span = `<span style="opacity:${a.toFixed(2)}">${l.ch}</span>`
      return l.b ? `<b>${span}</b>` : span
    })
    .join('')
}

/** The comment cards of format B (TikTok's white "reply to a comment" cards): an initial in a grey
 *  circle, "Reply to X's comment" small and grey, the comment in black. The newest card pops in over
 *  six frames (k = frames since it came). */
function commentsHtml(items, k, width) {
  return `<div style="width:${width}px">${items
    .map((c, i) => {
      const fresh = i === items.length - 1 ? Math.min(1, k / 6) : 1
      const sc = 0.86 + 0.14 * (1 - (1 - fresh) ** 3)
      const initial = esc(String(c.name ?? '?').trim().charAt(0).toUpperCase())
      return `<div class="c" style="opacity:${fresh.toFixed(2)};transform:scale(${sc.toFixed(3)})"><div class="av">${initial}</div><div><div class="h">Reply to ${esc(c.name)}’s comment</div><div class="t">${esc(c.text)}</div></div></div>`
    })
    .join('')}</div>`
}

/**
 * The text layer of one format: transparent PNG states, laid out as o-%05d.png (symlinks). Returns the
 * held box and font size of every card (the safe-zone and size checks use them).
 */
export async function wqOverlay({ format, tl, win, dir }) {
  const [W, H] = WQ_SIZES[format]
  const box = bandBox(format, win)
  const cx = box.x + box.w / 2
  const cy = box.y + box.h / 2
  const qpx = quotePx(format, win)
  const mpx = Math.round(box.h * MEASURED.markEm)
  mkdirSync(join(dir, 'states'), { recursive: true })
  const b = await launch({ width: W, height: H })
  try {
    await b.send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false })
    await b.send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } })
    const html = join(dir, 'overlay.html')
    writeFileSync(html, page(W, H))
    await b.send('Page.navigate', { url: pathToFileURL(html).href })
    await b.waitFor('typeof window.show === "function"')
    await b.js("Promise.all(['400', '500', '700'].map((w) => document.fonts.load(w + ' 100px I'))).then(() => true)")
    const files = new Map()
    const stateFile = async (st) => {
      const key = createHash('sha1').update(JSON.stringify(st)).digest('hex').slice(0, 16)
      if (!files.has(key)) {
        const bx = await b.js(`window.show(${JSON.stringify(st)})`)
        const f = join(dir, 'states', `${key}.png`)
        writeFileSync(f, await b.screenshot('png'))
        files.set(key, { file: f, box: bx })
      }
      return files.get(key)
    }
    const held = tl.cards.map(() => null)
    for (let f = 0; f < tl.total; f++) {
      const ci = tl.cards.findIndex((c) => f >= c.from && f < c.to)
      let st = { html: '' }
      if (ci >= 0) {
        const c = tl.cards[ci]
        st =
          c.style === 'mark'
            ? { cls: 'mark', html: markHtml(f - c.from), px: mpx, cx, cy }
            : c.style === 'comments'
              ? { cls: 'comments', html: commentsHtml(c.items, f - c.from, Math.round(box.w * (format === 'wide' ? 0.42 : 0.74))), px: Math.round(qpx * 0.95), cx, cy }
              : { cls: 'quote', html: `“${esc(c.text)}”`, px: qpx, cx, cy }
      }
      const s = await stateFile(st)
      if (ci >= 0) {
        const c = tl.cards[ci]
        if (held[ci] === null && (c.style !== 'mark' || f - c.from >= REVEAL) && (c.style !== 'comments' || f - c.from >= 6)) held[ci] = { box: s.box, px: st.px }
      }
      const link = join(dir, `o-${String(f).padStart(5, '0')}.png`)
      if (!existsSync(link)) symlinkSync(s.file, link)
    }
    return { held, states: files.size, quotePx: qpx, markPx: mpx }
  } finally {
    b.close()
  }
}

/** The window chrome of the portrait band (ref9): black around it, a 1 px grey border, the buttons. */
async function chromeMask(format, win, file) {
  const [W, H] = WQ_SIZES[format]
  const bx = bandBox(format, win)
  const k = bx.w / win[0] // logical app px → output px
  const r = Math.round(10 * k)
  const dot = (i, c) =>
    `<div style="position:absolute;left:${bx.x + (20 + 20 * i) * k - 6 * k}px;top:${bx.y + 14 * k - 6 * k}px;width:${12 * k}px;height:${12 * k}px;border-radius:50%;background:${c}"></div>`
  const html = file.replace(/\.png$/, '.html')
  writeFileSync(
    html,
    `<!doctype html><html><body style="margin:0;width:${W}px;height:${H}px;background:transparent;overflow:hidden">
<div style="position:absolute;left:${bx.x}px;top:${bx.y}px;width:${bx.w}px;height:${bx.h}px;border-radius:${r}px;
box-shadow:0 0 0 ${W * 2}px #000, inset 0 0 0 1px rgba(255,255,255,.2)"></div>
${dot(0, '#ff5f57')}${dot(1, '#febc2e')}${dot(2, '#28c840')}</body></html>`,
  )
  const b = await launch({ width: W, height: H })
  try {
    await b.send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false })
    await b.send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } })
    await b.send('Page.navigate', { url: pathToFileURL(html).href })
    await b.waitFor('document.readyState === "complete"')
    writeFileSync(file, await b.screenshot('png'))
  } finally {
    b.close()
  }
}

/**
 * Compose one format: the take frames scaled into the band (the whole window, no crop), the chrome,
 * the text layer; written once without sound (`out`) and, when `audio` is given, once more with the
 * project's own track (`outMusic`, the same video stream).
 */
export async function wqCompose({ format, tl, win, takeDir, overlayDir, work, out, outMusic = null, audio = null, fps = 60 }) {
  const [W, H] = WQ_SIZES[format]
  const bx = bandBox(format, win)
  mkdirSync(work, { recursive: true })
  const mask = join(work, `mask-${format}.png`)
  if (bx.chrome) await chromeMask(format, win, mask)
  const list = []
  for (const s of tl.shots) {
    const seg = join(work, `seg-${format}-${String(s.i).padStart(3, '0')}.mkv`)
    const place = `[0:v]scale=${bx.w}:${bx.h}:flags=lanczos,pad=${W}:${H}:${bx.x}:${bx.y}:black`
    ffmpeg([
      '-framerate', String(fps), '-start_number', String(s.src), '-i', join(takeDir, 't-%05d.jpg'),
      ...(bx.chrome ? ['-i', mask, '-filter_complex', `${place}[s];[s][1:v]overlay=0:0[v]`] : ['-filter_complex', `${place}[v]`]),
      '-map', '[v]', '-frames:v', String(s.to - s.from),
      '-c:v', 'libx264rgb', '-crf', '0', '-preset', 'ultrafast', seg,
    ])
    list.push(`file '${seg}'`)
  }
  const concat = join(work, `concat-${format}.txt`)
  writeFileSync(concat, list.join('\n') + '\n')
  ffmpeg([
    '-f', 'concat', '-safe', '0', '-i', concat,
    '-framerate', String(fps), '-i', join(overlayDir, 'o-%05d.png'),
    '-filter_complex',
    `[0:v]setpts=N/(${fps}*TB)[b];[1:v]setpts=N/(${fps}*TB)[o];[b][o]overlay=0:0:format=auto,scale=${W}:${H}:out_color_matrix=bt709:out_range=tv,format=yuv420p[v]`,
    '-map', '[v]', '-an',
    '-frames:v', String(tl.total),
    '-c:v', 'libx264', '-profile:v', 'high', '-preset', 'medium', '-crf', '17', '-g', String(fps * 2), '-threads', '6',
    '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709', '-color_range', 'tv',
    '-r', String(fps), '-movflags', '+faststart', '-fflags', '+bitexact', '-flags:v', '+bitexact', '-map_metadata', '-1',
    out,
  ])
  if (audio !== null && outMusic !== null) {
    ffmpeg([
      '-i', out, '-i', audio, '-map', '0:v', '-map', '1:a', '-c:v', 'copy',
      '-c:a', 'aac', '-b:a', '256k', '-ar', '48000', '-t', (tl.total / fps).toFixed(4),
      '-movflags', '+faststart', '-fflags', '+bitexact', '-map_metadata', '-1', outMusic,
    ])
  }
  for (const s of tl.shots) rmSync(join(work, `seg-${format}-${String(s.i).padStart(3, '0')}.mkv`), { force: true })
}

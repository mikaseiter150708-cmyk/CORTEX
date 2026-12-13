#!/usr/bin/env node
// The real CORTEX pictures the motion film is cut from (docs/reviews/phase12_motion.md): the app as the Promo
// Studio records it — the dev server on the invented demo record (`promo/studio.sh seed|service|ui`), film
// mode with the fixed clock and seed, 1440 × 900 at 2x — but stills and short canvas runs instead of a take.
// Each shot writes a PNG and the boxes of the parts the film cuts out (cards, source chips) to a JSON file.
//
//   CORTEX_UI_URL=http://localhost:5288/ node promo/motion/capture.mjs <out dir> [shot …]
//
// Only the demo record: the service must say `demo: true`, or nothing is captured (spec 18 test 3).
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { launch } from "../lib/cdp.mjs";
import { WINDOW, commandJs } from "../lib/record.mjs";

const out = process.argv[2];
if (!out) {
  console.error("usage: capture.mjs <out dir> [shot …]");
  process.exit(2);
}
const only = new Set(process.argv.slice(3));
const base = process.env.CORTEX_UI_URL ?? "http://localhost:5288/";
mkdirSync(out, { recursive: true });

/** The question the film asks, and the record's own answer to it (extract mode: no model runs). */
export const QUESTION =
  process.env.MOTION_Q ?? "what did I say about long renders?";

// every shot: the app's own commands (record.mjs words), then a still; `boxes` are page code that returns
// named rectangles (CSS px of the 1440 × 900 window) the film cuts out of the still
const SHOTS = {
  research: {
    before: ["page research"],
    js: `(async () => {
      const r = window.__cortexResearch
      for (let i = 0; i < 80 && !r; i++) await new Promise((z) => setTimeout(z, 100))
      const st = window.__cortexResearch.getState()
      st.setWeb(false); st.setDepth('quick'); st.setQuestion(${JSON.stringify(QUESTION)})
      await window.__cortexResearch.getState().ask()
    })()`,
    ready: `window.__cortexResearch?.getState().run !== null && document.querySelector('[aria-label="Answer"]')`,
    boxes: `(() => {
      const box = (el) => { if (!el) return null; const r = el.getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height } }
      const answer = document.querySelector('[aria-label="Answer"]')
      const sources = document.querySelector('[aria-label="From your record"]')
      const ask = document.querySelector('input[aria-label="Ask with your record and the web"]')
      // the content of a list item, not its full width: the union of its text (and chip) boxes
      const content = (el) => {
        let x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9
        const grow = (r) => { if (r.width === 0) return; x0 = Math.min(x0, r.left); y0 = Math.min(y0, r.top); x1 = Math.max(x1, r.right); y1 = Math.max(y1, r.bottom) }
        const w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT)
        for (let n = w.nextNode(); n; n = w.nextNode()) { const g = document.createRange(); g.selectNodeContents(n); for (const r of g.getClientRects()) grow(r) }
        for (const b of el.querySelectorAll('button')) grow(b.getBoundingClientRect())
        return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
      }
      const chips = [...document.querySelectorAll('[aria-label="From your record"] li')].map((li) => content(li))
      const lines = [...document.querySelectorAll('[aria-label="Answer"] li')].map((li) => content(li))
      const head = (sel) => box(document.querySelector(sel)?.querySelector('div'))
      return { answer: box(answer), sources: box(sources), ask: box(ask), chips, lines,
        crops: { line1: lines[0], line2: lines[1], src1: chips[0], src2: chips[1], answerHead: head('[aria-label="Answer"]'), sourcesHead: head('[aria-label="From your record"]') },
        text: { answer: answer?.innerText ?? '', sources: sources?.innerText ?? '' } }
    })()`,
  },
  lessons: {
    before: ["page you", "lessons render"],
    ready: `document.body.innerText.includes('Ask before starting a render')`,
    boxes: `(() => {
      const box = (el) => { if (!el) return null; const r = el.getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height } }
      const all = [...document.querySelectorAll('main *, section *')].filter((e) => e.innerText?.includes('Ask before starting a render'))
      const area = (e) => { const r = e.getBoundingClientRect(); return r.width * r.height }
      const card = all.filter((e) => e.getBoundingClientRect().height > 60).sort((a, z) => area(a) - area(z))[0]
      return { card: box(card), crops: { lesson: box(card) }, text: card?.innerText ?? '' }
    })()`,
  },
  pulse: {
    before: ["page pulse"],
    settle: 4,
    // the tiles, as boxes of the fixed 1440 × 900 window (the Pulse grid does not move at this size)
    boxes: `(() => ({ crops: { entries: { x: 222, y: 138, w: 140, h: 58 }, work: { x: 820, y: 524, w: 206, h: 272 },
      growth: { x: 1026, y: 524, w: 206, h: 272 }, ledger: { x: 613, y: 524, w: 207, h: 272 }, hero: { x: 225, y: 229, w: 1189, h: 272 } } }))()`,
    cropScale: 2,
  },
  brain: {
    before: [
      'view {"labels":"none"}',
      'lens {"closed":true}',
      'spec {"groupBy":"project"}',
    ],
    events: [
      {
        at: 0,
        cmd: 'camera-set {"target":[0.15,0.02,0],"distance":4.3,"yaw":0.3,"pitch":0.06}',
      },
    ],
    clean: true,
    settle: 3,
    seconds: 2,
  },
  // the nervous system flight the film's line drawing is laid over: every frame, and the camera of every
  // frame, so the app's own paths (brain contours, cord, nerves) can be drawn exactly on its particles
  nervous: {
    before: [
      'view {"labels":"none"}',
      'lens {"closed":true}',
      'spec {"groupBy":"project"}',
    ],
    events: [
      {
        at: 0,
        cmd: 'camera-set {"target":[0.2,0.05,0],"distance":3.6,"yaw":-0.5,"pitch":0.08}',
      },
      {
        at: 0.02,
        cmd: 'fly 1.9 {"target":[0.2,-1.5,0],"distance":8.6,"yaw":-0.1,"pitch":0.03}',
      },
    ],
    clean: true,
    settle: 3,
    seconds: 2,
    every: 1 / 60,
    jpeg: true,
    geometry: true,
  },
  seal: {
    before: ['view {"labels":"none"}', 'lens {"closed":true}'],
    events: [
      {
        at: 0,
        cmd: 'camera-set {"target":[0.2,-0.15,0],"distance":5.2,"yaw":-0.3,"pitch":0.05}',
      },
      { at: 0.2, cmd: "demo seal" },
    ],
    clean: true,
    settle: 3,
    seconds: 4,
    every: 0.5,
  },
};

// hide the window's panels around the canvas (the canvas itself stays as the app draws it)
const CLEAN = `(() => {
  const c = document.querySelector('canvas')
  for (const el of document.body.querySelectorAll('*')) {
    if (el === c || el.contains(c) || c.contains(el)) continue
    el.style.visibility = 'hidden'
  }
})()`;

// the anatomy's paths in the page's frame: the brain net (boot/brain_paths.bin, fitted as the page fits
// it) and the stream paths of the cord and the nerve branches
const GEOMETRY = `(async () => {
  const av = await import('/src/canvas/anatomy/anatomyView.ts')
  const vi = (await import('/src/canvas/vizIndex.ts')).vizIndex
  const net = await av.brainNet()
  const paths = []
  for (let i = 0; i < net.count; i++) {
    const pts = []
    for (let k = 0; k < net.n[i]; k++) { const o = (net.first[i] + k) * 8; pts.push(+net.pts[o].toFixed(4), +net.pts[o + 1].toFixed(4), +net.pts[o + 2].toFixed(4)) }
    paths.push({ kind: (net.flags[i] >> 4) & 7, dist: +net.dist[i].toFixed(4), pts })
  }
  const streams = vi.anatomyFx.streams.map((p) => ({ g: p.g ?? 0, part: p.part, poly: Array.from(p.poly, (v) => +v.toFixed(4)) }))
  return { paths, streams, center: vi.anatomyFx.center, box: vi.anatomyFx.box }
})()`;

const CAMERA = `(() => { const e = window.__cortexEngine; const r = e.canvas.getBoundingClientRect(); return { m: Array.from(e.camera.viewProj, (v) => +v.toFixed(6)), x: r.x, y: r.y, w: r.width, h: r.height } })()`;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function shoot(name, shot) {
  const b = await launch({ width: WINDOW.width, height: WINDOW.height });
  try {
    await b.send("Page.addScriptToEvaluateOnNewDocument", {
      source: `(() => {
        const T0 = ${Date.parse("2026-12-12T20:30:00Z")}; const RealDate = Date
        const now = () => T0 + Math.round((window.__cortexEngine?.simTime ?? 0) * 1000)
        class FixedDate extends RealDate { constructor(...a) { if (a.length === 0) super(now()); else super(...a) } static now() { return now() } }
        window.Date = FixedDate
        let s = ${0xc0c7e >>> 0}
        Math.random = () => { s = (s + 0x6d2b79f5) >>> 0; let t = s; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296 }
      })()`,
    });
    await b.send("Emulation.setDeviceMetricsOverride", {
      width: WINDOW.width,
      height: WINDOW.height,
      deviceScaleFactor: WINDOW.scale,
      mobile: false,
    });
    await b.send("Page.navigate", { url: `${base}?promo=1#film&motion=full` });
    await b.waitFor('typeof window.__cortexStep === "function"', 60_000);
    await b.js("window.__cortexEngine.step(0)");
    const step = () => b.js(`window.__cortexStep(${1 / 60})`);
    await b.waitFor(
      "window.__cortexReady === true && window.__cortexEngine?.layout?.dataCount > 0",
      120_000,
      step,
    );
    const st = await b.js(
      `fetch('/api/status').then((r) => r.json()).catch(() => null)`,
    );
    if (st?.demo !== true)
      throw new Error(
        "the service is not on the demo record: nothing is captured",
      );
    for (const c of shot.before ?? []) await b.js(commandJs({ cmd: c }));
    if (shot.js) await b.js(shot.js);
    for (let i = 0; i < Math.round((shot.settle ?? 2) * 60); i++) await step();
    if (shot.ready && !(await b.waitFor(shot.ready, 60_000, step)))
      throw new Error(`${name}: never ready`);
    // the page settles: fonts, scramble-ins and fades finish on the film clock
    for (let i = 0; i < 90; i++) await step();
    await sleep(400);
    if (shot.clean) await b.js(CLEAN);
    if (shot.geometry)
      writeFileSync(
        join(out, `${name}-geometry.json`),
        JSON.stringify(await b.js(GEOMETRY)),
      );
    const cams = [];
    if (shot.seconds) {
      const events = shot.events ?? [];
      let ev = 0;
      const frames = Math.round(shot.seconds * 60);
      const every = Math.round((shot.every ?? shot.seconds) * 60);
      for (let f = 0; f <= frames; f++) {
        while (ev < events.length && Math.round(events[ev].at * 60) <= f)
          await b.js(commandJs(events[ev++]));
        await step();
        if (f > 0 && f % every === 0) {
          writeFileSync(
            join(
              out,
              `${name}-${String(f).padStart(4, "0")}.${shot.jpeg ? "jpg" : "png"}`,
            ),
            await b.screenshot(shot.jpeg ? "jpeg" : "png"),
          );
          if (shot.geometry) cams.push({ f, ...(await b.js(CAMERA)) });
        }
      }
      if (shot.geometry)
        writeFileSync(join(out, `${name}-cameras.json`), JSON.stringify(cams));
    } else {
      writeFileSync(join(out, `${name}.png`), await b.screenshot("png"));
    }
    if (shot.boxes) {
      const bx = await b.js(shot.boxes);
      writeFileSync(join(out, `${name}.json`), JSON.stringify(bx, null, 1));
      // each named part again, cut out at a high scale (CDP clip scale), so the film can show it large
      for (const [part, r] of Object.entries(bx.crops ?? {})) {
        if (!r) continue;
        const pad = 6;
        const clip = {
          x: r.x - pad,
          y: r.y - pad,
          width: r.w + pad * 2,
          height: r.h + pad * 2,
          scale: shot.cropScale ?? 3,
        };
        const res = await b.send("Page.captureScreenshot", {
          format: "png",
          clip,
        });
        writeFileSync(
          join(out, `${name}-${part}.png`),
          Buffer.from(res.result.data, "base64"),
        );
      }
    }
    console.log(`${name}: done`);
  } finally {
    b.close();
  }
}

for (const [name, shot] of Object.entries(SHOTS)) {
  if (only.size > 0 && !only.has(name)) continue;
  await shoot(name, shot);
}

#!/usr/bin/env node
// Screenshots and the demo film of Learn (spec/15 Part A, phase 8), in headless Chrome against a Vite
// dev server whose /api reaches a service with the Learn demo record (crates/cortex-core/tests/learn_seed.rs).
//   node scripts/learn_demo.mjs shots [--out docs/screenshots/phase8/learn]
//   node scripts/learn_demo.mjs film --record docs/videos/phase8/learn.mp4 [--fps 30] [--motion full]
//   node scripts/learn_demo.mjs fps [--cards 12]   15 test 25: frame times of the review with the turn
// Base URL from CORTEX_UI_URL (default http://localhost:5210/). Film mode (#film) runs the page on the UI
// clock, which this script advances frame by frame through window.__cortexStep.
import { spawn, execFileSync } from "node:child_process";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
  mkdirSync,
} from "node:fs";
import { tmpdir, loadavg } from "node:os";
import { join, dirname } from "node:path";
import { settle } from "./lib/settle.mjs";

const args = process.argv.slice(2);
const mode = args[0];
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`);
  return i >= 0 ? args[i + 1] : d;
};
const base = process.env.CORTEX_UI_URL ?? "http://localhost:5210/";
const fps = Number(opt("fps", "30"));
const motion = opt("motion", "full");
const [W, H] = opt("size", "1440x900").split("x").map(Number);
if (mode !== "shots" && mode !== "film" && mode !== "probe" && mode !== "fps") {
  console.error(
    "usage: learn_demo.mjs shots|film [--out dir] [--record out.mp4]",
  );
  process.exit(2);
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// the demo record's own test profile (made for it, never a real one): sign in before the shots
const home = process.env.CORTEX_LEARN_HOME ?? "target/learn-home";
if (existsSync(join(home, "demo-password.txt"))) {
  const token = readFileSync(join(home, "api.token"), "utf8").trim();
  const apiPort = readFileSync(join(home, "api.port"), "utf8").trim();
  const password = readFileSync(join(home, "demo-password.txt"), "utf8").trim();
  await fetch(`http://127.0.0.1:${apiPort}/api/lock/unlock`, {
    method: "POST",
    headers: { "x-cortex-token": token, "content-type": "application/json" },
    body: JSON.stringify({ username: "demo", password }),
  });
}
const profile = mkdtempSync(join(tmpdir(), "cxlearn-"));
const chrome = spawn(
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  [
    "--headless=new",
    "--use-angle=metal",
    "--ignore-gpu-blocklist",
    "--hide-scrollbars",
    "--remote-debugging-port=0",
    `--user-data-dir=${profile}`,
    `--window-size=${W},${H}`,
    "about:blank",
  ],
  { stdio: "ignore" },
);
const quit = (code) => {
  try {
    chrome.kill("SIGKILL");
  } catch {}
  rmSync(profile, { recursive: true, force: true });
  process.exit(code);
};
setTimeout(() => {
  console.error("timeout");
  quit(1);
}, 900_000);
let port = 0;
for (let i = 0; i < 100 && !port; i++) {
  const f = join(profile, "DevToolsActivePort");
  if (existsSync(f)) port = Number(readFileSync(f, "utf8").split("\n")[0]);
  else await sleep(100);
}
const target = (
  await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()
).find((t) => t.type === "page");
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener("open", r, { once: true }));
let id = 1;
const pend = new Map();
ws.addEventListener("message", (e) => {
  const m = JSON.parse(e.data);
  if (m.id && pend.has(m.id)) {
    pend.get(m.id)(m);
    pend.delete(m.id);
  }
});
const send = (method, params = {}) =>
  new Promise((r) => {
    const i = id++;
    pend.set(i, r);
    ws.send(JSON.stringify({ id: i, method, params }));
  });
const js = async (expr) =>
  (
    await send("Runtime.evaluate", {
      expression: expr,
      awaitPromise: true,
      returnByValue: true,
    })
  ).result?.result?.value;
const waitFor = async (expr, ms = 60_000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    if (
      await js(
        `(() => { try { return !!(${expr}) } catch { return false } })()`,
      )
    )
      return true;
    await sleep(100);
  }
  return false;
};
const shot = async (file) => {
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
};
const fail = async (msg) => {
  console.error(msg);
  await shot(join(tmpdir(), "cxlearn-fail.png"));
  console.error(
    "state:",
    await js(
      `JSON.stringify({ hash: location.hash, text: document.body.innerText.slice(0, 400) })`,
    ),
  );
  quit(1);
};
let nav = 0;
const url = (hash) => `${base}?r=${String(++nav)}#${hash}`;
const L = "window.__cortexLearn.store.getState()";
const decksReady = `!!window.__cortexLearn && ${L}.decks !== null && document.querySelector('[data-deck]') !== null`;
const deckId = (name) =>
  `${L}.decks.decks.find((d) => d.name === ${JSON.stringify(name)}).id`;
const key = (k) =>
  js(
    `window.dispatchEvent(new KeyboardEvent('keydown', { key: ${JSON.stringify(k)} }))`,
  );
const click = (text) =>
  js(
    `(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent.trim().startsWith(${JSON.stringify(text)})); b?.click(); return !!b })()`,
  );

if (mode === "probe") {
  // debugging: what the canvas worker is asked and answers
  await send("Page.addScriptToEvaluateOnNewDocument", {
    source: `(() => { window.__wlog = []; const W = window.Worker; window.Worker = function (...a) { const w = new W(...a);
      const post = w.postMessage.bind(w); w.postMessage = (m, t) => { if (m && m.type) window.__wlog.push(['>', m.type, m.form, m.colorBy]); return post(m, t) };
      w.addEventListener('message', (e) => { const d = e.data; if (d && d.type === 'layout') { let k = 0; for (const x of d.color) if (x === 13) k++; window.__wlog.push(['<', d.type, d.form, k]) } else if (d) window.__wlog.push(['<', d.type]) });
      return w }; window.Worker.prototype = W.prototype })()`,
  });
  await send("Page.navigate", { url: url("static&motion=off") });
  await waitFor("window.__cortexViz?.getState().meta != null", 30_000);
  await sleep(5000);
  await js(`window.__cortexViz.getState().setSpec({ colorBy: 'knowledge' })`);
  await sleep(8000);
  console.log(await js("JSON.stringify(window.__wlog)"));
  quit(0);
}

if (mode === "fps") {
  // 15 test 25: the review in real time (not film mode), motion Full, so every turn is the particle
  // turn; requestAnimationFrame intervals over a run of cards: show, turn (Space), rate (3), next
  await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 2, mobile: false });
  await send("Page.navigate", { url: url("static&page=learn&motion=full") });
  if (!(await waitFor(decksReady))) await fail("the decks never showed");
  const deck = "From my record::Projects";
  await js(`${L}.start(${deckId(deck)}, ${JSON.stringify(deck)}, true)`);
  if (!(await waitFor(`${L}.session?.card != null`))) await fail("no card");
  await sleep(800);
  const load0 = loadavg()[0];
  await js(`(() => { window.__fpsT = []; let last = performance.now(); const f = (t) => { window.__fpsT.push(t - last); last = t; if (!window.__fpsStop) requestAnimationFrame(f) }; requestAnimationFrame(f) })()`);
  const cards = Number(opt("cards", "12"));
  let turns = 0;
  for (let i = 0; i < cards; i++) {
    await sleep(350);
    await key(" ");
    if (await waitFor(`${L}.session?.flipped === true`, 5000)) turns++;
    await sleep(650);
    const c = await js(`${L}.session?.card?.card_id ?? null`);
    if (c === null) break;
    await key("3");
    await waitFor(`(${L}.session?.card?.card_id ?? null) !== ${JSON.stringify(c)}`, 5000);
  }
  const t = await js(`(() => { window.__fpsStop = true; return window.__fpsT.slice(2) })()`);
  const sorted = [...t].sort((a, b) => a - b);
  const q = (x) => +sorted[Math.min(sorted.length - 1, Math.floor(x * sorted.length))].toFixed(2);
  const mean = t.reduce((a, b) => a + b, 0) / t.length;
  console.log(
    JSON.stringify({
      test: "spec 15 test 25",
      motion: "full",
      turns,
      frames: t.length,
      mean_ms: +mean.toFixed(2),
      fps: +(1000 / mean).toFixed(1),
      p50_ms: q(0.5),
      p95_ms: q(0.95),
      p99_ms: q(0.99),
      max_ms: +sorted[sorted.length - 1].toFixed(2),
      over_20ms: t.filter((x) => x > 20).length,
      load_average_1min: [load0, loadavg()[0]],
    }),
  );
  quit(0);
}

if (mode === "shots") {
  const out = opt("out", "docs/screenshots/phase8/learn");
  mkdirSync(out, { recursive: true });
  await send("Emulation.setDeviceMetricsOverride", {
    width: W,
    height: H,
    deviceScaleFactor: 2,
    mobile: false,
  });
  const save = async (name, film = false) => {
    await sleep(500);
    // never a text caught mid-scramble (critic 8A X1); a page in film mode is stepped while it waits
    await settle(js, film ? { step: () => js("window.__cortexStep(1 / 30)") } : {});
    const f = join(out, `${name}.png`);
    await shot(f);
    console.log(f);
  };
  for (const m of ["off", "calm"]) {
    await send("Page.navigate", { url: url(`static&page=learn&motion=${m}`) });
    if (!(await waitFor(decksReady))) await fail("the decks never showed");
    await js(`${L}.setView('stats')`);
    await waitFor(
      `${L}.stats !== null && document.querySelector('[data-answer]') !== null`,
    );
    await save(`stats-${m}`);
    // the numbers on the page, the same in every motion mode (15 test 24)
    console.log(
      m,
      await js(
        `[...document.querySelectorAll('[data-num]')].map((x) => x.textContent).join(' | ') + ' · ' + document.querySelector('[data-answer]').textContent`,
      ),
    );
  }
  await send("Page.navigate", { url: url("static&page=learn&motion=off") });
  if (!(await waitFor(decksReady))) await fail("the decks never showed");
  await save("decks");
  await js(`${L}.setView('browse')`);
  await js(`${L}.search('deck:"From my record"')`);
  await waitFor(`${L}.results.length > 0`);
  await save("browse");
  await js(`${L}.setView('settings')`);
  await save("settings");
  await js(`${L}.setView('decks')`);
  await js(
    `(() => { const b = [...document.querySelectorAll('tr[data-deck="From my record::Projects"] button')].find((x) => x.textContent === 'Options'); b?.click() })()`,
  );
  await waitFor(`document.body.innerText.includes('Desired retention')`);
  await save("options");
  // the review screen: question, answer with the source chip
  await js(
    `${L}.start(${deckId("From my record::Projects")}, 'From my record::Projects')`,
  );
  await waitFor(`${L}.session?.card != null`);
  await save("review-question");
  await key(" ");
  await waitFor(`${L}.session?.flipped === true`);
  await save("review-answer");
  await key("3");
  await sleep(300);
  await key("Escape");
  // Image Occlusion, hide one: the question and the answer
  await js(
    `${L}.start(${deckId("Biology::Anatomy")}, 'Biology::Anatomy', true)`,
  );
  await waitFor(`${L}.session?.card?.kind === 'image_occlusion'`);
  await save("occlusion-question");
  await key(" ");
  await save("occlusion-answer");
  await key("Escape");
  // a cloze card of the record
  await js(
    `${L}.start(${deckId("Chemistry::General")}, 'Chemistry::General', true)`,
  );
  await waitFor(`${L}.session?.card != null`);
  await key(" ");
  await save("cloze-answer");
  await key("Escape");
  // proposals in Review
  await send("Page.navigate", { url: url("static&page=inbox&motion=off") });
  await waitFor(
    `document.querySelector('[aria-label="Card proposals"]') !== null`,
  );
  await save("review-proposals");
  // the forgetting map in the brain: film mode, the clock stepped until the new colours stand
  await send("Page.navigate", { url: url("film&static&motion=off") });
  for (
    let i = 0;
    i < 600 &&
    !(await js(
      "window.__cortexViz?.getState().meta != null && window.__cortexEngine?.layout != null",
    ));
    i++
  ) {
    await js("window.__cortexStep?.(1 / 30)");
    await sleep(20);
  }
  for (let i = 0; i < 90; i++) await js("window.__cortexStep(1 / 30)");
  await js(`window.__cortexViz.getState().setSpec({ colorBy: 'knowledge' })`);
  for (let i = 0; i < 240; i++) {
    await js("window.__cortexStep(1 / 30)");
    if (i % 30 === 0) await sleep(200);
  }
  console.log(
    "knowledge colours of the record points:",
    await js(
      `(() => { const c = window.__cortexEngine.layout.color; const n = window.__cortexViz.getState().meta.count; const h = {}; for (let i = 0; i < n; i++) h[c[i]] = (h[c[i]] ?? 0) + 1; return JSON.stringify(h) })()`,
    ),
  );
  await save("brain-knowledge", true);
  quit(0);
}

// ---- film: a timeline of actions on the UI clock, one screenshot per frame
const record = opt("record", "docs/videos/phase8/learn.mp4");
await send("Emulation.setDeviceMetricsOverride", {
  width: W,
  height: H,
  deviceScaleFactor: 1,
  mobile: false,
});
await send("Page.navigate", {
  url: url(`film&static&page=learn&motion=${motion}`),
});
{
  const t0 = Date.now();
  while (
    !(await js(
      `(() => { try { return ${decksReady} } catch { return false } })()`,
    ))
  ) {
    if (Date.now() - t0 > 60_000) await fail("the decks never showed");
    await js("window.__cortexStep?.(1 / 30)");
    await sleep(30);
  }
  for (let i = 0; i < 20; i++) await js("window.__cortexStep?.(1 / 30)");
}
const T = (s) => Math.round(s * fps);
const deck = "From my record::Projects";
const cardIs = (prev) =>
  `(${L}.session?.card?.card_id ?? 'none') !== ${JSON.stringify(prev)}`;
const timeline = new Map([
  [
    T(1.2),
    async () => {
      await js(`${L}.start(${deckId(deck)}, ${JSON.stringify(deck)})`);
      await waitFor(`${L}.session?.card != null`, 20_000);
    },
  ],
  [T(3.0), () => key(" ")],
  [
    T(5.0),
    async () => {
      const c = await js(`${L}.session.card.card_id`);
      await key("3");
      await waitFor(cardIs(c), 20_000);
    },
  ],
  [T(6.2), () => key(" ")],
  [
    T(7.8),
    async () => {
      const c = await js(`${L}.session.card.card_id`);
      await key("1");
      await waitFor(cardIs(c), 20_000);
    },
  ],
  [T(9.0), () => key(" ")],
  [
    T(10.4),
    async () => {
      const c = await js(`${L}.session.card.card_id`);
      await key("4");
      await waitFor(cardIs(c), 20_000);
    },
  ],
  [
    T(11.4),
    async () => {
      await key("u");
      await waitFor(`${L}.session?.note === 'Last rating undone.'`, 20_000);
    },
  ],
  [T(12.8), () => key("Escape")],
  [
    T(13.4),
    async () => {
      await js(`${L}.setView('stats')`);
      await waitFor(`${L}.stats !== null`, 20_000);
    },
  ],
  [
    T(17.0),
    async () => {
      await click("Brain");
      await js(
        `window.__cortexViz.getState().setSpec({ colorBy: 'knowledge' })`,
      );
    },
  ],
]);
const end = T(22);
const dir = mkdtempSync(join(tmpdir(), "cxlframes-"));
for (let f = 0; f <= end; f++) {
  const act = timeline.get(f);
  if (act !== undefined) {
    await act();
    await sleep(30);
  }
  await js(`window.__cortexStep?.(${1 / fps})`);
  await js("new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0)))");
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(
    join(dir, `f-${String(f).padStart(5, "0")}.png`),
    Buffer.from(r.result.data, "base64"),
  );
}
mkdirSync(dirname(record), { recursive: true });
execFileSync("ffmpeg", [
  "-loglevel",
  "error",
  "-y",
  "-framerate",
  String(fps),
  "-i",
  join(dir, "f-%05d.png"),
  "-c:v",
  "libx264",
  "-pix_fmt",
  "yuv420p",
  "-crf",
  "20",
  record,
]);
rmSync(dir, { recursive: true, force: true });
console.log(JSON.stringify({ video: record, frames: end + 1, fps, motion }));
quit(0);

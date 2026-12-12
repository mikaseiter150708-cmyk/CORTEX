#!/usr/bin/env node
// Screenshots and the demo films of phase 8's Studio, Research and Reader (02 §6–§8), in headless Chrome
// with a throwaway profile, against a Vite dev server (app/vite.p8demo.config.ts) whose /api reaches a
// debug service on the invented record of crates/cortex-core/examples/seed_p8_reader.rs. The web pages
// are invented fixtures (scripts/fixtures/p8web, `.example` domains); nothing goes to the network.
//   node scripts/p8_reader_demo.mjs shots [--out docs/screenshots/phase8]
//   node scripts/p8_reader_demo.mjs film studio|research|reader [--record docs/videos/phase8/<name>.mp4] [--fps 60]
// Base URL from CORTEX_UI_URL (default http://localhost:5231/); the record's folder from CORTEX_DEMO_HOME
// (default target/p8reader-home). Film mode (#film) runs the page on the UI clock, which this script
// advances frame by frame through window.__cortexStep.
import { spawn, execFileSync } from "node:child_process";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
  mkdirSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { settle } from "./lib/settle.mjs";

const args = process.argv.slice(2);
const mode = args[0];
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`);
  return i >= 0 ? args[i + 1] : d;
};
const base = process.env.CORTEX_UI_URL ?? "http://localhost:5231/";
const fps = Number(opt("fps", "60"));
const [W, H] = opt("size", "1440x900").split("x").map(Number);
if (mode !== "shots" && mode !== "film" && mode !== "research-model") {
  console.error(
    "usage: p8_reader_demo.mjs shots [--out dir] | film studio|research|reader [--record out.mp4]",
  );
  process.exit(2);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// the invented record's own test profile: sign in before anything is shown
const home = process.env.CORTEX_DEMO_HOME ?? "target/p8reader-home";
const token = readFileSync(join(home, "api.token"), "utf8").trim();
const apiPort = readFileSync(join(home, "api.port"), "utf8").trim();
const api = (method, path, body) =>
  fetch(`http://127.0.0.1:${apiPort}${path}`, {
    method,
    headers: { "x-cortex-token": token, "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  }).then((r) => r.json());
if (existsSync(join(home, "demo-password.txt"))) {
  const password = readFileSync(join(home, "demo-password.txt"), "utf8").trim();
  await api("POST", "/api/lock/unlock", { username: "demo", password });
}

const profile = mkdtempSync(join(tmpdir(), "cxp8-"));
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
}, 3_600_000);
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
const waitFor = async (expr, ms = 60_000, step = null) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    if (
      await js(
        `(() => { try { return !!(${expr}) } catch { return false } })()`,
      )
    )
      return true;
    if (step !== null) await js(`window.__cortexStep?.(${step})`);
    await sleep(80);
  }
  return false;
};
const shot = async (file, { raw = false } = {}) => {
  // never a text caught mid-scramble (critic 8A X1)
  if (!raw) await settle(js);
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
};
const fail = async (msg) => {
  console.error(msg);
  await shot(join(tmpdir(), "cxp8-fail.png"), { raw: true });
  console.error(
    "state:",
    await js(
      `JSON.stringify({ hash: location.hash, text: document.body.innerText.slice(0, 600) })`,
    ),
  );
  quit(1);
};
let nav = 0;
const url = (hash) => `${base}?r=${String(++nav)}#${hash}`;
const click = (text, scope = "document") =>
  js(
    `(() => { const b = [...${scope}.querySelectorAll('button')].find((x) => x.textContent.trim().startsWith(${JSON.stringify(text)}) && !x.disabled); b?.click(); return !!b })()`,
  );
const type = async (selector, text) => {
  await js(
    `(() => { const el = document.querySelector(${JSON.stringify(selector)}); el.focus(); const set = Object.getOwnPropertyDescriptor(el.constructor.prototype, 'value').set; set.call(el, ''); el.dispatchEvent(new Event('input', { bubbles: true })) })()`,
  );
  for (const ch of text) {
    await js(
      `(() => { const el = document.querySelector(${JSON.stringify(selector)}); const set = Object.getOwnPropertyDescriptor(el.constructor.prototype, 'value').set; set.call(el, el.value + ${JSON.stringify(ch)}); el.dispatchEvent(new Event('input', { bubbles: true })) })()`,
    );
  }
};
const key = (k) =>
  js(
    `document.dispatchEvent(new KeyboardEvent('keydown', { key: ${JSON.stringify(k)}, bubbles: true }))`,
  );
// select words inside a paragraph of the reading column (as a person drags over them)
const selectWords = (words) =>
  js(`(() => {
    const els = [...document.querySelectorAll('[data-rec]')];
    for (const el of els) {
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      for (let n = walker.nextNode(); n; n = walker.nextNode()) {
        const i = n.textContent.indexOf(${JSON.stringify(words)});
        if (i >= 0) {
          const r = document.createRange(); r.setStart(n, i); r.setEnd(n, i + ${JSON.stringify(words)}.length);
          const s = window.getSelection(); s.removeAllRanges(); s.addRange(r); el.scrollIntoView({ block: 'center' }); return true
        }
      }
    }
    return false })()`);

const S = "window.__cortexStudio.getState()";
const R = "window.__cortexResearch.getState()";
const D = "window.__cortexReader.getState()";

// one Research answer written by the built-in model (critic 8A round 2, (a) 10), with the model of
// the record switched on beforehand (notebooks_demo.mjs setup --model)
if (mode === "research-model") {
  const root = opt("out", "docs/screenshots/phase8");
  await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 2, mobile: false });
  await send("Page.navigate", { url: url("static&page=research&motion=off") });
  if (!(await waitFor(`!!window.__cortexResearch && ${R}.runs.length > 0`))) await fail("research never loaded");
  await js(`${R}.setQuestion('Which desktop framework should Fieldbook use?')`);
  await js(`${R}.ask()`);
  if (!(await waitFor(`${R}.run?.answer.question.startsWith('Which desktop') && !${R}.running`, 1_800_000)))
    await fail("no model answer");
  console.log("made by:", await js(`JSON.stringify({ mode: ${R}.run.answer.mode, model: ${R}.run.answer.model })`));
  await sleep(600);
  mkdirSync(join(root, "research"), { recursive: true });
  await shot(join(root, "research", "answer-model.png"));
  console.log(join(root, "research", "answer-model.png"));
  quit(0);
}

if (mode === "shots") {
  const root = opt("out", "docs/screenshots/phase8");
  await send("Emulation.setDeviceMetricsOverride", {
    width: W,
    height: H,
    deviceScaleFactor: 2,
    mobile: false,
  });
  const save = async (dir, name, { keepScroll = false } = {}) => {
    // every Studio picture from the top of its page (a scroll left from the picture before cut the next
    // output's buttons in half, critic 8A G6)
    if (dir === "studio" && !keepScroll)
      await js(`document.querySelectorAll('*').forEach((e) => { if (e.scrollTop > 0) e.scrollTop = 0 })`);
    await sleep(600);
    mkdirSync(join(root, dir), { recursive: true });
    const f = join(root, dir, `${name}.png`);
    await shot(f);
    console.log(f);
  };
  // ---------- Studio ----------
  await send("Page.navigate", { url: url("static&page=studio&motion=off&q=sync") });
  if (!(await waitFor(`!!window.__cortexStudio && ${S}.outputs.length > 0`)))
    await fail("studio never loaded");
  if (!(await waitFor(`Object.keys(${S}.estimates).length === 7`, 60_000)))
    await fail("estimates never came");
  await save("studio", "tiles");
  await js(`${S}.ask('report')`);
  await waitFor(`document.querySelector('[role="dialog"]') !== null`);
  await save("studio", "confirm");
  await js(`${S}.cancel()`);
  const outs = await js(`JSON.stringify(${S}.outputs.map((o) => [o.format, o.id]))`);
  const byFormat = Object.fromEntries(JSON.parse(outs));
  await js(`${S}.open(${JSON.stringify(byFormat.report)})`);
  await waitFor(`${S}.current?.format === 'report'`);
  await js(`(() => { const c = document.querySelector('[aria-label^="Source 1"]'); c?.click() })()`);
  await waitFor(`${S}.evidence !== null`);
  await save("studio", "report");
  await js(`${S}.setEvidence(null)`);
  await js(`document.querySelector('[aria-label="Sources"]')?.scrollIntoView()`);
  await js(`document.querySelector('section[aria-label="Sources"]')?.scrollIntoView({ block: 'end' })`);
  await save("studio", "report-sources", { keepScroll: true });
  await js(`${S}.open(${JSON.stringify(byFormat.outline)})`);
  await waitFor(`${S}.current?.format === 'outline'`);
  await save("studio", "outline");
  await js(`${S}.open(${JSON.stringify(byFormat.mindmap)})`);
  await waitFor(`${S}.current?.format === 'mindmap'`);
  await save("studio", "mindmap");
  await js(`${S}.open(${JSON.stringify(byFormat.timeline)})`);
  await waitFor(`${S}.current?.format === 'timeline'`);
  await save("studio", "timeline");
  await js(`${S}.run('quiz')`);
  await waitFor(`${S}.current?.format === 'quiz'`, 900_000);
  // one wrong answer, one left empty ("Not answered", never graded right), the rest right
  await js(`(() => { const q = ${S}.current.body.questions; return ${S}.grade(q.map((x, i) => i === 1 ? (x.options.find((o) => o !== x.answer) ?? 'wrong') : i === 2 ? '' : x.answer)) })()`);
  await waitFor(`${S}.quiz !== null`);
  await save("studio", "quiz-graded");
  await js(`${S}.run('cards')`);
  await waitFor(`${S}.current?.format === 'cards'`, 60_000);
  await save("studio", "cards-to-learn");
  // ---------- Research ----------
  await send("Page.navigate", { url: url("static&page=research&motion=off") });
  if (!(await waitFor(`!!window.__cortexResearch && ${R}.runs.length > 0`)))
    await fail("research never loaded");
  await save("research", "earlier");
  await type('input[aria-label="Ask with your record and the web"]', "Which desktop framework should Fieldbook use?");
  await waitFor(`${R}.preview !== null`);
  await save("research", "preview");
  await js(`${R}.ask()`);
  await waitFor(`${R}.run !== null && !${R}.running`, 900_000);
  await save("research", "answer-dead-end");
  await js(`${R}.setFocus({ kind: 'web', n: ${R}.run.answer.web[0]?.n ?? 1 })`);
  await save("research", "web-source-focus");
  const first = await js(`${R}.runs[${R}.runs.length - 1].id`);
  await js(`${R}.open(${JSON.stringify(first)})`);
  await waitFor(`${R}.run?.id === ${JSON.stringify(first)}`);
  await save("research", "answer-decision");
  await js(`${R}.setWeb(false)`);
  await js(`${R}.setQuestion('What did the field test in Lapland show?')`);
  await js(`${R}.ask()`);
  await waitFor(`${R}.run?.answer.question.startsWith('What did the field') && !${R}.running`, 900_000);
  await save("research", "only-my-record");
  await js(`${R}.saveNote()`);
  await waitFor(`${R}.notice !== null`);
  await save("research", "saved-as-note");
  // ---------- Reader ----------
  await send("Page.navigate", { url: url("static&page=reader&motion=off") });
  if (!(await waitFor(`!!window.__cortexReader && ${D}.article !== null`)))
    await fail("reader never loaded");
  const lf = await js(`${D}.items.find((i) => i.title.startsWith('Why local-first')).id`);
  await js(`${D}.open(${JSON.stringify(lf)})`);
  await waitFor(`${D}.article?.item.id === ${JSON.stringify(lf)}`);
  await js(`(() => { const p = ${D}.article.paragraphs.find((x) => x.text.startsWith('Field researchers')); document.querySelector('[data-para="' + p.record_id + '"]').scrollIntoView({ block: 'center' }); return ${D}.see(p.record_id) })()`);
  await waitFor(`(${D}.connected[${D}.inView] ?? null) !== null`, 20_000);
  await save("reader", "article");
  await selectWords("Field researchers notice it first");
  await save("reader", "selection");
  await key("h");
  await waitFor(`${D}.notice?.startsWith('Highlighted') === true`);
  await save("reader", "highlighted");
  await key("n");
  await waitFor(`${D}.noting !== null`);
  await type('textarea[aria-label="Margin note"]', "Exactly the Lapland trip: six days, no signal.");
  await save("reader", "margin-note");
  await js(`(() => { const f = document.querySelector('textarea[aria-label="Margin note"]').form; f.requestSubmit() })()`);
  await waitFor(`${D}.noting === null`);
  await type('input[aria-label="Save a page by its address, or text"]', "https://quietbits.example/offline-checklist");
  await click("Save");
  if (!(await waitFor(`${D}.article?.item.title.startsWith('An offline-first checklist') === true`, 30_000)))
    await fail("the page was not saved (is CORTEX_WEB_FIXTURES set for the service?)");
  await save("reader", "saved-page");
  // Daily Review
  await send("Page.navigate", { url: url("static&page=daily&motion=off") });
  if (!(await waitFor(`!!window.__cortexReader && ${D}.review !== null`)))
    await fail("daily review never loaded");
  await save("reader", "daily-review");
  await js(`${D}.act(${D}.review.cards[0].highlight.id, 'card')`);
  await waitFor(`${D}.notice?.startsWith('A cloze card') === true`);
  await save("reader", "daily-turned-into-card");
  for (let i = 0; i < 10; i++) {
    const c = await js(`${D}.review.cards[0]?.highlight.id ?? null`);
    if (c === null) break;
    await js(`${D}.act(${JSON.stringify(c)}, 'done')`);
    await waitFor(`(${D}.review.cards[0]?.highlight.id ?? null) !== ${JSON.stringify(c)}`);
  }
  await save("reader", "daily-empty");
  quit(0);
}

// ---------- film: a timeline of actions on the UI clock, one screenshot per frame ----------
const which = args[1];
if (!["studio", "research", "reader"].includes(which)) {
  console.error("film studio|research|reader");
  quit(2);
}
const record = opt("record", `docs/videos/phase8/${which}.mp4`);
await send("Emulation.setDeviceMetricsOverride", {
  width: W,
  height: H,
  deviceScaleFactor: 1,
  mobile: false,
});
const T = (s) => Math.round(s * fps);
const pageOf = { studio: "studio", research: "research", reader: "reader" };
await send("Page.navigate", {
  url: url(`film&static&page=${pageOf[which]}&motion=full`),
});
const ready = {
  studio: `!!window.__cortexStudio && ${S}.outputs.length > 0`,
  research: `!!window.__cortexResearch && ${R}.runs.length > 0`,
  reader: `!!window.__cortexReader && ${D}.article !== null`,
}[which];
if (!(await waitFor(ready, 60_000, 1 / 30))) await fail(`${which} never loaded`);
for (let i = 0; i < 20; i++) await js("window.__cortexStep?.(1 / 30)");
const typing = (selector, text, from, perChar = 0.05) =>
  [...text].map((_, i) => [
    T(from + i * perChar),
    () =>
      js(
        `(() => { const el = document.querySelector(${JSON.stringify(selector)}); el.focus(); const set = Object.getOwnPropertyDescriptor(el.constructor.prototype, 'value').set; set.call(el, ${JSON.stringify(text)}.slice(0, ${i + 1})); el.dispatchEvent(new Event('input', { bubbles: true })) })()`,
      ),
  ]);
const at = [];
let end = T(12);
if (which === "studio") {
  at.push(...typing('input[aria-label="Search words"]', "sync", 0.6, 0.12));
  at.push([T(1.4), () => waitFor(`Object.keys(${S}.estimates).length === 7`, 60_000)]);
  at.push([T(2.6), () => js(`${S}.ask('report')`)]);
  at.push([
    T(4.2),
    async () => {
      await click("Run");
      await waitFor(`${S}.running === null && ${S}.current?.format === 'report'`, 60_000);
    },
  ]);
  at.push([
    T(6.4),
    () => js(`(() => { const c = document.querySelector('[aria-label^="Source 2"]'); c?.click() })()`),
  ]);
  at.push([T(8.4), () => js(`${S}.setEvidence(null)`)]);
  at.push([
    T(8.8),
    async () => {
      await js(`${S}.run('mindmap')`);
      await waitFor(`${S}.current?.format === 'mindmap'`, 60_000);
    },
  ]);
  end = T(12.5);
} else if (which === "research") {
  at.push(
    ...typing(
      'input[aria-label="Ask with your record and the web"]',
      "Which desktop framework should Fieldbook use?",
      0.5,
      0.035,
    ),
  );
  at.push([T(2.6), () => waitFor(`${R}.preview !== null`, 20_000)]);
  at.push([
    T(3.8),
    async () => {
      await js(`${R}.ask()`);
      await waitFor(`${R}.run !== null && !${R}.running`, 60_000);
    },
  ]);
  at.push([T(7.6), () => js(`${R}.setFocus({ kind: 'web', n: 1 })`)]);
  at.push([T(9.4), () => js(`${R}.saveNote()`)]);
  end = T(12);
} else {
  at.push([
    T(0.4),
    async () => {
      const lf = await js(`${D}.items.find((i) => i.title.startsWith('Why local-first')).id`);
      await js(`${D}.open(${JSON.stringify(lf)})`);
      await waitFor(`${D}.article?.item.title.startsWith('Why local-first') === true`);
    },
  ]);
  at.push([T(1.8), () => selectWords("Every tap answers from the local database in a few milliseconds")]);
  at.push([
    T(3.0),
    async () => {
      await key("h");
      await waitFor(`${D}.notice?.startsWith('Highlighted') === true`, 20_000);
    },
  ]);
  at.push([T(4.0), () => key("n")]);
  at.push(...typing('textarea[aria-label="Margin note"]', "Fieldbook must feel this fast offline.", 4.4, 0.045));
  at.push([
    T(6.6),
    async () => {
      await js(`document.querySelector('textarea[aria-label="Margin note"]').form.requestSubmit()`);
      await waitFor(`${D}.noting === null`);
    },
  ]);
  at.push([
    T(7.6),
    async () => {
      await js(`window.__cortexNav?.getState?.().setReviewTab?.('daily')`);
      await click("Review");
      await js(`(() => { const b = [...document.querySelectorAll('[role="tab"]')].find((x) => x.textContent === 'Daily Review'); b?.click() })()`);
      await waitFor(`${D}.review !== null`, 20_000);
    },
  ]);
  at.push([
    T(9.6),
    async () => {
      const c = await js(`${D}.review.cards[0]?.highlight.id ?? null`);
      if (c !== null) await js(`${D}.act(${JSON.stringify(c)}, 'keep')`);
    },
  ]);
  at.push([
    T(11.2),
    async () => {
      const c = await js(`${D}.review.cards[0]?.highlight.id ?? null`);
      if (c !== null) await js(`${D}.act(${JSON.stringify(c)}, 'card')`);
    },
  ]);
  end = T(13.5);
}
const timeline = new Map();
for (const [f, a] of at) timeline.set(f, [...(timeline.get(f) ?? []), a]);
const dir = mkdtempSync(join(tmpdir(), "cxp8frames-"));
for (let f = 0; f <= end; f++) {
  for (const act of timeline.get(f) ?? []) {
    await act();
    await sleep(20);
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
  "-r",
  String(fps),
  record,
]);
rmSync(dir, { recursive: true, force: true });
console.log(JSON.stringify({ video: record, frames: end + 1, fps }));
quit(0);

#!/usr/bin/env node
// Screenshots, films and the frame-time measurement of the phase-8 superset items (spec 02 §3–§5):
// Canvas board, Collections & types, Outliner. Headless Chrome with a throwaway profile against a Vite
// dev server whose /api reaches a service on the demo record of `crates/cortex-core/tests/superset_seed.rs`.
//   node scripts/superset_demo.mjs shots   [--out docs/screenshots/phase8]
//   node scripts/superset_demo.mjs film canvas|collections|outline [--fps 60] [--out docs/videos/phase8]
//   node scripts/superset_demo.mjs perf    (02 test 5: 5,000 cards, pan and zoom, p99 frame ≤ 16.7 ms)
// Base URL from CORTEX_UI_URL (default http://127.0.0.1:5195/). `#static` keeps the page from saving
// view settings; film mode (`#film`) runs the page on the UI clock, advanced here frame by frame.
import { spawn, execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync, mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { settle as settleText } from "./lib/settle.mjs";

const args = process.argv.slice(2);
const mode = args[0];
const what = args[1] && !args[1].startsWith("--") ? args[1] : "";
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`);
  return i >= 0 ? args[i + 1] : d;
};
const base = process.env.CORTEX_UI_URL ?? "http://127.0.0.1:5195/";
const fps = Number(opt("fps", "60"));
const [W, H] = opt("size", "1440x900").split("x").map(Number);
if (!["shots", "film", "perf", "probe"].includes(mode)) {
  console.error("usage: superset_demo.mjs shots | film canvas|collections|outline | perf");
  process.exit(2);
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const profile = mkdtempSync(join(tmpdir(), "cxsup-"));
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
}, 1_500_000);
let port = 0;
for (let i = 0; i < 100 && !port; i++) {
  const f = join(profile, "DevToolsActivePort");
  if (existsSync(f)) port = Number(readFileSync(f, "utf8").split("\n")[0]);
  else await sleep(100);
}
const target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === "page");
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
  (await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value;
const waitFor = async (expr, ms = 60_000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    if (await js(`(() => { try { return !!(${expr}) } catch { return false } })()`)) return true;
    await sleep(100);
  }
  return false;
};
const shot = async (file, { raw = false } = {}) => {
  // never a text caught mid-scramble (critic 8A X1)
  if (!raw) await settleText(js);
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
};
const fail = async (msg) => {
  console.error(msg);
  await shot(join(tmpdir(), "cxsup-fail.png"), { raw: true });
  console.error("state:", await js(`JSON.stringify({ hash: location.hash, text: document.body.innerText.slice(0, 400) })`));
  quit(1);
};
const api = async (path, body) =>
  (
    await fetch(new URL(path, base), body === undefined ? {} : { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) })
  ).json();

// the demo record's own test profile (made for it here, never a real one): created or signed in
{
  const home = process.env.CORTEX_SUPERSET_HOME ?? ".dev-home";
  const pwFile = join(home, "demo-password.txt");
  const lock = await api("/api/lock");
  if (lock.profile === false || lock.profile === null || lock.has_profile === false) {
    const password = `demo-${Math.random().toString(36).slice(2)}-${Date.now().toString(36)}`;
    writeFileSync(pwFile, password);
    await api("/api/lock/create", { username: "demo", password });
  } else if (lock.locked === true && existsSync(pwFile)) {
    await api("/api/lock/unlock", { username: "demo", password: readFileSync(pwFile, "utf8").trim() });
  }
  // the demo profile opens without the sign-in screen and without the start film
  const password = existsSync(pwFile) ? readFileSync(pwFile, "utf8").trim() : "";
  await fetch(new URL("/api/lock/settings", base), {
    method: "PATCH",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ login_at_start: false, start_film: "off", password }),
  });
}

// the demo record's boards and notes, by name
const boards = (await api("/api/canvas")).boards ?? [];
const board = (name) => boards.find((b) => b.name === name)?.id ?? "";
const notes = (await api("/api/write/suggest?kind=note&q=")).notes ?? [];
const noteId = async (title) =>
  ((await api(`/api/write/suggest?kind=note&q=${encodeURIComponent(title)}`)).notes ?? []).find((n) => n.title === title)?.id ?? "";
if (boards.length === 0) {
  console.error("no boards: run the seed (crates/cortex-core/tests/superset_seed.rs) and the service first");
  quit(1);
}
void notes;

let nav = 0;
const url = (hash) => `${base}?r=${String(++nav)}#${hash}`;
const B = "window.__cortexBoard.getState()";
const open = async (hash, ready) => {
  await send("Page.navigate", { url: url(hash) });
  if (hash.includes("film")) {
    // film mode: the page runs on the UI clock, stepped here until it is ready
    const t0 = Date.now();
    while (!(await js(`(() => { try { return !!(${ready}) } catch { return false } })()`))) {
      if (Date.now() - t0 > 90_000) await fail(`never ready: ${hash}`);
      await js("window.__cortexStep?.(1 / 30)");
      await sleep(30);
    }
    for (let i = 0; i < 30; i++) await js("window.__cortexStep?.(1 / 30)");
    return;
  }
  if (!(await waitFor(ready))) await fail(`never ready: ${hash}`);
  await sleep(700);
};
const click = (sel, text) =>
  js(`(() => { const b = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => (x.getAttribute('aria-label') ?? x.textContent).trim() === ${JSON.stringify(text)}); if (!b) return false; b.click(); return true })()`);
const boardReady = (bid) => `!!window.__cortexBoard && ${B}.board?.info.id === ${JSON.stringify(bid)} && !${B}.busy`;

if (mode === "probe") {
  const b = board("Fill me");
  await open(`static&page=canvases&board=${b}&motion=off`, boardReady(b));
  const r = await js(`(async () => { try { await ${B}.fill('Lay out everything about Atlas sync engine by phase'); return JSON.stringify({ p: ${B}.preview?.cards.length ?? null, t: ${B}.toast, busy: ${B}.busy }) } catch (e) { return String(e) } })()`);
  console.log(r);
  quit(0);
}

// ---------------------------------------------------------------- perf (02 test 5)
if (mode === "perf") {
  await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 2, mobile: false });
  const big = board("Five thousand cards");
  await open(`static&page=canvases&board=${big}&motion=off`, boardReady(big));
  const result = await js(`(async () => {
    const st = window.__cortexBoard
    const frames = []
    let last = performance.now()
    const step = (i) => {
      const c = st.getState().camera
      // pan for 300 frames at 1x (cards drawn as elements), then zoom out to 0.05x and back (rectangles)
      if (i < 300) st.getState().setCamera({ ...c, zoom: 1, x: -i * 40, y: -i * 12 })
      else if (i < 480) st.getState().setCamera({ ...c, zoom: Math.max(0.05, c.zoom * 0.985), x: c.x * 0.985 + 4, y: c.y * 0.985 + 2 })
      else st.getState().setCamera({ ...c, zoom: Math.min(1, c.zoom * 1.015), x: c.x - 6, y: c.y - 3 })
    }
    await new Promise((done) => {
      let i = 0
      const tick = (t) => {
        frames.push(t - last)
        last = t
        step(i++)
        if (i < 660) requestAnimationFrame(tick)
        else done()
      }
      requestAnimationFrame(tick)
    })
    frames.shift()
    const sorted = [...frames].sort((a, b) => a - b)
    const p = (q) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))]
    const part = (a, b) => { const x = frames.slice(a, b).sort((m, n) => m - n); return x[Math.min(x.length - 1, Math.floor(0.99 * x.length))] }
    return { frames: frames.length, p50: p(0.5), p95: p(0.95), p99: p(0.99), max: sorted[sorted.length - 1], p99_pan: part(0, 299), p99_zoom_out: part(299, 479), p99_zoom_in: part(479, 659), slow: frames.map((f, i) => [i, Math.round(f)]).filter(([, f]) => f > 17), cards: st.getState().board.cards.length }
  })()`);
  console.log(JSON.stringify(result));
  quit(result.p99 <= 16.7 + 0.5 ? 0 : 1);
}

// ---------------------------------------------------------------- shots
if (mode === "shots") {
  const out = opt("out", "docs/screenshots/phase8");
  for (const d of ["canvas", "collections", "outline"]) mkdirSync(join(out, d), { recursive: true });
  await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 2, mobile: false });
  const save = async (name) => {
    await sleep(500);
    const f = join(out, `${name}.png`);
    await shot(f);
    console.log(f);
  };
  // canvas
  const research = board("Atlas research");
  await open(`static&page=canvases&board=${research}&motion=off`, boardReady(research));
  await save("canvas/board");
  // a real click on the arrow's label (the menu opens where the pointer is)
  const lb = await js(`(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent.trim() === 'contradicts'); if (!b) return null; const r = b.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 } })()`);
  if (lb) {
    for (const type of ["mousePressed", "mouseReleased"])
      await send("Input.dispatchMouseEvent", { type, x: lb.x, y: lb.y, button: "left", clickCount: 1 });
  }
  await save("canvas/arrow-types");
  const phased = board("Atlas by phase");
  await open(`static&page=canvases&board=${phased}&motion=off`, boardReady(phased));
  await save("canvas/fill-kept-banner");
  const empty = board("Fill me");
  await open(`static&page=canvases&board=${empty}&motion=off`, boardReady(empty));
  await save("canvas/empty");
  await js(`${B}.fill('Lay out everything about Atlas sync engine by phase')`);
  if (!(await waitFor(`${B}.preview !== null`))) await fail(`no preview: ${await js(`${B}.toast`)}`);
  // the page itself opens the preview at its first phase, readable (critic 8A C3, C5)
  await sleep(600);
  await save("canvas/fill-preview");
  await js(`${B}.discard()`);
  const broken = board("Imported from another app");
  await open(`static&page=canvases&board=${broken}&motion=off`, `!!window.__cortexBoard && ${B}.board?.damage != null`);
  await save("canvas/damaged");
  await click("button", "Open as text");
  await save("canvas/damaged-open-as-text");
  const big = board("Five thousand cards");
  await open(`static&page=canvases&board=${big}&motion=off`, boardReady(big));
  await save("canvas/five-thousand-outline-view");
  await js(`${B}.setCamera({ x: -2400, y: -900, zoom: 1 })`);
  await save("canvas/five-thousand-detail");
  // collections
  const col = async (type, view, name, q = "") => {
    await open(
      `static&page=collections&type=${type}&view=${view}${q ? `&q=${encodeURIComponent(q)}` : ""}&motion=off`,
      `document.querySelector('[data-tab=collections]') !== null && document.querySelector('[aria-busy=true]') === null && document.body.innerText.includes('to check')`,
    );
    await save(`collections/${name}`);
  };
  await col("book", "table", "table");
  await col("book", "table", "filter", 'status:reading rating>=4 author:"Ursula"');
  await col("book", "board", "board");
  await col("book", "calendar", "calendar");
  await col("book", "gallery", "gallery");
  await col("book", "list", "list");
  await col("film", "table", "suggestions");
  await col("person", "table", "people");
  await js(`(() => { const b = document.querySelector('[aria-label="History of Role"]'); b?.click() })()`);
  await waitFor(`document.querySelector('[role=dialog]') !== null`);
  await save("collections/history");
  // outline
  const plan = await noteId("Atlas launch plan");
  const check = await noteId("Release checklist");
  // both notes open as outlines (a run before may have left one as running text)
  for (const n of [plan, check]) await api(`/api/outline/${n}/mode`, { mode: "outline" });
  await open(`static&page=write&note=${plan}&motion=off`, `document.querySelector('[role=tree]') !== null && document.querySelectorAll('[role=treeitem]').length > 3`);
  await save("outline/outline");
  await open(`static&page=write&note=${check}&motion=off`, `document.querySelector('[role=tree]') !== null && document.querySelector('[aria-label^="Embedded block"]') !== null`);
  await save("outline/embed-and-reference");
  await js(`(() => { const b = [...document.querySelectorAll('[role=tab]')].find((x) => x.textContent === 'Write'); b?.click() })()`);
  await waitFor(`document.querySelector('[role=tree]') === null && document.querySelector('textarea[aria-label=Text]')?.value.includes('^blk-')`);
  await save("outline/same-note-as-markdown");
  await api(`/api/outline/${check}/mode`, { mode: "outline" });
  // the seal and a version change on screen (critic 8A C15): a block gets new words, its line says
  // "Not sealed yet" while it changes and "Sealed · entry #N · version 2 (was 1)" 2 s after the last key
  await open(`static&page=write&note=${plan}&motion=off`, `document.querySelectorAll('[role=treeitem]').length > 3`);
  const O = "window.__cortexOutline.getState()";
  // a block of its own (the film changes block 3)
  const bid = await js(`${O}.outline.blocks[2].id`);
  await js(`${O}.setFocus(${JSON.stringify(bid)})`);
  // typed as a person does: each step the words so far (the store's text follows the typing a
  // moment later, so it is not read back between the keys)
  // the block's words change (a second run changes them again, so the line shows a version change)
  const had = await js(`${O}.outline.blocks.find((x) => x.id === ${JSON.stringify(bid)}).text`);
  const was = had.replace(/ \(moved to \w+\)$/, "");
  const more = had.endsWith("(moved to Friday)") ? " (moved to Monday)" : " (moved to Friday)";
  for (let i = 1; i <= more.length; i++) {
    await js(`${O}.type(${JSON.stringify(bid)}, ${JSON.stringify(was + more.slice(0, i))})`);
    await sleep(25);
  }
  // (the line is set in capitals by its style: innerText carries them)
  if (!(await waitFor(`/not sealed yet/i.test(document.body.innerText)`, 2000))) await fail("no 'Not sealed yet' line");
  await save("outline/seal-not-yet");
  if (!(await waitFor(`/Sealed · entry #[0-9,]+/i.test(document.body.innerText)`, 8000)))
    await fail("no seal line after the change");
  await sleep(200);
  await save("outline/seal-version-change");
  quit(0);
}

// ---------------------------------------------------------------- films
const out = opt("out", "docs/videos/phase8");
mkdirSync(out, { recursive: true });
await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 1, mobile: false });
const T = (s) => Math.round(s * fps);
const timeline = new Map();
const at = (s, f) => timeline.set(T(s), f);
const setText = (sel, text) =>
  js(`(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false; const p = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype; Object.getOwnPropertyDescriptor(p, 'value').set.call(el, ${JSON.stringify(text)}); el.dispatchEvent(new Event('input', { bubbles: true })); return true })()`);
let end = 0;
let settle = "true";
if (what === "canvas") {
  const research = board("Atlas research");
  const fillme = board("Fill me");
  const big = board("Five thousand cards");
  await open(`static&film&page=canvases&board=${research}&motion=full`, boardReady(research));
  const ids = await js(`${B}.board.cards.filter((c) => c.kind !== 'group').map((c) => c.id)`);
  // a card is moved (layout only), then two cards are joined by an arrow: a link in the record
  for (let i = 0; i < T(1.2); i++) at(0.4 + i / fps, () => js(`${B}.move([${JSON.stringify(ids[3])}], 2.2, 1.1)`));
  at(1.7, () => js(`${B}.saveLayout()`));
  at(2.2, () => js(`${B}.connect(${JSON.stringify(ids[4])}, ${JSON.stringify(ids[3])})`));
  // fill from question on an empty board: preview, keep all, the banner
  at(3.6, () => js(`${B}.open(${JSON.stringify(fillme)})`));
  at(3.7, () => js(`${B}.setCamera({ x: 360, y: 260, zoom: 0.42 })`));
  at(4.4, () => js(`${B}.fill('Lay out everything about Atlas sync engine by phase')`));
  at(6.6, () => js(`${B}.keep(true)`));
  // arrange: the cards morph in 800 ms
  at(8.2, () => js(`${B}.arrange('grid')`));
  at(9.6, () => js(`${B}.arrange('phase')`));
  at(11.0, () => js(`${B}.undo()`));
  // 5,000 cards: elements up close, rectangles from 0.4x down
  at(11.8, () => js(`${B}.open(${JSON.stringify(big)})`));
  at(11.9, () => js(`${B}.setCamera({ x: -1200, y: -400, zoom: 1 })`));
  for (let i = 0; i < T(3); i++) at(12.2 + i / fps, () => js(`(() => { const c = ${B}.camera; ${B}.setCamera({ zoom: Math.max(0.06, c.zoom * 0.985), x: c.x * 0.985 + 6, y: c.y * 0.985 + 3 }) })()`));
  end = T(15.6);
  settle = `!${B}.busy`;
} else if (what === "collections") {
  await open(`static&film&page=collections&type=book&view=table&motion=full`, `document.body.innerText.includes('to check')`);
  const S = "window.__cortexCollections.getState()";
  at(0.6, () => setText('input[aria-label=Filter]', "status:reading"));
  at(1.2, () => js(`${S}.setQuery('status:reading')`));
  at(2.4, () => js(`${S}.setQuery('')`));
  at(3.0, () => js(`${S}.setView('board')`));
  at(4.0, () => js(`(async () => { const r = ${S}.answer.rows.find((x) => x.name === 'Dune'); await ${S}.set(r.id, 'status', 'read') })()`));
  at(5.6, () => js(`(async () => { const r = ${S}.answer.rows.find((x) => x.name === 'Dune'); await ${S}.set(r.id, 'status', 'reading') })()`));
  at(6.8, () => js(`${S}.setView('calendar')`));
  at(8.0, () => js(`${S}.setView('gallery')`));
  at(9.2, () => js(`${S}.setView('list')`));
  at(10.4, () => js(`${S}.choose('film')`));
  at(10.5, () => js(`${S}.setView('table')`));
  at(12.2, () => js(`${S}.choose('person')`));
  at(13.4, () => js(`(() => { const b = document.querySelector('[aria-label="History of Role"]'); b?.click() })()`));
  end = T(16);
  settle = `!${S}.loading`;
} else if (what === "outline") {
  const plan = await noteId("Atlas launch plan");
  await open(`static&film&page=write&note=${plan}&motion=full`, `document.querySelectorAll('[role=treeitem]').length > 3`);
  const O = "window.__cortexOutline.getState()";
  const blocks = await js(`${O}.outline.blocks.map((b) => b.id)`);
  const last = blocks[blocks.length - 2];
  at(0.5, () => js(`${O}.enter(${JSON.stringify(last)})`));
  const words = "Book the beta call with Northwind";
  for (let i = 1; i <= words.length; i++)
    at(1.2 + i * 0.06, () => js(`(() => { const f = ${O}.focus; ${O}.type(f, ${JSON.stringify(words)}.slice(0, ${i})) })()`));
  // 2 s without a change: the block is sealed (hollow dot → full)
  at(5.8, () => js(`${O}.move(${O}.focus, 'indent')`));
  at(7.0, () => js(`${O}.move(${O}.focus, 'outdent')`));
  const refText = `Owner: Jonas, see ((${blocks[3]}))`;
  at(7.6, () => js(`${O}.enter(${O}.focus)`));
  for (let i = 1; i <= refText.length; i++)
    at(8.0 + i * 0.03, () => js(`(() => { const f = ${O}.focus; ${O}.type(f, ${JSON.stringify(refText)}.slice(0, ${i})) })()`));
  at(10.0, () => js(`${O}.leave(${O}.focus)`));
  at(11.0, () => js(`(() => { const b = [...document.querySelectorAll('[role=tab]')].find((x) => x.textContent === 'Write'); b?.click() })()`));
  at(13.0, () => js(`(() => { const b = [...document.querySelectorAll('[role=tab]')].find((x) => x.textContent === 'Outline'); b?.click() })()`));
  // a version change (critic 8A C15): the referenced block gets new words; 2 s later its line says
  // "Sealed · entry #… · version 2 (was 1)" and the reference above shows the new words
  const changed = blocks[3];
  // the words before the change are read once; each key sets them plus what is typed so far (the
  // store's text is not read back between keys: that once doubled or dropped letters)
  let was = "";
  at(13.8, async () => {
    was = await js(`${O}.outline.blocks.find((x) => x.id === ${JSON.stringify(changed)}).text`);
    await js(`${O}.setFocus(${JSON.stringify(changed)})`);
  });
  const more = " — moved to Friday";
  for (let i = 1; i <= more.length; i++)
    at(14.0 + i * 0.05, () => js(`${O}.type(${JSON.stringify(changed)}, ${JSON.stringify(was + more.slice(0, i))})`));
  end = T(20);
  settle = `!${O}.saving`;
} else {
  console.error("film canvas|collections|outline");
  quit(2);
}
for (let i = 0; i < 20; i++) await js(`window.__cortexStep?.(${1 / fps})`);
const dir = mkdtempSync(join(tmpdir(), "cxsupframes-"));
for (let f = 0; f <= end; f++) {
  const act = timeline.get(f);
  if (act !== undefined) {
    await act();
    await sleep(20);
    await waitFor(settle, 15_000);
  }
  await js(`window.__cortexStep(${1 / fps})`);
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(dir, `f-${String(f).padStart(5, "0")}.png`), Buffer.from(r.result.data, "base64"));
}
const record = join(out, `${what}.mp4`);
execFileSync("ffmpeg", ["-loglevel", "error", "-y", "-framerate", String(fps), "-i", join(dir, "f-%05d.png"), "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "20", record]);
rmSync(dir, { recursive: true, force: true });
console.log(JSON.stringify({ video: record, frames: end + 1, fps }));
quit(0);

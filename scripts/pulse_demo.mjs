#!/usr/bin/env node
// Screenshots and the demo film of Pulse (spec 12, phase 5), in headless Chrome against a Vite dev
// server whose /api reaches a service with the demo corpus.
//   node scripts/pulse_demo.mjs shots [--out docs/screenshots/phase5/pulse] [--hover TILE_ID]
//   node scripts/pulse_demo.mjs film --record docs/videos/phase5/pulse.mp4 [--fps 30] [--motion full]
//   node scripts/pulse_demo.mjs shots --theme paper|blueprint|crt   one Pulse still in that theme only
//   node scripts/pulse_demo.mjs cmd5 [--out dir]   the Brain, then ⌘5 pressed as keys: Pulse opens
// Every still waits for settle() (no number caught mid-flap, no text mid-scramble).
// Base URL from CORTEX_UI_URL (default http://localhost:5178/). Film mode (#film) runs the page on the
// UI clock, which this script advances frame by frame through window.__cortexStep: the entrance (tiles
// springing in, numbers counting, the hero line drawing), a live change (split-flaps), the wall
// springing out and back, the ticker flowing throughout.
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
const base = process.env.CORTEX_UI_URL ?? "http://localhost:5178/";
const fps = Number(opt("fps", "30"));
const motion = opt("motion", "full");
const [W, H] = opt("size", "1440x900").split("x").map(Number);
if (mode !== "shots" && mode !== "film" && mode !== "cmd5") {
  console.error(
    "usage: pulse_demo.mjs shots|film [--out dir] [--record out.mp4]",
  );
  process.exit(2);
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const profile = mkdtempSync(join(tmpdir(), "cxpulse-"));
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
  // let Chrome die before its profile is removed (it writes into it while it exits)
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 600);
  // Chrome may still write into its profile as it dies: a failed cleanup must not fail a finished run
  try {
    rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  } catch {}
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
  if (!file.includes("cxpulse-fail")) await settle(js);
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
};
const fail = async (msg) => {
  console.error(msg);
  await shot(join(tmpdir(), "cxpulse-fail.png"));
  console.error(
    "state:",
    await js(
      `JSON.stringify({ hash: location.hash, text: document.body.innerText.slice(0, 300) })`,
    ),
  );
  quit(1);
};
const enterKey = async () => {
  // CRT opens with the letter of the day (phase 8): a key goes on, as the letter says
  for (let i = 0; i < 50; i++) {
    if (await js(`!!document.querySelector('[aria-label="Letter of the day"]')`)) break;
    await sleep(100);
  }
  for (const type of ["keyDown", "keyUp"])
    await send("Input.dispatchKeyEvent", { type, key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 });
  await sleep(1500);
};
let nav = 0;
const url = (hash) => `${base}?r=${String(++nav)}#${hash}`;
const ready =
  "!!window.__cortexPulse && !!window.__cortexPulse.getState().data && !!document.querySelector('[data-tile]')";

if (mode === "shots") {
  const out = opt("out", "docs/screenshots/phase5/pulse");
  mkdirSync(out, { recursive: true });
  const take = async (name, hash, w = W, after = null) => {
    await send("Emulation.setDeviceMetricsOverride", {
      width: w,
      height: H,
      deviceScaleFactor: 2,
      mobile: false,
    });
    await send("Page.navigate", { url: url(`static&page=pulse&${hash}`) });
    if (!(await waitFor(ready))) await fail(`not ready: ${name}`);
    if (hash.includes("theme=crt")) await enterKey();
    // Full: let the entrance finish (tiles, counts, lines)
    await sleep(hash.includes("motion=full") ? 7000 : 1500);
    if (after !== null) {
      await js(after);
      await sleep(900);
    }
    const f = join(out, `${name}.png`);
    await shot(f);
    console.log(f);
  };
  const theme = opt("theme", "");
  if (theme !== "") {
    await take(`pulse-${theme}`, `motion=off&theme=${theme}`);
    quit(0);
  }
  await take("pulse-1440", "motion=full");
  await take("pulse-calm-1440", "motion=calm");
  await take("pulse-off-1440", "motion=off");
  await take("pulse-1000", "motion=off", 1000);
  await take("pulse-wall-1440", "motion=full&wall");
  // a real hover (the mouse moves onto the tile, as a person's would): source and calculation
  // (12 §2). The tile is named by --hover (default CONTEXT_SAVED); the shot fails if no hover opened.
  const hoverTile = opt("hover", "CONTEXT_SAVED");
  const hoverAt = async () => {
    const r = await js(
      `(() => { const b = document.querySelector('[data-tile="${hoverTile}"]').getBoundingClientRect(); return JSON.stringify([b.left + b.width / 2, b.top + b.height / 2]) })()`,
    );
    const [x, y] = JSON.parse(r);
    await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
    await sleep(400);
    const open = await js(
      `document.querySelector('[data-tile="${hoverTile}"]').hasAttribute('data-open')`,
    );
    if (!open) await fail(`no hover on ${hoverTile}`);
  };
  for (const w of [W, 1000]) {
    await send("Emulation.setDeviceMetricsOverride", {
      width: w,
      height: H,
      deviceScaleFactor: 2,
      mobile: false,
    });
    await send("Page.navigate", { url: url("static&page=pulse&motion=off") });
    if (!(await waitFor(ready))) await fail("not ready: hover");
    await sleep(900);
    await hoverAt();
    const f = join(out, `pulse-hover-source-${String(w)}.png`);
    await shot(f);
    console.log(f);
  }
  quit(0);
}

if (mode === "cmd5") {
  // ⌘5 from the Brain: real key events (the page's own shortcut handler), Pulse opens
  const out = opt("out", "docs/screenshots/phase5/pulse");
  mkdirSync(out, { recursive: true });
  await send("Emulation.setDeviceMetricsOverride", {
    width: W,
    height: H,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await send("Page.navigate", { url: url("static&motion=off") });
  if (!(await waitFor("window.__cortexReady === true"))) await fail("brain not ready");
  await sleep(3000);
  await shot(join(out, "cmd5-before-brain.png"));
  const key = (type) =>
    send("Input.dispatchKeyEvent", {
      type,
      key: "5",
      code: "Digit5",
      windowsVirtualKeyCode: 53,
      modifiers: 4,
    });
  await key("keyDown");
  await key("keyUp");
  if (!(await waitFor(ready))) await fail("⌘5 did not open Pulse");
  await sleep(1200);
  await shot(join(out, "cmd5-after-pulse.png"));
  console.log(join(out, "cmd5-after-pulse.png"));
  quit(0);
}

// film: a timeline of actions on the UI clock, one screenshot per frame
const record = opt("record", "docs/videos/phase5/pulse.mp4");
await send("Emulation.setDeviceMetricsOverride", {
  width: W,
  height: H,
  deviceScaleFactor: 1,
  mobile: false,
});
await send("Page.navigate", {
  url: url(`static&film&page=pulse&motion=${motion}`),
});
// the app boots on the UI clock: step it until the canvas and Pulse stand. The tiles mount when the
// service answers, so their entrance (on the same clock) is still to come when recording starts.
{
  const t0 = Date.now();
  while (!(await js(`(() => { try { return ${ready} } catch { return false } })()`))) {
    if (Date.now() - t0 > 90_000) await fail("Pulse never stood");
    await js("window.__cortexStep?.(1 / 30)");
    await sleep(30);
  }
}
const T = (s) => Math.round(s * fps);
// a live change: what the next snapshot of the service would bring (more tokens, a cent more, a recall)
const bump = `(() => {
  const st = window.__cortexPulse.getState(); const d = structuredClone(st.data);
  const fmt = (n) => n.toLocaleString('en-US');
  const add = (id, k) => { const t = d.tiles.find((x) => x.id === id); if (!t || t.value === null) return;
    const v = t.value + k; t.value = v; t.display = t.display.startsWith('$') ? '$' + v.toFixed(2) : fmt(v); };
  add('TOKENS_TODAY', 1284); add('SPEND_MONTH', 0.03); add('CONTEXT_SAVED', 412);
  d.hero.tokens_today += 1284; d.hero.tokens_display = fmt(d.hero.tokens_today);
  d.hero.recalls_today += 1; d.hero.recalls_display = fmt(d.hero.recalls_today);
  const now = new Date(); const hh = now.toTimeString().slice(0, 8);
  d.ticker.unshift({ at: Date.now(), kind: 'recall', text: hh + ' · Claude Code · recall · 31 entries · 22 ms' });
  window.__cortexPulse.setState({ data: d });
})()`;
const timeline = new Map([
  [T(4.4), bump],
  [T(6.4), `window.__cortexPulse.getState().setWall(true)`],
  [T(10.4), `window.__cortexPulse.getState().setWall(false)`],
]);
const end = T(12.4);
const dir = mkdtempSync(join(tmpdir(), "cxpframes-"));
for (let f = 0; f <= end; f++) {
  const act = timeline.get(f);
  if (act !== undefined) {
    await js(act);
    await sleep(30);
  }
  await js(`window.__cortexStep(${1 / fps})`);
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
  "18",
  record,
]);
rmSync(dir, { recursive: true, force: true });
console.log(JSON.stringify({ video: record, frames: end + 1, fps, motion }));
quit(0);

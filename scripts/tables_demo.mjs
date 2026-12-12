#!/usr/bin/env node
// Screenshots and the demo film of Numbers → table builder (phase 5), in headless Chrome against a
// Vite dev server whose /api reaches a service with the demo corpus.
//   node scripts/tables_demo.mjs shots [--out docs/screenshots/phase5/tables]
//   node scripts/tables_demo.mjs film --record docs/videos/phase5/tables.mp4 [--fps 30] [--motion full]
//   node scripts/tables_demo.mjs shots --theme paper|blueprint|crt   one table in that theme only
// Every still waits for settle() (no text caught mid-scramble).
// Base URL from CORTEX_UI_URL (default http://localhost:5178/). Film mode (#film) runs the page on the
// UI clock, which this script advances frame by frame through window.__cortexTables.step.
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
if (mode !== "shots" && mode !== "film") {
  console.error(
    "usage: tables_demo.mjs shots|film [--out dir] [--record out.mp4]",
  );
  process.exit(2);
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const profile = mkdtempSync(join(tmpdir(), "cxtables-"));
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
  if (!file.includes("cxtables-fail")) await settle(js);
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
};
const fail = async (msg) => {
  console.error(msg);
  await shot(join(tmpdir(), "cxtables-fail.png"));
  console.error(
    "state:",
    await js(
      `JSON.stringify({ hash: location.hash, tables: !!window.__cortexTables, busy: window.__cortexTables?.busy(), text: document.body.innerText.slice(0, 300) })`,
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
// a new query each time: a hash change alone would not reload the page
const url = (hash) => `${base}?r=${String(++nav)}#${hash}`;
const ready =
  "!!window.__cortexTables && !window.__cortexTables.busy() && !!window.__cortexTables.store.getState().table";
const open = async (hash, film) => {
  await send("Page.navigate", {
    url: url(
      `static&page=numbers&motion=${motion}${film ? "&film" : ""}&${hash}`,
    ),
  });
  if (film) {
    // the page runs on the UI clock: step it until the builder stands (the start, the first count)
    const t0 = Date.now();
    while (!(await js(`(() => { try { return ${ready} } catch { return false } })()`))) {
      if (Date.now() - t0 > 60_000) await fail("the table builder never became ready");
      await js("(window.__cortexTables?.step ?? window.__cortexStep)?.(1 / 30)");
      await sleep(30);
    }
    // let the first morph finish off camera
    for (let i = 0; i < 60; i++) await js("window.__cortexTables.step(1 / 30)");
  } else if (!(await waitFor(ready)))
    await fail("the table builder never became ready");
};

if (mode === "shots") {
  const out = opt("out", "docs/screenshots/phase5/tables");
  mkdirSync(out, { recursive: true });
  await send("Emulation.setDeviceMetricsOverride", {
    width: W,
    height: H,
    deviceScaleFactor: 2,
    mobile: false,
  });
  const theme = opt("theme", "");
  if (theme !== "") {
    await send("Page.navigate", {
      url: url(`static&page=numbers&motion=off&across=month&down=speaker&form=columns&theme=${theme}`),
    });
    if (!(await waitFor(ready))) await fail(`not ready: ${theme}`);
    if (theme === "crt") await enterKey();
    await sleep(600);
    await shot(join(out, `tables-${theme}.png`));
    console.log(join(out, `tables-${theme}.png`));
    quit(0);
  }
  // every form, frontal and turned (Off: no morph, the picture stands at once)
  const list = [
    ["table", "across=kind&down=project", 0, 0],
    ["columns", "across=month&down=speaker", 0, 0],
    ["bars", "across=month&down=project", 0, 0],
    ["heatmap", "across=hour&down=weekday", 0, 0],
    ["waves", "across=week&down=source", 0, 0],
    ["dots", "across=hour&down=weekday", 0, 0],
  ];
  for (const [form, axes] of list) {
    for (const [tag, yaw, pitch] of [
      ["front", 0, 0],
      ["turned", 32, 28],
    ]) {
      await send("Page.navigate", {
        url: url(`static&page=numbers&motion=off&${axes}&form=${form}`),
      });
      if (!(await waitFor(ready))) await fail(`not ready: ${form}`);
      await sleep(400);
      if (yaw !== 0 || pitch !== 0) {
        await js(`window.__cortexTables.orbit(${yaw}, ${pitch})`);
        await sleep(300);
      }
      const f = join(out, `${form}-${tag}.png`);
      await shot(f);
      console.log(f);
    }
  }
  // saved tables and an export toast
  await send("Page.navigate", {
    url: url(
      "static&page=numbers&motion=off&across=month&down=project&form=heatmap",
    ),
  });
  if (!(await waitFor(ready))) await fail("not ready: saved");
  await js(`(async () => {
    const st = window.__cortexTables.store.getState()
    const have = st.saved.map((s) => s.name)
    if (!have.includes('Projects by month')) await st.save('Projects by month')
    st.setSide('down')
  })()`);
  await sleep(600);
  const click = (text) =>
    js(`(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent === ${JSON.stringify(text)}); b?.click() })()`);
  const saved = async (ext) => {
    const ok = await waitFor(`document.querySelector('[role=status]')?.textContent.includes('.${ext}')`, 10_000);
    console.log(ext, ok ? await js(`document.querySelector('[role=status]').textContent`) : 'NOT SAVED');
  };
  // every export once: counts, PNG 2×, transparent PNG, then SVG for the picture
  await click("Export counts");
  await saved("csv");
  for (const k of ["PNG 2×", "Transparent PNG"]) {
    await click("Export picture");
    await sleep(150);
    await click(k);
    await sleep(1500);
    await saved("png");
  }
  await js(
    `(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent === 'Export picture'); b?.click() })()`,
  );
  await sleep(200);
  await js(
    `(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent === 'SVG'); b?.click() })()`,
  );
  await waitFor(`document.body.textContent.includes('Saved cortex-')`, 10_000);
  await sleep(300);
  await shot(join(out, "saved-and-export.png"));
  console.log(join(out, "saved-and-export.png"));
  // the lens with its saved tables (Brain)
  await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 2, mobile: false });
  await send("Page.navigate", { url: url("static&motion=off") });
  // the brain is ready when the canvas has drawn its points, not after a fixed time (critic round p5:
  // the shot caught the labels over a canvas that had not drawn yet)
  if (!(await waitFor("window.__cortexReady === true", 60_000))) await fail("the brain never stood");
  await sleep(2500);
  await js(
    `(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent === 'Saved tables'); b?.click() })()`,
  );
  await sleep(500);
  await shot(join(out, "lens-saved-tables.png"));
  console.log(join(out, "lens-saved-tables.png"));
  quit(0);
}

// film: a timeline of actions on the UI clock, one screenshot per frame
const record = opt("record", "docs/videos/phase5/tables.mp4");
await send("Emulation.setDeviceMetricsOverride", {
  width: W,
  height: H,
  deviceScaleFactor: 1,
  mobile: false,
});
await open("across=month&down=speaker&form=columns", true);
const T = (s) => Math.round(s * fps);
const store = "window.__cortexTables.store.getState()";
const timeline = new Map([
  [T(0.1), `${store}.setForm('columns')`],
  [T(2.6), `window.__cortexTables.orbit(34, 26)`],
  [T(4.6), `window.__cortexTables.swing(-260, 0)`],
  [T(6.6), `window.__cortexTables.front()`],
  [
    T(7.6),
    `${store}.setConfig({ across: { dim: 'hour' }, down: { dim: 'weekday' } }); ${store}.setForm('heatmap')`,
  ],
  [T(9.8), `window.__cortexTables.orbit(-28, 42)`],
  [T(12.0), `window.__cortexTables.front()`],
  [
    T(12.8),
    `${store}.setConfig({ across: { dim: 'week' }, down: { dim: 'source' } }); ${store}.setForm('waves')`,
  ],
  [T(14.6), `${store}.setScale('log')`],
  [T(15.4), `window.__cortexTables.orbit(26, 22)`],
  [T(17.6), `window.__cortexTables.front()`],
  [
    T(18.4),
    `${store}.setConfig({ across: { dim: 'hour' }, down: { dim: 'weekday' } }); ${store}.setForm('dots')`,
  ],
  [T(20.2), `window.__cortexTables.orbit(30, 30)`],
  [T(22.2), `window.__cortexTables.front()`],
  [
    T(23.0),
    `${store}.setConfig({ across: { dim: 'month' }, down: { dim: 'project' } }); ${store}.setForm('bars')`,
  ],
  // "Swap across and down": every cell moves to its mirrored place
  [
    T(24.6),
    `${store}.setConfig({ across: { dim: 'project' }, down: { dim: 'month' } })`,
  ],
  [T(26.2), `${store}.setForm('columns')`],
  [
    T(27.8),
    `${store}.setConfig({ across: { dim: 'kind' }, down: { dim: 'project' } }); ${store}.setForm('table')`,
  ],
  [T(29.6), `window.__cortexTables.orbit(22, 34)`],
  [
    T(31.4),
    `${store}.save('Projects by intent ' + new Date().toISOString().slice(11, 19))`,
  ],
  [T(32.4), `window.__cortexTables.front()`],
]);
const end = T(34.4);
const dir = mkdtempSync(join(tmpdir(), "cxtframes-"));
for (let f = 0; f <= end; f++) {
  const act = timeline.get(f);
  if (act !== undefined) {
    await js(act);
    // the numbers of a new configuration come from the service: the film waits for them, not the clock
    await sleep(30);
    await waitFor(ready, 20_000);
  }
  await js(`window.__cortexTables.step(${1 / fps})`);
  await js("new Promise((r) => setTimeout(r, 0))");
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

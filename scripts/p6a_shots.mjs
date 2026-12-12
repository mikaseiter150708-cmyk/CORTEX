#!/usr/bin/env node
// Phase-6 shots and films of agent A (anatomy polish, Pulse hero scenes), in headless Chrome on the real
// GPU against a Vite server whose /api reaches scripts/p6a_service.sh. Everything runs in film mode
// (#film: a virtual clock stepped frame by frame, the quality governor fixed at its top level), so a
// shot or film is the same on every run and on a busy Mac.
//
//   node scripts/p6a_shots.mjs <plan.json> [--out dir]
//
// A plan is a list of steps: { "url": "#hash" } loads the page (film mode added) and waits for the
// anatomy; { "eval": "js" } runs code in the page; { "step": s } advances s seconds of the film clock;
// { "shot": "name" } saves <out>/<name>.png; { "film": "name.mp4", "seconds": s, "eval"?: "js each frame
// with t" } records s seconds at 30 fps; { "probe": "js" } prints a value. Base URL from CORTEX_UI_URL
// (default http://localhost:5271/).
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

const args = process.argv.slice(2);
const plan = JSON.parse(readFileSync(args[0], "utf8"));
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`);
  return i >= 0 ? args[i + 1] : d;
};
const out = opt("out", ".");
const fps = 30;
const [W, H] = opt("size", "1440x900").split("x").map(Number);
const base = process.env.CORTEX_UI_URL ?? "http://localhost:5271/";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const profile = mkdtempSync(join(tmpdir(), "cxp6a-"));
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
}, 1_800_000);
let port = 0;
for (let i = 0; i < 100 && !port; i++) {
  const f = join(profile, "DevToolsActivePort");
  if (existsSync(f)) port = Number(readFileSync(f, "utf8").split("\n")[0]);
  else await sleep(100);
}
const page = (
  await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()
).find((t) => t.type === "page");
const ws = new WebSocket(page.webSocketDebuggerUrl);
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
const js = async (expr) => {
  const r = await send("Runtime.evaluate", {
    expression: expr,
    awaitPromise: true,
    returnByValue: true,
  });
  if (r.result?.exceptionDetails)
    console.error(
      "page error:",
      JSON.stringify(r.result.exceptionDetails).slice(0, 400),
    );
  return r.result?.result?.value;
};
const waitFor = async (expr, ms = 120_000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    if (
      await js(
        `(() => { try { return !!(${expr}) } catch { return false } })()`,
      )
    )
      return true;
    await sleep(150);
  }
  return false;
};
const step = async (s) => {
  const n = Math.max(1, Math.round(s * fps));
  for (let i = 0; i < n; i++) await js(`window.__cortexStep(${1 / fps})`);
};
const shot = async (file) => {
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
};
await send("Emulation.setDeviceMetricsOverride", {
  width: W,
  height: H,
  deviceScaleFactor: 2,
  mobile: false,
});
mkdirSync(out, { recursive: true });
let nav = 0;
for (const s of plan) {
  if (s.url !== undefined) {
    await send("Page.navigate", {
      url: `${base}?n=${String(++nav)}#film&${s.url.replace(/^#/, "")}`,
    });
    const ready = s.ready ?? "window.__cortexEngine?.layout?.dataCount > 0";
    // the page runs on the film clock: step it while the record loads
    await waitFor('typeof window.__cortexStep === "function"');
    const t0 = Date.now();
    let ok = false;
    while (Date.now() - t0 < 180_000) {
      if (
        await js(
          `(() => { try { return !!(window.__cortexReady === true && (${ready})) } catch { return false } })()`,
        )
      ) {
        ok = true;
        break;
      }
      await js(`window.__cortexStep(${1 / fps})`);
      await sleep(30);
    }
    if (!ok) {
      console.error(
        "page never became ready",
        await js("document.body.innerText.slice(0, 300)"),
      );
      quit(1);
    }
    await waitFor(
      '!document.body.innerText.includes("Connecting to the CORTEX")',
      20_000,
    );
    // the boot and the first settling on the film clock
    await step(s.settle ?? 3);
  }
  if (s.eval !== undefined && s.film === undefined)
    await js(`(async () => { ${s.eval} })()`);
  if (s.step !== undefined) await step(s.step);
  if (s.probe !== undefined)
    console.log("probe", JSON.stringify(await js(s.probe)));
  if (s.shot !== undefined) {
    const f = join(out, `${s.shot}.png`);
    await shot(f);
    console.log(f);
  }
  if (s.film !== undefined) {
    // film frames at device scale 1 (1440 × 900), stepped on the film clock
    await send("Emulation.setDeviceMetricsOverride", {
      width: W,
      height: H,
      deviceScaleFactor: 1,
      mobile: false,
    });
    const dir = mkdtempSync(join(tmpdir(), "cxp6af-"));
    const n = Math.round(s.seconds * fps);
    const wall = [];
    for (let f = 0; f < n; f++) {
      if (s.eval !== undefined) await js(`((t) => { ${s.eval} })(${f / fps})`);
      const t0 = Date.now();
      await js(`window.__cortexStep(${1 / fps})`);
      wall.push(Date.now() - t0);
      await shot(join(dir, `f-${String(f).padStart(5, "0")}.png`));
    }
    const file = join(out, s.film);
    mkdirSync(dirname(file), { recursive: true });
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
      file,
    ]);
    rmSync(dir, { recursive: true, force: true });
    console.log(JSON.stringify({ film: file, frames: n, load1: loadavg()[0] }));
    await send("Emulation.setDeviceMetricsOverride", {
      width: W,
      height: H,
      deviceScaleFactor: 2,
      mobile: false,
    });
  }
}
quit(0);

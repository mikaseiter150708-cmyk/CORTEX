#!/usr/bin/env node
// The themes film (08 §2.2, spec 14 §4, phase 5): the Brain with its lens goes through every theme the
// way a person switches them in Settings → Appearance (the 240 ms cross-fade of the colour tokens, the
// canvas re-reading them). Recorded on wall time (film mode would hold the cross-fade), every frame
// stamped, so the video keeps the real timing. Nothing of the owner is read: the theme is set on a debug
// record's view settings.
//   CORTEX_UI_URL=http://localhost:5213/ node scripts/themes_film.mjs [--record docs/videos/phase5/themes.mp4]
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

const args = process.argv.slice(2);
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`);
  return i >= 0 ? args[i + 1] : d;
};
const base = process.env.CORTEX_UI_URL ?? "http://localhost:5178/";
const fps = Number(opt("fps", "30"));
const motion = opt("motion", "full");
const [W, H] = opt("size", "1440x900").split("x").map(Number);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const profile = mkdtempSync(join(tmpdir(), "cxthemes-"));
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
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
};
const fail = async (msg) => {
  console.error(msg);
  await shot(join(tmpdir(), "cxthemes-fail.png"));
  console.error(
    "state:",
    await js(
      `JSON.stringify({ hash: location.hash, text: document.body.innerText.slice(0, 300) })`,
    ),
  );
  quit(1);
};
const record = opt("record", "docs/videos/phase5/themes.mp4");
await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 1, mobile: false });
await send("Page.navigate", { url: `${base}?r=themes#motion=${motion}` });
if (!(await waitFor("window.__cortexReady === true && !!window.__cortexViz"))) await fail("the brain never stood");
const set = (t) => js(`window.__cortexViz.getState().setView({ theme: ${JSON.stringify(t)} })`);
await set("original");
await sleep(2500);
const THEMES = ["original", "graphite", "pine", "ember", "paper", "blueprint", "high-contrast", "crt", "original"];
const HOLD = 2200;
const dir = mkdtempSync(join(tmpdir(), "cxtframes-"));
const stamps = [];
let n = 0;
// the compositor's own frames (screencast), each acknowledged so the next one comes
ws.addEventListener("message", (e) => {
  const m = JSON.parse(e.data);
  if (m.method !== "Page.screencastFrame") return;
  const f = `f-${String(n).padStart(5, "0")}.jpg`;
  writeFileSync(join(dir, f), Buffer.from(m.params.data, "base64"));
  stamps.push([f, m.params.metadata.timestamp * 1000]);
  n++;
  ws.send(JSON.stringify({ id: id++, method: "Page.screencastFrameAck", params: { sessionId: m.params.sessionId } }));
});
await send("Page.startScreencast", { format: "jpeg", quality: 90, everyNthFrame: 1 });
for (const t of THEMES) {
  await set(t);
  await sleep(t === "original" && n > 0 ? 1200 : HOLD);
}
await send("Page.stopScreencast");
await sleep(200);
// the concat list: each frame lasts until the next one was taken
const list = stamps
  .map(([f, at], i) => `file '${join(dir, f)}'\nduration ${(((stamps[i + 1]?.[1] ?? at + 66) - at) / 1000).toFixed(3)}`)
  .join("\n");
writeFileSync(join(dir, "list.txt"), `${list}\nfile '${join(dir, stamps[stamps.length - 1][0])}'\n`);
mkdirSync(dirname(record), { recursive: true });
execFileSync("ffmpeg", [
  "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i", join(dir, "list.txt"),
  "-vf", `fps=${fps},format=yuv420p`, "-c:v", "libx264", "-crf", "26", record,
]);
await set("original");
await sleep(300);
rmSync(dir, { recursive: true, force: true });
console.log(JSON.stringify({ video: record, frames: n }));
quit(0);

#!/usr/bin/env node
// Screenshots and 60-fps films of phase 8's launcher ⌥Space, plugins and importers (02 §1, §9, §10;
// D-079), on an invented record: a debug service (`dev-identity`) under target/p8launch/ with an
// invented home, fed only with the invented fixture exports of crates/cortex-core/tests/fixtures/ingest
// and the invented plugins of scripts/fixtures/p8plugins. No network, nothing of the person's.
// Headless Chrome with a throwaway profile against a Vite dev server (app/vite.p8demo.config.ts).
//   node scripts/p8_launch_demo.mjs setup            invented record, service, imports, plugins
//   node scripts/p8_launch_demo.mjs shots [--out docs/screenshots/phase8]
//   node scripts/p8_launch_demo.mjs film launcher|launcher-over|plugins|import [--record docs/videos/phase8/<n>.mp4]
// Staged parts, labelled as staged in the picture itself (critic 8A X7, X9):
//   launcher-over (film) and launcher/over-another-window.png (shots): the launcher's page placed over
//   a plain invented window in the headless browser — a composite, not the macOS global window.
//   plugins (film): "Allow and switch on…" is pressed; the Touch-ID sheet is a stand-in marked STAGED,
//   and the yes is signed with the debug build's public test key, as in `setup`.
// Every page opens as a reopened window (no start film, no "Welcome, Demo" in a film, critic 8A X10).
//   node scripts/p8_launch_demo.mjs stop
import { spawn, execFileSync } from "node:child_process";
import { createPrivateKey, createPublicKey, randomBytes, sign } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { settle } from "./lib/settle.mjs";

const args = process.argv.slice(2);
const mode = args[0];
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`);
  return i >= 0 ? args[i + 1] : d;
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
// One record for every phase-8 picture (agent S, round 3): CORTEX_P8_DIR names a neutral folder (no
// user name, no checkout path in any picture), CORTEX_P8_REC its record when that lies elsewhere, and
// CORTEX_P8_ATTACH=1 makes `setup` use the service already running on that record (started and signed
// in by scripts/p8_one_record.sh) instead of starting its own.
const demo = process.env.CORTEX_P8_DIR ?? join(root, "target/p8launch");
const rec = process.env.CORTEX_P8_REC ?? join(demo, "rec");
const home = process.env.CORTEX_P8_FAKEHOME ?? join(demo, "home");
const ATTACH = process.env.CORTEX_P8_ATTACH === "1";
const PORT = Number(process.env.CORTEX_P8_PORT ?? 7812);
const UI = Number(process.env.CORTEX_P8_UI ?? 5232);
// the invented exports lie in a neutral folder: no user name, no checkout path in any picture (critic 8A P1)
const EXP = process.env.CORTEX_P8_EXPORTS ?? "/tmp/cortex-demo/exports";
const FX = join(root, "crates/cortex-core/tests/fixtures/ingest");

// ---------- the service, over its socket (as the app) and over TCP (as the page) ----------
const uds = (method, path, body) =>
  new Promise((res, rej) => {
    const data = body === undefined ? "" : JSON.stringify(body);
    const r = http.request(
      { socketPath: join(rec, "run/cortexd.sock"), path, method, headers: { host: "cortexd", "content-type": "application/json", "content-length": Buffer.byteLength(data) } },
      (resp) => {
        let b = "";
        resp.on("data", (c) => (b += c));
        resp.on("end", () => res({ status: resp.statusCode, body: b ? JSON.parse(b) : null }));
      },
    );
    r.on("error", rej);
    r.end(data);
  });
const tcp = async (method, path, body) => {
  const token = readFileSync(join(rec, "api.token"), "utf8").trim();
  const port = readFileSync(join(rec, "api.port"), "utf8").trim();
  const r = await fetch(`http://127.0.0.1:${port}${path}`, {
    method,
    headers: { "x-cortex-token": token, "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  return { status: r.status, body: await r.json().catch(() => null) };
};

// the debug build's Touch-ID stand-in: the public test key of crates/cortex/tests/fixtures/la
const laKey = () =>
  createPrivateKey({ key: Buffer.from(readFileSync(join(root, "crates/cortex/tests/fixtures/la/dev_key.pk8.hex"), "utf8").trim(), "hex"), format: "der", type: "pkcs8" });
const confirmed = async (method, path, body) => {
  const c = await uds("POST", "/api/la/challenge", { request: { method, path, body } });
  if (c.status !== 200) throw new Error(`challenge ${path}: ${JSON.stringify(c.body)}`);
  const signature = sign("sha256", Buffer.from(`cortex-la-proof-v1\n${c.body.nonce}\n${c.body.purpose}`), laKey()).toString("hex");
  return uds(method, path, { ...body, la_proof: { nonce: c.body.nonce, signature } });
};
const waitJobs = async () => {
  for (let i = 0; i < 600; i++) {
    const j = await tcp("GET", "/api/jobs");
    const open = (j.body?.jobs ?? []).filter((x) => !["done", "cancelled", "failed", "dead"].includes(x.status));
    if (open.length === 0) return;
    await sleep(250);
  }
};

const EXPORTS = [
  "notion/export.zip",
  "tana/workspace.json",
  "capacities",
  "logseq",
  "roam/lena-graph.json",
  "heptabase",
  "mem/mems.json",
  "reflect/reflect-export.json",
  "mymind",
  "kindle/My Clippings.txt",
  "readwise/export.csv",
  "pocket/ril_export.html",
  "todoist/Atlas.csv",
  "things/main.sqlite",
];

async function setup() {
  if (!ATTACH && existsSync(join(rec, "cortex.db"))) throw new Error(`${rec} exists: run stop, delete target/p8launch, then setup`);
  mkdirSync(join(home, "Downloads"), { recursive: true });
  for (const e of [...EXPORTS, "day_one/export.zip"]) cpSync(join(FX, e), join(EXP, e), { recursive: true });
  if (!ATTACH) await startOwn();
  else await tcp("POST", "/api/lock/unlock", { username: "demo", password: readFileSync(join(rec, "demo-password.txt"), "utf8").trim() });
  await rest();
}

async function startOwn() {
  const env = {
    PATH: "/usr/bin:/bin",
    HOME: home,
    CORTEX_HOME: rec,
    CORTEX_KEY_SOURCE: "file",
    CORTEX_DEV: "1",
    CORTEX_DISCOVERY_HOME: home,
    CORTEX_SERVICE_LABEL: "app.cortex.p8launch-demo",
    CORTEX_DEV_CALLER: "app",
    MallocSpaceEfficient: "1",
  };
  const d = spawn(join(root, "target/debug/cortex"), ["daemon", "--port", String(PORT)], { env, detached: true, stdio: "ignore" });
  d.unref();
  writeFileSync(join(demo, "daemon.pid"), String(d.pid));
  for (let i = 0; i < 200 && !existsSync(join(rec, "api.port")); i++) await sleep(100);
  await sleep(800);
  // the record's own invented sign-in, kept only here
  const password = `demo-${randomBytes(12).toString("hex")}`;
  writeFileSync(join(rec, "demo-password.txt"), password, { mode: 0o600 });
  console.log("profile", (await tcp("POST", "/api/lock/create", { username: "demo", password, touch_id: false })).status);
  await tcp("PATCH", "/api/lock/settings", { login_at_start: false });
}

async function rest() {
  // the app's key for the Touch-ID proofs
  const jwk = createPublicKey(laKey()).export({ format: "jwk" });
  const point = Buffer.concat([Buffer.from([4]), Buffer.from(jwk.x, "base64url"), Buffer.from(jwk.y, "base64url")]).toString("hex");
  console.log("la key", (await uds("POST", "/api/la/key", { public_key: point })).status);
  // the comparison tools' exports, recognised by content
  for (const e of EXPORTS) {
    const r = await tcp("POST", "/api/import", { source: "auto", path: join(EXP, e) });
    console.log("import", e, r.status, r.status === 200 ? "" : JSON.stringify(r.body));
  }
  await waitJobs();
  for (const t of [
    "idea: a quiet launcher mode that only shows my own notes",
    "Decided: the Atlas beta stays private until the sync conflicts are fixed",
    "idea: Fieldbook could import Logseq journals as dated entries",
  ]) {
    await tcp("POST", "/api/add", { text: t, client: "launcher" });
  }
  // plugins: three granted, one waiting for its yes, one that will go over its memory
  const pl = join(demo, "plugins-src");
  cpSync(join(root, "crates/cortex-core/plugins/weekly-digest"), join(pl, "weekly-digest"), { recursive: true });
  cpSync(join(root, "scripts/fixtures/p8plugins"), pl, { recursive: true });
  mkdirSync(join(pl, "memory-hog"), { recursive: true });
  writeFileSync(join(pl, "memory-hog/cortex-plugin.json"), JSON.stringify({ id: "com.example.memory-hog", name: "Memory hog", version: "0.0.1", apiVersion: "1", author: "Invented Example", description: "Keeps everything it sees, forever.", main: "main.js", permissions: ["commands"], network: [], spaces: [] }));
  writeFileSync(join(pl, "memory-hog/main.js"), "const plugin = { async activate({ api }) { api.commands.register({ id: 'hog.run', title: 'Remember everything', run: async () => { const k = []; for (;;) k.push(new Array(1 << 20).fill(k.length)); } }); } };\nexport default plugin;\n");
  for (const p of ["weekly-digest", "reading-stats", "link-check", "calendar-peek", "memory-hog"]) {
    const r = await tcp("POST", "/api/plugins/install", { path: join(pl, p) });
    console.log("install", p, r.status);
    if (p === "calendar-peek") continue;
    const id = r.body.installed.plugin.key;
    const g = await confirmed("POST", `/api/plugins/${id}/grant`, { files_hash: r.body.installed.plugin.files_hash });
    console.log("grant", id, g.status, g.status === 200 ? "" : JSON.stringify(g.body));
  }
  console.log("digest", (await tcp("POST", "/api/plugins/com.example.weekly-digest/commands/weekly-digest.run", {})).body);
  console.log("hog", (await tcp("POST", "/api/plugins/com.example.memory-hog/commands/hog.run", {})).body);
  console.log("ready:", rec);
}

if (mode === "setup") {
  await setup();
  process.exit(0);
}
if (mode === "stop") {
  try {
    process.kill(Number(readFileSync(join(demo, "daemon.pid"), "utf8")), "SIGTERM");
  } catch {}
  process.exit(0);
}
if (mode !== "shots" && mode !== "film") {
  console.error("usage: p8_launch_demo.mjs setup | shots [--out dir] | film launcher|plugins|import [--record out.mp4] | stop");
  process.exit(2);
}

// ---------- the page: Vite with the demo proxy (its own, or CORTEX_UI_URL's), headless Chrome ----------
const vite = process.env.CORTEX_UI_URL
  ? null
  : spawn(join(root, "app/node_modules/.bin/vite"), ["--config", "vite.p8demo.config.ts"], {
      cwd: join(root, "app"),
      env: { ...process.env, CORTEX_DEMO_HOME: rec, CORTEX_DEMO_UI_PORT: String(UI) },
      stdio: "ignore",
    });
const base = process.env.CORTEX_UI_URL ?? `http://localhost:${UI}/`;
for (let i = 0; i < 100; i++) {
  try {
    if ((await fetch(base)).ok) break;
  } catch {}
  await sleep(200);
}
const profile = mkdtempSync(join(tmpdir(), "cxp8l-"));
const chrome = spawn(
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  ["--headless=new", "--use-angle=metal", "--hide-scrollbars", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--window-size=1440,900", "about:blank"],
  { stdio: "ignore" },
);
const quit = (code) => {
  try {
    chrome.kill("SIGKILL");
  } catch {}
  try {
    vite?.kill("SIGTERM");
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
const js = async (expr) => (await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value;
const waitFor = async (expr, ms = 30_000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    if (await js(`(() => { try { return !!(${expr}) } catch { return false } })()`)) return true;
    await sleep(80);
  }
  return false;
};
// every page opens as a window opened again (21 §1: no film, no "Welcome, Demo"): a film or a shot
// never cuts to the start film in the middle (critic 8A X10)
await send("Page.addScriptToEvaluateOnNewDocument", {
  source: "window.__CORTEX_WINDOW__ = Object.assign({}, window.__CORTEX_WINDOW__, { reopen: true })",
});
// the launcher window is 640 points wide: its stills are drawn at 2.25× so they are 1440 px wide
const size = (w, h, scale = 2) => send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: scale, mobile: false });
let nav = 0;
const go = async (hash, ready, ms = 30_000) => {
  await send("Page.navigate", { url: `${base}?r=${String(++nav)}#${hash}` });
  await sleep(400);
  if (ready !== undefined && !(await waitFor(ready, ms))) throw new Error(`not ready: ${hash}`);
  await sleep(500);
};
const shot = async (file, clip, { raw = false } = {}) => {
  // never a text caught mid-scramble (critic 8A X1)
  if (!raw) await settle(js);
  const r = await send("Page.captureScreenshot", { format: "png", ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
  console.log(file);
};
// typing into the launcher line as a person does (React hears `input`)
const setLine = (text) =>
  js(`(() => { const el = document.querySelector('input[aria-label="Launcher"]'); const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(el, ${JSON.stringify(text)}); el.dispatchEvent(new Event('input', { bubbles: true })); return true })()`);
const press = (key, meta = false) =>
  js(`(() => { const el = document.querySelector('input[aria-label="Launcher"]'); el.dispatchEvent(new KeyboardEvent('keydown', { key: ${JSON.stringify(key)}, metaKey: ${meta}, bubbles: true })); return true })()`);
const boxHeight = async () => Number((await js(`document.querySelector('[data-height]')?.dataset.height ?? '56'`)) ?? 56);
const LINE = 'document.querySelector(\'input[aria-label="Launcher"]\') !== null';
// X7, staged: the launcher's page over a plain invented window on an invented desktop, in this
// headless browser (1440 × 900). The label in the corner says what it is.
const stageOver = () =>
  js(`(() => {
    if (document.getElementById('cx-staged-desk')) return true
    const st = document.createElement('style')
    st.textContent = \`
      html, body { background: #5d6670 !important; }
      [data-launcher] { left: 400px !important; right: auto !important; top: 190px !important; width: 640px !important;
        box-shadow: 0 24px 64px rgba(0,0,0,.45); z-index: 3; }
      #cx-staged-desk { position: fixed; inset: 0; z-index: 0; font: 14px/1.55 Helvetica, Arial, sans-serif; }
      #cx-staged-desk .win { position: absolute; left: 150px; top: 70px; width: 1140px; height: 740px; border-radius: 10px;
        background: #f7f6f2; box-shadow: 0 20px 60px rgba(0,0,0,.35); overflow: hidden; color: #2a2a2a; }
      #cx-staged-desk .bar { height: 38px; background: #e6e4de; display: flex; align-items: center; gap: 8px; padding: 0 14px;
        border-bottom: 1px solid #d3d0c8; }
      #cx-staged-desk .dot { width: 12px; height: 12px; border-radius: 50%; background: #c9c6bf; }
      #cx-staged-desk .title { flex: 1; text-align: center; color: #6a675f; font-size: 13px; margin-right: 60px; }
      #cx-staged-desk .doc { padding: 40px 120px; }
      #cx-staged-desk .doc h1 { font-size: 22px; font-weight: 600; margin: 0 0 16px; }
      #cx-staged-desk .doc p { margin: 0 0 12px; max-width: 760px; }
      #cx-staged-label { position: fixed; right: 14px; bottom: 10px; z-index: 4; font: 11px/1 Menlo, monospace;
        color: #fff; background: rgba(0,0,0,.55); padding: 6px 8px; border-radius: 4px; letter-spacing: .04em; }
    \`
    document.head.appendChild(st)
    const d = document.createElement('div')
    d.id = 'cx-staged-desk'
    d.innerHTML = '<div class="win"><div class="bar"><span class="dot"></span><span class="dot"></span><span class="dot"></span>' +
      '<span class="title">Invented Writer — trip-notes.txt</span></div><div class="doc"><h1>Trip notes</h1>' +
      '<p>Train at 08:12, platform 4. Pick up the keys from the front desk before noon.</p>' +
      '<p>Ask about the late check-out. Bring the charger for the camera.</p>' +
      '<p>Lunch near the harbour; the museum closes at five on Sundays.</p></div></div>'
    document.body.insertBefore(d, document.body.firstChild)
    const l = document.createElement('div')
    l.id = 'cx-staged-label'
    l.textContent = 'STAGED · launcher page over an invented window (headless browser, not the macOS window)'
    document.body.appendChild(l)
    return true
  })()`);
// X9, staged: a stand-in for the app shell's Touch-ID step. The page asks the shell
// (`confirmed_call_command`); here the stand-in shows a sheet marked STAGED and holds the request until
// the film's timeline says yes; the yes is then signed with the debug build's public test key.
const stageTouchId = () =>
  js(`(() => {
    window.__TAURI_INTERNALS__ = { invoke: (cmd, args) => {
      if (cmd !== 'confirmed_call_command') return Promise.resolve(undefined)
      return new Promise((resolve) => {
        window.__cxStaged = { args, resolve }
        const sh = document.createElement('div')
        sh.id = 'cx-staged-touchid'
        sh.style.cssText = 'position:fixed;inset:0;z-index:9999;display:flex;align-items:flex-start;justify-content:center;background:rgba(0,0,0,.35)'
        sh.innerHTML = '<div style="margin-top:120px;width:380px;border-radius:12px;background:#ececec;color:#1d1d1d;' +
          'font:13px/1.45 Helvetica,Arial,sans-serif;box-shadow:0 24px 60px rgba(0,0,0,.5);padding:22px 24px;text-align:center">' +
          '<div style="font:11px/1 Menlo,monospace;letter-spacing:.08em;color:#fff;background:#b3261e;display:inline-block;padding:4px 7px;border-radius:3px;margin-bottom:14px">STAGED · DEBUG DEMO</div>' +
          '<div style="width:54px;height:54px;margin:0 auto 12px;border-radius:50%;border:3px solid #d14b5a"></div>' +
          '<div style="font-weight:600;margin-bottom:6px">CORTEX wants to allow “Calendar peek”</div>' +
          '<div>Touch ID or enter your password to allow this.</div>' +
          '<div style="margin-top:12px;color:#555;font-size:11px">A stand-in for the macOS sheet; the yes is signed with the debug build’s test key.</div></div>'
        document.body.appendChild(sh)
      })
    } }
    return true
  })()`);
const stagedYes = async () => {
  const a = await js(`JSON.stringify(window.__cxStaged?.args ?? null)`);
  if (a === "null" || a === undefined) throw new Error("the staged Touch-ID sheet was never asked");
  const { method, path, body } = JSON.parse(a);
  const r = await confirmed(method, path, body ?? {});
  await js(`(() => { document.getElementById('cx-staged-touchid')?.remove(); window.__cxStaged.resolve(${JSON.stringify({ status: r.status, body: r.body })}); delete window.__TAURI_INTERNALS__; return true })()`);
};
const lockState = async (locked) => {
  if (locked) await tcp("POST", "/api/lock/lock", {});
  else await tcp("POST", "/api/lock/unlock", { username: "demo", password: readFileSync(join(rec, "demo-password.txt"), "utf8").trim() });
};
await lockState(false);

try {
  if (mode === "shots") {
    const out = opt("out", "docs/screenshots/phase8");
    // ---------- launcher (02 §9) ----------
    await size(640, 480, 2.25);
    const L = (n) => join(out, "launcher", `${n}.png`);
    const boxShot = async (n) => {
      await sleep(400);
      await shot(L(n), { x: 0, y: 0, width: 640, height: await boxHeight() });
    };
    await go("launcher", LINE);
    await boxShot("empty");
    await setLine("atlas");
    await waitFor(`document.querySelectorAll('[role="option"]').length > 2`);
    await boxShot("search-atlas");
    await press("ArrowDown");
    await press("ArrowDown");
    await boxShot("search-selection");
    await setLine("> ");
    await waitFor(`document.querySelectorAll('[role="option"]').length > 3`);
    await boxShot("commands-with-plugins");
    await setLine("+ idea: the launcher answers from my own record first");
    await boxShot("capture-typed");
    await press("Enter");
    await waitFor(`document.body.innerText.includes('Sealed ')`);
    await boxShot("capture-sealed");
    await setLine("? what did I decide about the Atlas beta");
    await press("Enter");
    await waitFor(`document.querySelector('[aria-label="Answer"]') !== null && !document.body.innerText.includes('Writing')`, 900_000);
    await boxShot("ask-answer-with-sources");
    await setLine("save https://invented.test/slow-tools");
    await boxShot("save-url");
    // X7, staged composite (labelled in the picture): the launcher over an invented window
    await size(1440, 900, 1);
    await go("launcher", LINE);
    await stageOver();
    await setLine("? what did I decide about the Atlas beta");
    await press("Enter");
    await waitFor(`document.querySelector('[aria-label="Answer"]') !== null && !document.body.innerText.includes('Writing')`, 900_000);
    await sleep(400);
    await shot(L("over-another-window"));
    await size(640, 480, 2.25);
    await lockState(true);
    await go("launcher", `document.querySelector('[data-launcher="locked"]') !== null && document.body.innerText.includes('locked')`);
    await shot(L("locked-nothing-shown"), { x: 0, y: 0, width: 640, height: 56 });
    await lockState(false);
    // ---------- plugins (02 §10) ----------
    await size(1440, 900);
    const P = (n) => join(out, "plugins", `${n}.png`);
    await go("page=settings&part=plugins", `document.body.innerText.includes('Weekly Digest')`);
    await waitFor(`document.querySelector('iframe[sandbox="allow-scripts"]') !== null`);
    await sleep(800);
    await shot(P("settings-plugins"));
    await js(`document.querySelector('[data-plugin="com.example.calendar-peek"]')?.scrollIntoView({ block: 'center' })`);
    await shot(P("waiting-for-yes-rights"));
    await js(`document.querySelector('[data-plugin="com.example.memory-hog"]')?.scrollIntoView({ block: 'center' })`);
    await shot(P("stopped-over-memory"));
    // (its six reads once took longer than the default wait on a busy Mac)
    await go("page=settings&part=what can leave this mac", `document.body.innerText.includes('Plugin: ')`, 90_000);
    await shot(P("what-can-leave-plugin-domains"));
    await go("page=write", "document.body.innerText.length > 0");
    // ---------- import (02 §1, 04 §15) ----------
    const I = (n) => join(out, "import", `${n}.png`);
    await go("page=sources", `document.body.innerText.includes('Notion') || document.body.innerText.includes('notion')`);
    await sleep(800);
    await shot(I("sources-from-comparison-tools"));
    // one search, answers from several tools' exports (Capacities, Logseq, Roam, Tana); the chosen
    // answer's panel names its tool (critic 8A G4: never a bare brain)
    await go("q=offline mode", `document.querySelectorAll('[role=row]').length > 4`);
    await sleep(1500);
    await js(`[...document.querySelectorAll('[role=row]')].find((r) => r.innerText.includes('Offline mode first, then the share sheet'))?.click()`);
    await waitFor(`document.body.innerText.includes('PROOF') || document.body.innerText.includes('Proof')`);
    await sleep(1500);
    await shot(I("search-across-tools"));
    await size(640, 480, 2.25);
    await go("launcher", LINE);
    await setLine("deep focus");
    await waitFor(`document.querySelectorAll('[role="option"]').length > 0`);
    await sleep(300);
    await shot(I("launcher-kindle-and-readwise-once"), { x: 0, y: 0, width: 640, height: await boxHeight() });
    quit(0);
  }

  // ---------- films: actions at frames, every frame captured ----------
  const which = args[1];
  const fps = Number(opt("fps", "60"));
  const record = opt("record", `docs/videos/phase8/${which}.mp4`);
  const T = (s) => Math.round(s * fps);
  const at = [];
  let end = 0;
  const typing = (text, from, every = 0.06) => [...text].map((_, i) => [T(from + i * every), () => setLine(text.slice(0, i + 1))]);
  if (which === "launcher") {
    await size(640, 480, 1);
    await go("launcher", LINE);
    at.push(...typing("atlas", 0.5, 0.12));
    at.push([T(1.6), () => press("ArrowDown")], [T(2.0), () => press("ArrowDown")]);
    at.push(...typing("+ idea: offline first for the launcher too", 2.8, 0.045));
    at.push([T(5.0), () => press("Enter")]);
    at.push(...typing("? what did I decide about the Atlas beta", 6.0, 0.045));
    // the film waits for the answer before its next frame (the model writes it; the clock stands)
    at.push([T(8.0), async () => { await press("Enter"); await waitFor(`document.querySelector('[aria-label="Answer"]') !== null`, 900_000); }]);
    at.push(...typing("> week", 10.4, 0.1));
    end = T(12.5);
  } else if (which === "launcher-over") {
    // X7, staged composite: the launcher over an invented window (the label says so in every frame)
    await size(1440, 900, 1);
    await go("launcher", LINE);
    await stageOver();
    await settle(js);
    at.push(...typing("? what did I decide about the Atlas beta", 0.8, 0.045));
    at.push([T(3.0), async () => { await press("Enter"); await waitFor(`document.querySelector('[aria-label="Answer"]') !== null`, 900_000); }]);
    end = T(6.5);
  } else if (which === "plugins") {
    await size(1440, 900, 1);
    await go("page=settings&part=plugins", `document.body.innerText.includes('Weekly Digest')`);
    await settle(js);
    const click = (t, within) =>
      js(`(() => { const root = ${within ? `document.querySelector('[data-plugin="${within}"]')` : "document"}; const b = [...(root?.querySelectorAll('button') ?? [])].find((x) => x.textContent.trim() === ${JSON.stringify(t)}); b?.click(); return !!b })()`);
    const centre = (k) => js(`document.querySelector('[data-plugin="${k}"]')?.scrollIntoView({ behavior: 'instant', block: 'center' })`);
    at.push([T(1.5), () => click("Write weekly digest")]);
    at.push([T(3.2), () => centre("com.example.reading-stats")]);
    // X9: the waiting plugin's yes, pressed on screen; the Touch-ID sheet is a stand-in marked STAGED
    at.push([T(5.0), () => centre("com.example.calendar-peek")]);
    at.push([T(6.0), () => stageTouchId()]);
    at.push([T(6.2), () => click("Allow and switch on…", "com.example.calendar-peek")]);
    at.push([T(8.2), () => stagedYes()]);
    at.push([T(10.5), () => centre("com.example.memory-hog")]);
    end = T(12.5);
  } else if (which === "import") {
    await size(1440, 900, 1);
    await go("page=sources", `document.body.innerText.includes('Notion')`);
    await settle(js);
    at.push([T(2.0), () => tcp("POST", "/api/import", { source: "auto", path: join(EXP, "day_one/export.zip") })]);
    // the search is typed into the window, no reload: the film never cuts away (critic 8A X10)
    const search = (text) =>
      js(`(() => { const el = document.querySelector('input[aria-label="Ask or search"]'); const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(el, ${JSON.stringify(text)}); el.dispatchEvent(new Event('input', { bubbles: true })); return true })()`);
    at.push(..."Atlas".split("").map((_, i) => [T(5.0 + i * 0.12), () => search("Atlas".slice(0, i + 1))]));
    end = T(10);
  } else {
    throw new Error("film launcher|launcher-over|plugins|import");
  }
  const timeline = new Map();
  for (const [f, a] of at) timeline.set(f, [...(timeline.get(f) ?? []), a]);
  const dir = mkdtempSync(join(tmpdir(), "cxp8lframes-"));
  for (let f = 0; f <= end; f++) {
    for (const act of timeline.get(f) ?? []) await act();
    await js("new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0)))");
    const r = await send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(dir, `f-${String(f).padStart(5, "0")}.png`), Buffer.from(r.result.data, "base64"));
  }
  mkdirSync(dirname(record), { recursive: true });
  execFileSync("ffmpeg", ["-loglevel", "error", "-y", "-framerate", String(fps), "-i", join(dir, "f-%05d.png"), "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "20", "-r", String(fps), record]);
  rmSync(dir, { recursive: true, force: true });
  console.log(JSON.stringify({ video: record, frames: end + 1, fps }));
  quit(0);
} catch (e) {
  console.error(e);
  await shot(join(tmpdir(), "cxp8l-fail.png"), undefined, { raw: true });
  console.error(await js(`document.body.innerText.slice(0, 800)`));
  quit(1);
}

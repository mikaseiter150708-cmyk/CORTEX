#!/usr/bin/env node
// Phase-6 "alive" shots and films (rework L, D-087): one debug service (features test-unlock +
// dev-identity) on an invented record in a neutral short folder, the demo corpus and the living demo
// state of `POST /api/p6l/demo` (a brief with lessons, bridges and a forgotten idea; strength and an
// archive with undo; drift, breaks and comebacks; the proxy with one invented app; git and mail
// traces of a day; witnesses on an entry; Range numbers; AI use for the energy tiles).
//
//   CORTEX_DEMO_HOME=/tmp/cxl/home node scripts/p6l_alive.mjs setup
//   CORTEX_DEMO_HOME=/tmp/cxl/home CORTEX_UI_URL=http://localhost:5273/ node scripts/p6l_alive.mjs shots --out dir
//
// The page is the Vite dev server of this checkout (app/, `CORTEX_DEV_HOME` pointing at the same home).
// Nothing here touches the real record, the real home folder or the network.
import { spawn } from "node:child_process";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
  mkdirSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const args = process.argv.slice(2);
const mode = args[0];
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`);
  return i >= 0 ? args[i + 1] : d;
};
const home = process.env.CORTEX_DEMO_HOME ?? "/tmp/cxl/home";
const base = process.env.CORTEX_UI_URL ?? "http://localhost:5273/";
const token = readFileSync(join(home, "api.token"), "utf8").trim();
const apiPort = readFileSync(join(home, "api.port"), "utf8").trim();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const api = async (method, path, body) => {
  const r = await fetch(`http://127.0.0.1:${apiPort}${path}`, {
    method,
    headers: { "x-cortex-token": token, "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const t = await r.text();
  if (r.status >= 400)
    throw new Error(`${method} ${path}: ${r.status} ${t.slice(0, 400)}`);
  return t === "" ? null : JSON.parse(t);
};

const pwFile = join(home, "demo-password.txt");
async function signIn() {
  const lock = await api("GET", "/api/lock");
  if (!existsSync(pwFile)) {
    const password = `demo-${Math.random().toString(36).slice(2)}-${Date.now().toString(36)}`;
    writeFileSync(pwFile, password, { mode: 0o600 });
    await api("POST", "/api/lock/create", { username: "demo", password });
  } else if (lock.locked === true) {
    await api("POST", "/api/lock/unlock", {
      username: "demo",
      password: readFileSync(pwFile, "utf8").trim(),
    });
  }
  const password = readFileSync(pwFile, "utf8").trim();
  await api("PATCH", "/api/lock/settings", {
    login_at_start: false,
    start_film: "off",
    password,
  });
}

if (mode === "setup") {
  await signIn();
  const st = await api("GET", "/api/status");
  if ((st.counts?.records ?? 0) === 0) {
    console.log("installing the demo corpus…");
    console.log(JSON.stringify(await api("POST", "/api/demo/install", {})));
  }
  if (!args.includes("--no-seed"))
    console.log(
      JSON.stringify(await api("POST", "/api/p6l/demo", {})).slice(0, 2000),
    );
  // three named notes for the write editor's [[ links (once)
  const have = await api("GET", "/api/write/suggest?kind=note&q=poster");
  if ((have.notes ?? []).length === 0) {
    for (const [title, body] of [
      [
        "Poster print run",
        "Run of 4,000 on matt paper. Files go to the printer one week before.",
      ],
      [
        "Pottery glaze tests",
        "Blue cracks on thin walls; a slower ramp above 600 degrees helps.",
      ],
      [
        "Planning the yearly booklet",
        "Pick twelve notes, one per month, and print them small.",
      ],
    ]) {
      await api("POST", "/api/write/notes", { title, body });
    }
  }
  process.exit(0);
}

// ---------------------------------------------------------------- the browser
await signIn();
const [W, H] = opt("size", "1440x900").split("x").map(Number);
const profile = mkdtempSync(join(tmpdir(), "cxp6l-"));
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
  try {
    rmSync(profile, { recursive: true, force: true });
  } catch {}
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
    await sleep(150);
  }
  return false;
};
// no text caught mid-scramble: the page's text stands still for `ms`
const settle = async (ms = 1200, max = 20_000) => {
  const t0 = Date.now();
  let last = "";
  let since = Date.now();
  while (Date.now() - t0 < max) {
    const now = await js("document.body.innerText");
    if (now !== last) {
      last = now;
      since = Date.now();
    } else if (Date.now() - since >= ms) return;
    await sleep(150);
  }
};
await send("Emulation.setDeviceMetricsOverride", {
  width: W,
  height: H,
  deviceScaleFactor: 2,
  mobile: false,
});
await send("Page.enable");
let loads = 0;
const go = async (hash, wait = "window.__cortexReady === true") => {
  // a fresh load each time (a hash change alone does not reload the page)
  await send("Page.navigate", {
    url: `${base}?shot=${String(++loads)}#static&${hash}`,
  });
  await sleep(400);
  if (!(await waitFor(wait))) throw new Error(`never ready: ${hash}`);
  await waitFor(
    '!document.body.innerText.includes("Connecting to the CORTEX")',
    20_000,
  );
  // never the start screen: the brain's "… are loading" line has gone
  await waitFor('!document.body.innerText.includes("are loading")', 60_000);
};
const shot = async (file, clip) => {
  const r = await send(
    "Page.captureScreenshot",
    clip ? { format: "png", clip: { ...clip, scale: 1 } } : { format: "png" },
  );
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
  console.log(file);
};

if (mode === "shots") {
  const out = opt("out", "docs/screenshots/phase6");
  mkdirSync(out, { recursive: true });
  const only = opt("only", "");
  const want = (n) => only === "" || only.split(",").includes(n);
  // ids the demo state made: the witnessed mail entry, the day, a note to write in
  const today = new Date();
  const p2 = (n) => String(n).padStart(2, "0");
  const day = `${today.getFullYear()}-${p2(today.getMonth() + 1)}-${p2(today.getDate())}`;
  const d = await api("GET", `/api/p6b/day/${day}`);
  const mail = d.tracks
    .find((t) => t.track === "mail")
    ?.items.find((i) => (i.line ?? "").includes("Poster print run"));
  const sug = await api("GET", "/api/write/suggest?kind=note&q=booklet");
  const note = sug.notes?.[0]?.id ?? "";
  const noteBody =
    note === "" ? "" : (await api("GET", `/api/write/notes/${note}`)).body;
  const ctx = { day, witnessed: mail?.id ?? "", note, noteBody };
  const S = (await import("./p6l_shots.mjs")).default(ctx);
  for (const s of S) {
    if (!want(s.name)) continue;
    if (s.url !== undefined) {
      await send("Page.navigate", {
        url: `${base}${s.url}?shot=${String(++loads)}`,
      });
      await sleep(600);
      await waitFor(s.wait ?? "true");
    } else await go(s.hash, s.wait);
    await sleep(s.delay ?? 1500);
    // `ready`: what the page must show before the shot's action runs
    if (s.ready !== undefined && !(await waitFor(s.ready, 90_000)))
      console.error(`${s.name}: never ${s.ready}`);
    // `file`: a local file put into a file input the way a person picks one (CDP), e.g. a fixture proof
    if (s.file) {
      const doc = await send("DOM.getDocument", {});
      const q = await send("DOM.querySelector", {
        nodeId: doc.result.root.nodeId,
        selector: s.file.selector,
      });
      await send("DOM.setFileInputFiles", {
        nodeId: q.result.nodeId,
        files: [join(process.cwd(), s.file.path)],
      });
    }
    if (s.act) await js(s.act);
    await sleep(s.after ?? 600);
    if (s.act2) await js(s.act2);
    await sleep(s.after2 ?? 0);
    // `until`: the page's own content has arrived (a slow answer, a check that runs)
    if (s.until !== undefined && !(await waitFor(s.until, 90_000)))
      console.error(`${s.name}: never ${s.until}`);
    await settle(s.settle ?? 1200);
    const probe = s.probe ? await js(s.probe) : null;
    if (probe !== null) console.log(s.name, JSON.stringify(probe));
    await shot(join(out, `${s.name}.png`), s.clip);
  }
  quit(0);
}
console.error("usage: p6l_alive.mjs setup | shots [--out dir] [--only a,b]");
quit(2);

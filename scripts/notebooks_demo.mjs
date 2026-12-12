#!/usr/bin/env node
// Screenshots and the demo film of Lab → Notebooks (phase 8, spec 15 B), in headless Chrome against a
// Vite dev server whose /api reaches a service with the demo corpus and a notebook on it.
//   node scripts/notebooks_demo.mjs shots [--out docs/screenshots/phase8/notebooks] [--nb nbk_…]
//   node scripts/notebooks_demo.mjs film --record docs/videos/phase8/notebooks.mp4 [--fps 30] [--motion full]
// Base URL from CORTEX_UI_URL (default http://localhost:5178/). Film mode (#film) runs the page on the
// UI clock, which this script advances frame by frame through window.__cortexStep.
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
if (mode !== "shots" && mode !== "film" && mode !== "setup") {
  console.error(
    "usage: notebooks_demo.mjs setup [--model] | shots|film [--out dir] [--record out.mp4] [--nb id]",
  );
  process.exit(2);
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// setup: the invented record of scripts/p8n_service.sh gets its demo profile, the demo corpus and the
// notebook "Atlas sync engine" over six conversations of the corpus (chosen by the corpus's own truth
// lines: a number that changed, a view that changed, a question answered later); with --model the
// test build's route switches the record to the built-in model (D-081).
if (mode === "setup") {
  const home = process.env.CORTEX_DEMO_HOME ?? "target/p8n-home";
  const token = readFileSync(join(home, "api.token"), "utf8").trim();
  const apiPort = readFileSync(join(home, "api.port"), "utf8").trim();
  // node:http, not fetch: a model call may take minutes, longer than fetch waits for headers
  const { request } = await import("node:http");
  const api = (method, path, body) =>
    new Promise((resolve, reject) => {
      const data = body === undefined ? undefined : JSON.stringify(body);
      const req = request(
        { host: "127.0.0.1", port: Number(apiPort), path, method, headers: { "x-cortex-token": token, "content-type": "application/json" } },
        (res) => {
          let buf = "";
          res.on("data", (c) => (buf += c));
          res.on("end", () => {
            let v = {};
            try {
              v = JSON.parse(buf);
            } catch {}
            if ((res.statusCode ?? 500) >= 400) reject(new Error(`${method} ${path}: ${res.statusCode} ${buf.slice(0, 300)}`));
            else resolve(v);
          });
        },
      );
      req.on("error", reject);
      if (data !== undefined) req.write(data);
      req.end();
    });
  const pwFile = join(home, "demo-password.txt");
  const lock = await api("GET", "/api/lock");
  if (!existsSync(pwFile)) {
    const password = `demo-${Math.random().toString(36).slice(2)}-${Date.now().toString(36)}`;
    writeFileSync(pwFile, password, { mode: 0o600 });
    await api("POST", "/api/lock/create", { username: "demo", password });
  } else if (lock.locked === true) {
    await api("POST", "/api/lock/unlock", { username: "demo", password: readFileSync(pwFile, "utf8").trim() });
  }
  const password = readFileSync(pwFile, "utf8").trim();
  await api("PATCH", "/api/lock/settings", { login_at_start: false, start_film: "off", password });
  const have = await api("GET", "/api/notebooks");
  if ((have.notebooks ?? []).length === 0) {
    console.log("installing the demo corpus…");
    console.log(JSON.stringify(await api("POST", "/api/demo/install", {})));
    // the conversations to read, found by the corpus's truth lines
    const corpus = readFileSync(process.env.CORTEX_DEMO_CORPUS ?? "demo/out/corpus.ndjson", "utf8")
      .split("\n")
      .filter((l) => l !== "")
      .map((l) => JSON.parse(l));
    const recConv = new Map();
    const convRecs = new Map();
    for (const v of corpus) {
      if (v.$type !== "record") continue;
      recConv.set(v.id, v.conversation);
      convRecs.set(v.conversation, [...(convRecs.get(v.conversation) ?? []), v]);
    }
    const convs = new Map(corpus.filter((v) => v.$type === "conversation").map((v) => [v.id, v]));
    const threads = corpus.filter((v) => v.$type === "truth" && v.object === "thread" && v.project === "atlas");
    const facts = corpus.filter((v) => v.$type === "truth" && v.object === "fact" && v.subject === "Atlas sync engine");
    const want = [];
    const tags = new Map();
    const add = (rec, tag) => {
      const c = recConv.get(rec);
      if (c === undefined) return;
      if (!want.includes(c)) want.push(c);
      if (tag !== undefined) tags.set(tag, c);
    };
    for (const t of threads)
      t.evidence.forEach((e, i) => add(e, t.first.startsWith("Ben says") ? (i === 0 ? "a" : "b") : undefined));
    for (const f of facts) for (const e of f.evidence) if (e !== null) add(e);
    const day = (ms) => new Date(ms).toISOString().slice(0, 10);
    const ids = [];
    const pair = {};
    for (const c of want.slice(0, 7)) {
      const conv = convs.get(c);
      const recs = convRecs.get(c) ?? [];
      const last = recs[recs.length - 1];
      const cands = (await api("GET", `/api/notebooks/candidates?q=${encodeURIComponent(conv.title)}&limit=50`)).candidates;
      const hit = cands.find(
        (x) => x.type === "conversation" && x.label === conv.title && x.detail.endsWith(`${String(recs.length)} messages`),
      );
      if (hit === undefined) console.error(`not found: ${conv.title} (${day(Date.parse(last.claimed_at))})`);
      else {
        if (!ids.includes(hit.id)) ids.push(hit.id);
        for (const [tag, conv2] of tags) if (conv2 === c) pair[tag] = hit.id;
      }
    }
    const nb = (await api("POST", "/api/notebooks", { title: "Atlas sync engine" })).notebook;
    for (const id of ids) await api("POST", `/api/notebooks/${nb.id}/sources`, { id });
    // the last one switched off: it is not read and says so
    const last = ids[ids.length - 1];
    if (last !== undefined) await api("PATCH", `/api/notebooks/${nb.id}/sources/${last}`, { enabled: false });
    writeFileSync(join(home, "p8n-notebook.json"), JSON.stringify({ notebook: nb.id, compare: pair }));
    console.log(JSON.stringify({ notebook: nb.id, sources: ids.length, compare: pair }));
  }
  if (args.includes("--model")) console.log(JSON.stringify(await api("POST", "/api/builtin/test-local", {})));
  // --make: the studio outputs the shots show, made once here (each is one model call when a model is
  // on); an output the rules laid out because the model could not run is deleted and asked again, twice
  if (args.includes("--make")) {
    const { notebook: nbid, compare } = JSON.parse(readFileSync(join(home, "p8n-notebook.json"), "utf8"));
    const only = opt("only", "");
    const jobs = [
      ["mindmap", {}],
      ["quiz", { count: 6 }],
      ["gaps", {}],
      ["compare", { a: compare.a, b: compare.b }],
      ["audio", { minutes: 3, tone: "casual", language: "en" }],
      ["briefing", {}],
      ["slides", {}],
    ].filter(([k]) => only === "" || only.split(",").includes(k));
    // made again: the earlier output of that kind goes (Saved shows each kind once anyway)
    const before = (await api("GET", `/api/notebooks/${nbid}`)).notebook.outputs;
    for (const [kind] of jobs)
      for (const o of before.filter((x) => x.kind === kind)) await api("DELETE", `/api/notebooks/${nbid}/outputs/${o.id}`);
    for (const [kind, options] of jobs) {
      for (let attempt = 0; attempt < 8; attempt++) {
        const t0 = Date.now();
        const o = (await api("POST", `/api/notebooks/${nbid}/studio/${kind}`, { options })).output;
        const made = o.body.made ?? {};
        console.log(`${kind}: ${made.by} in ${String(Math.round((Date.now() - t0) / 1000))} s · ${made.note}`);
        const modelKind = ["mindmap", "quiz", "gaps", "compare", "audio"].includes(kind);
        if (!args.includes("--model") || !modelKind || made.by === "model") break;
        await api("DELETE", `/api/notebooks/${nbid}/outputs/${o.id}`);
        // a model that waits for memory: give the Mac a minute before asking again
        if (String(made.note).includes("Waiting")) await sleep(60_000);
      }
    }
  }
  process.exit(0);
}
// the demo record's own test profile: signed in before the shots (a record locks itself when idle)
{
  const home = process.env.CORTEX_DEMO_HOME ?? "target/p8n-home";
  if (existsSync(join(home, "demo-password.txt"))) {
    const token = readFileSync(join(home, "api.token"), "utf8").trim();
    const apiPort = readFileSync(join(home, "api.port"), "utf8").trim();
    await fetch(`http://127.0.0.1:${apiPort}/api/lock/unlock`, {
      method: "POST",
      headers: { "x-cortex-token": token, "content-type": "application/json" },
      body: JSON.stringify({ username: "demo", password: readFileSync(join(home, "demo-password.txt"), "utf8").trim() }),
    });
  }
}
const profile = mkdtempSync(join(tmpdir(), "cxnb-"));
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
  await shot(join(tmpdir(), "cxnb-fail.png"));
  console.error(
    "state:",
    await js(
      `JSON.stringify({ hash: location.hash, nb: !!window.__cortexNotebooks, text: document.body.innerText.slice(0, 300) })`,
    ),
  );
  quit(1);
};

let nav = 0;
const url = (hash) => `${base}?r=${String(++nav)}#${hash}`;
const nbFile = join(process.env.CORTEX_DEMO_HOME ?? "target/p8n-home", "p8n-notebook.json");
const nbId = opt("nb", existsSync(nbFile) ? JSON.parse(readFileSync(nbFile, "utf8")).notebook : "");
const S = "window.__cortexNotebooks.getState()";
const ready = `!!window.__cortexNotebooks && ${S}.current !== null`;
const answered = `${S}.turns.length > 0 && ${S}.turns.every((t) => t.answer !== null || t.error !== null)`;
const idle = `${S}.busy === null`;
const click = (sel, text) =>
  js(`(() => { const b = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => (x.getAttribute('aria-label') ?? x.textContent).trim() === ${JSON.stringify(text)}); if (!b) return false; b.click(); return true })()`);
const outputOf = (kind) => `${S}.current.outputs.find((o) => o.kind === '${kind}')?.id`;

if (mode === "shots") {
  const out = opt("out", "docs/screenshots/phase8/notebooks");
  mkdirSync(out, { recursive: true });
  await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 2, mobile: false });
  const open = async (extra) => {
    await send("Page.navigate", { url: url(`static&page=notebooks&motion=off${nbId ? `&nb=${nbId}` : ""}${extra}`) });
    if (!(await waitFor(ready))) await fail("the notebook never opened");
    await sleep(500);
  };
  const save = async (name) => {
    await sleep(500);
    // never a text caught mid-scramble (critic 8A X1)
    await settle(js);
    const f = join(out, `${name}.png`);
    await shot(f);
    console.log(f);
  };
  // 1 chat with footnote chips
  await open(`&nbask=${encodeURIComponent("Why is the replication test slow?")}`);
  if (!(await waitFor(answered, 600_000))) await fail("no answer");
  await save("chat-footnotes");
  // 2 a chip opens the evidence at the quoted words (critic 8A N8: a real picture of the panel, never
  // the chat again — the answer's last chip is pressed, and the shot fails when no panel opens)
  const chip = await js(`(() => { const b = [...document.querySelectorAll('button[aria-label^="Source "]')].pop(); if (!b) return null; b.click(); return b.getAttribute('aria-label') })()`);
  if (chip === null) await fail("the answer has no footnote chip");
  if (!(await waitFor(`${S}.evidence !== null && ${S}.evidence.unit !== null && document.querySelector('aside[aria-label^="Source "]') !== null`)))
    await fail(`${chip} opened no evidence`);
  await save("evidence");
  // 3 a question the sources do not answer: the chat says so plainly
  await click("button", "Close the source");
  await js(`${S}.ask('What did we decide about pricing tiers?')`);
  await waitFor(answered, 600_000);
  await save("not-answered");
  // 4 the studio outputs
  for (const [kind, name] of [
    ["mindmap", "mindmap"],
    ["briefing", "briefing"],
    ["compare", "compare"],
    ["gaps", "what-is-missing"],
    ["slides", "slides"],
    ["audio", "audio-script"],
    ["quiz", "quiz"],
  ]) {
    // (the page sometimes opens before its saved outputs are listed: try the output again, up to three times)
    let shown = false;
    for (let attempt = 0; attempt < 3 && !shown; attempt++) {
      await open("");
      await waitFor(`!!(${outputOf(kind)})`, 20_000);
      await js(`${S}.show(${outputOf(kind)})`);
      shown = await waitFor(`${S}.view.type === 'output'`, 20_000);
    }
    if (!shown) await fail(`no ${kind}`);
    if (kind === "audio") {
      // the player stands at the sixth line (the transcript highlights it), then a question there
      await js(`(() => { const b = document.querySelectorAll('[aria-label^="Go to line"]')[5]; b?.click() })()`);
      await sleep(300);
      await save("audio-player");
      await js(`${S}.ask('Why did the merge queue stop using wall time?', 5)`);
      await waitFor(answered, 600_000);
    }
    if (kind === "quiz") {
      // answers for all but the last question: the last one shows "Not answered"
      await js(`(() => { const gs = [...document.querySelectorAll('[role=radiogroup]')]; gs.slice(0, -1).forEach((g, i) => { const r = g.querySelectorAll('input')[(i * 3) % 4]; r?.click() }) })()`);
      await click("button", "Check answers");
      await waitFor(`${S}.quiz !== null`);
    }
    await save(name);
  }
  // 5 source guide and card suggestions
  // each made again until its view stands (a busy service once left the chat on screen)
  for (const [kind, name] of [
    ["guide", "source-guide"],
    ["cards", "card-suggestions"],
  ]) {
    let made = false;
    for (let attempt = 0; attempt < 3 && !made; attempt++) {
      if (attempt > 0 || kind === "guide") await open("");
      await js(`${S}.make('${kind}')`);
      made = await waitFor(`${S}.view.type === '${kind}'`, 60_000);
    }
    if (!made) await fail(`no ${kind}`);
    await save(name);
  }
  // 6 Calm and Off look the same at rest; Full for the mind map at rest
  await send("Page.navigate", { url: url(`static&page=notebooks&motion=full${nbId ? `&nb=${nbId}` : ""}`) });
  await waitFor(ready);
  await waitFor(`!!(${outputOf("mindmap")})`, 20_000);
  await js(`${S}.show(${outputOf("mindmap")})`);
  if (!(await waitFor(`${S}.view.type === 'output'`, 20_000))) await fail("no mind map in Full");
  await sleep(2500);
  await save("mindmap-full-motion");
  quit(0);
}

// film: a timeline of actions on the UI clock, one screenshot per frame
const record = opt("record", "docs/videos/phase8/notebooks.mp4");
await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 1, mobile: false });
await send("Page.navigate", { url: url(`static&film&page=notebooks&motion=${motion}${nbId ? `&nb=${nbId}` : ""}`) });
{
  const t0 = Date.now();
  while (!(await js(`(() => { try { return ${ready} } catch { return false } })()`))) {
    if (Date.now() - t0 > 60_000) await fail("the notebook never opened");
    await js("window.__cortexStep?.(1 / 30)");
    await sleep(30);
  }
  for (let i = 0; i < 30; i++) await js("window.__cortexStep(1 / 30)");
}
const T = (s) => Math.round(s * fps);
const typeInto = (label, text) =>
  js(`(() => { const el = document.querySelector('input[aria-label=${JSON.stringify(label)}]'); if (!el) return; const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(el, ${JSON.stringify(text)}); el.dispatchEvent(new Event('input', { bubbles: true })) })()`);
const Q1 = "Why is the replication test slow?";
const timeline = new Map();
// the question is typed letter by letter
for (let i = 1; i <= Q1.length; i++) timeline.set(T(0.6) + i, () => typeInto("Ask only these sources", Q1.slice(0, i)));
timeline.set(T(2.4), () => click("button", "Ask"));
timeline.set(T(4.6), () => click("button", "Source 1"));
timeline.set(T(7.0), () => click("button", "Close the source"));
// a source switched off and on again: the count above the list follows
timeline.set(T(7.8), () => js(`(() => { const s = document.querySelectorAll('[role=switch]')[0]; s?.click() })()`));
timeline.set(T(9.4), () => js(`(() => { const s = document.querySelectorAll('[role=switch]')[0]; s?.click() })()`));
// the studio: the mind map the model made
timeline.set(T(10.6), () => js(`${S}.show(${outputOf("mindmap")})`));
// the audio overview: it plays from line 4 to line 6 (the transcript follows), is interrupted at
// line 6 with the question the shots asked there, and the answer comes with its sources
const L = (i) => `${S}.view.output.body.lines[${String(i)}]`;
timeline.set(T(14.6), () => js(`${S}.show(${outputOf("audio")})`));
const playFrom = T(16.0);
const playTo = T(19.6);
for (let f = playFrom; f <= playTo; f++)
  timeline.set(f, () =>
    js(`(() => { const a = ${L(3)}.start_ms, b = ${L(5)}.start_ms; ${S}.setPos(a + (b - a) * ${String((f - playFrom) / (playTo - playFrom))}, true) })()`),
  );
timeline.set(T(19.8), () => js(`(() => { ${S}.setPos(${L(5)}.start_ms, false); const b = document.querySelectorAll('[aria-label^="Go to line"]')[5]; b?.click() })()`));
timeline.set(T(20.4), () => js(`${S}.ask('Why did the merge queue stop using wall time?', 5)`));
// the comparison and what is missing
timeline.set(T(24.0), () => js(`${S}.show(${outputOf("compare")})`));
timeline.set(T(26.6), () => js(`${S}.show(${outputOf("gaps")})`));
timeline.set(T(29.2), () => js(`${S}.close()`));
const end = T(31);
const dir = mkdtempSync(join(tmpdir(), "cxnbframes-"));
for (let f = 0; f <= end; f++) {
  const act = timeline.get(f);
  if (act !== undefined) {
    await act();
    // answers and outputs come from the service: the film waits for them, not the clock
    await sleep(30);
    await waitFor(`(${answered} || ${S}.turns.length === 0) && ${idle}`, 600_000);
  }
  await js(`window.__cortexStep(${1 / fps})`);
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(dir, `f-${String(f).padStart(5, "0")}.png`), Buffer.from(r.result.data, "base64"));
}
mkdirSync(dirname(record), { recursive: true });
execFileSync("ffmpeg", ["-loglevel", "error", "-y", "-framerate", String(fps), "-i", join(dir, "f-%05d.png"), "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18", record]);
rmSync(dir, { recursive: true, force: true });
console.log(JSON.stringify({ video: record, frames: end + 1, fps, motion }));
quit(0);

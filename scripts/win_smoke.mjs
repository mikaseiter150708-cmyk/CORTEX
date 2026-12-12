#!/usr/bin/env node
// The Windows smoke run (D-105), on the CI runner `windows-latest`, after the NSIS installer was
// built. Everything lies under one invented folder in the checkout (`target\ws`); the runner's own
// profile, Credential Manager and the network are not used (public stamps stay off).
//
//   node scripts/win_smoke.mjs <installer.exe>
//
//  1 install      the installer runs silently (/S) into an invented folder; the files it put there
//  2 release      the installed release `cortex.exe` serves an invented record over its named pipe:
//                 status, doctor, and an agent's write refused until the person allows it
//  3..7           the person's steps. The release service accepts the person only through the app's
//                 window (spec 23; on Windows with an unsigned app: never), which a script cannot be.
//                 So from here the service is the debug build of the same commit (feature
//                 dev-identity) on the same record, every caller taken as the app (as the Mac's
//                 Definition-of-Done run does). The verifier stays the installed release binary.
//  3 profile      an invented profile through POST /api/lock/create
//  4 demo corpus  the demo record imported; the record grows
//  5 question     one question in No-AI mode; its first source answers it
//  6 proof        past day blocks sealed, one entry exported as a proof package, checked with the
//                 installed standalone cortex-verify.exe in a stranger's folder
//  7 views        every page and canvas view of this commit's front end (Vite) opened in headless
//                 Chrome against the same service: console errors and page exceptions counted
//
// Log: docs/logs/phase7/windows_smoke.log (paths shown under the neutral folder only).
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  appendFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = resolve(join(dirname(fileURLToPath(import.meta.url)), ".."));
const ROOT = join(REPO, "target", "ws");
const PROGRAMS = join(ROOT, "Programs", "CORTEX");
const REC = join(ROOT, "rec");
const HOME = join(ROOT, "home");
const LOG = join(REPO, "docs", "logs", "phase7", "windows_smoke.log");
const PORT = 7884;
const UI_PORT = 5284;
const DEBUG_CLI = join(REPO, "target", "debug", "cortex.exe");
const DEMO = join(REPO, "target", "debug", "cortex-demo.exe");
const CORPUS = join(ROOT, "corpus.ndjson");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t0 = Date.now();
const neutral = (s) =>
  String(s).split(ROOT).join("<ws>").split(REPO).join("<repo>");
const log = (line) => {
  const l = `[${((Date.now() - t0) / 1000).toFixed(1).padStart(6)} s] ${neutral(line)}`;
  appendFileSync(LOG, l + "\n");
  process.stdout.write(l + "\n");
};
const results = [];
const result = (step, ok, what) => {
  results.push([step, ok, what]);
  log(`${ok === true ? "PASS" : ok === false ? "FAIL" : ok}  ${step}: ${what}`);
};
const sh = (cmd, args, extra = {}) => {
  const r = spawnSync(cmd, args, {
    encoding: "utf8",
    timeout: 300_000,
    ...extra,
  });
  return {
    code: r.status,
    out: `${r.stdout ?? ""}${r.stderr ?? ""}${r.error ? String(r.error) : ""}`.trim(),
  };
};
const waitFor = async (fn, ms, every = 250) => {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    try {
      if (await fn()) return true;
    } catch {
      // not yet
    }
    await sleep(every);
  }
  return false;
};

// the service's named pipe: the same name cortex_sys::link::pipe_name gives
const SOCK = join(REC, "run", "cortexd.sock");
let PIPE = `\\\\.\\pipe\\cortex-${createHash("sha256")
  .update(SOCK.toLowerCase().replace(/\//g, "\\"))
  .digest("hex")
  .slice(0, 16)}`;
// the pipes of CORTEX services on this machine (one runs at a time in this run)
const cortexPipes = () => {
  try {
    return readdirSync("\\\\.\\pipe\\").filter((n) => /^cortex-[0-9a-f]{16}$/.test(n));
  } catch {
    return [];
  }
};
const uds = (method, path, body) =>
  new Promise((done) => {
    const data = body === undefined ? undefined : JSON.stringify(body);
    const req = request(
      {
        socketPath: PIPE,
        path,
        method,
        headers: {
          Host: "cortexd",
          "Content-Type": "application/json",
          ...(data ? { "Content-Length": Buffer.byteLength(data) } : {}),
        },
        timeout: 60_000,
      },
      (res) => {
        let raw = "";
        res.on("data", (c) => (raw += c));
        res.on("end", () => {
          let v = null;
          try {
            v = JSON.parse(raw);
          } catch {
            v = raw;
          }
          done({ status: res.statusCode, body: v });
        });
      },
    );
    req.on("error", (e) => done({ status: 0, body: String(e) }));
    req.on("timeout", () => req.destroy(new Error("timeout")));
    if (data) req.write(data);
    req.end();
  });

const baseEnv = {
  SystemRoot: process.env.SystemRoot,
  PATH: process.env.PATH,
  TEMP: process.env.TEMP,
  TMP: process.env.TMP,
  USERPROFILE: HOME,
  APPDATA: join(HOME, "AppData", "Roaming"),
  LOCALAPPDATA: join(HOME, "AppData", "Local"),
  CORTEX_HOME: REC,
  CORTEX_KEY_SOURCE: "file",
  CORTEX_API_PORT: String(PORT),
  CORTEX_DISCOVERY_HOME: HOME,
  CORTEX_CLAUDE_ROOT: join(HOME, ".claude", "projects"),
};
const personEnv = {
  ...baseEnv,
  CORTEX_DEV: "1",
  CORTEX_DEV_CALLER: "app",
  CORTEX_DEMO_CORPUS: CORPUS,
};

function install(installer) {
  log("--- 1 install (NSIS, silent, into an invented folder)");
  const t = Date.now();
  const r = sh(installer, ["/S", `/D=${PROGRAMS}`]);
  const files = existsSync(PROGRAMS) ? readdirSync(PROGRAMS) : [];
  log(`installer exit ${r.code} after ${((Date.now() - t) / 1000).toFixed(1)} s`);
  log(`installed: ${files.join(", ")}`);
  const need = ["cortex.exe", "cortex-verify.exe", "cortex-llm.exe"];
  result(
    "1 install",
    r.code === 0 && need.every((f) => files.includes(f)),
    `the installer put the app and its sidecars ${need.join(", ")} into the folder`,
  );
  const v = sh(join(PROGRAMS, "cortex.exe"), ["--version"]);
  result("1 install", v.code === 0, `cortex.exe --version: ${v.out}`);
}

async function release() {
  log("--- 2 the installed release service on an invented record (named pipe)");
  const CLI = join(PROGRAMS, "cortex.exe");
  const svc = spawn(CLI, ["daemon", "--port", String(PORT)], {
    env: baseEnv,
    stdio: "ignore",
  });
  let up = await waitFor(
    async () => (await uds("GET", "/api/status")).status === 200,
    120_000,
    500,
  );
  const listed = cortexPipes();
  log(`pipes named cortex-*: ${listed.length}; the computed name is ${listed.includes(PIPE.split("\\").pop()) ? "among them" : "not among them"}`);
  if (!up && listed.length === 1) {
    PIPE = `\\\\.\\pipe\\${listed[0]}`;
    up = (await uds("GET", "/api/status")).status === 200;
  }
  const st = (await uds("GET", "/api/status")).body ?? {};
  result(
    "2 release",
    up,
    `the release service answered on ${PIPE.replace(/cortex-[0-9a-f]+$/, "cortex-<hash>")} (version ${st.version ?? "?"})`,
  );
  const s = sh(CLI, ["--json", "status"], { env: baseEnv });
  result("2 release", s.code === 0, `cortex.exe status over the pipe: exit ${s.code}`);
  const doc = sh(CLI, ["doctor"], { env: baseEnv });
  for (const l of doc.out.split("\n").slice(0, 30)) log(`  doctor: ${l}`);
  // an agent or a script (the CLI is one, for the release service) writes: refused until allowed
  const add = sh(CLI, ["--json", "add", "a note from a script"], { env: baseEnv });
  log(`  cortex add as a script: exit ${add.code}: ${add.out.slice(0, 200)}`);
  result(
    "2 release",
    add.code !== 0,
    "a write from a process that is not the person is not taken without the person's yes",
  );
  // the pipe refuses other users by its access list (D-104); the record folder is this user's only
  const acl = sh("icacls", [REC]);
  for (const l of acl.out.split("\n").slice(0, 6)) log(`  icacls: ${l.trim()}`);
  result(
    "2 release",
    acl.code === 0 && !/Everyone|BUILTIN\\Users|Authenticated Users/i.test(acl.out),
    "the record folder's access list names only this user (no Everyone, Users or Authenticated Users)",
  );
  svc.kill();
  await waitFor(async () => (await uds("GET", "/api/health")).status === 0, 20_000);
  log("the release service steps aside for the person stand-in (same record)");
}

let person = null;
async function startPerson() {
  person = spawn(DEBUG_CLI, ["daemon", "--port", String(PORT)], {
    env: personEnv,
    stdio: ["ignore", "ignore", "pipe"],
  });
  let stderr = "";
  let exited = null;
  person.stderr.on("data", (d) => (stderr = (stderr + d).slice(-4000)));
  person.on("exit", (code) => (exited = code));
  const ok = await waitFor(
    async () =>
      exited === null && (await uds("GET", "/api/status")).status === 200,
    120_000,
    300,
  );
  log(
    `person stand-in service (debug build of this commit, dev-identity) ${ok ? "answers" : "did not answer"} on the same record`,
  );
  if (!ok) {
    log(`  it ${exited === null ? "still runs" : `ended with ${exited}`}; pipes named cortex-*: ${cortexPipes().length}`);
    for (const l of stderr.split("\n").slice(-15)) log(`  stderr: ${l.slice(0, 220)}`);
  }
  return ok;
}
const cli = (args) => sh(DEBUG_CLI, args, { env: personEnv });

async function personSteps() {
  log("--- 3 profile");
  const pw = `ws-${Math.random().toString(36).slice(2)}`;
  const lc = await uds("POST", "/api/lock/create", {
    username: "gardener",
    password: pw,
  });
  result("3 profile", lc.status === 200, `POST /api/lock/create: ${lc.status}`);
  const ls = await uds("PATCH", "/api/lock/settings", {
    login_at_start: false,
    start_film: "off",
    password: pw,
  });
  log(`start film off for the headless views: ${ls.status}`);

  log("--- 4 demo corpus");
  const g = sh(DEMO, ["--records", "2000", "--conversations", "80", "--out", CORPUS]);
  log(`demo corpus written (cortex-demo, exit ${g.code}): ${g.out.split("\n").pop()}`);
  const before = (await uds("GET", "/api/status")).body?.counts?.records ?? 0;
  const t = Date.now();
  const d = await uds("POST", "/api/demo/install", {});
  log(`POST /api/demo/install: ${d.status} ${JSON.stringify(d.body).slice(0, 160)}`);
  await waitFor(
    async () =>
      ((await uds("GET", "/api/status")).body?.jobs ?? []).length === 0,
    300_000,
    1000,
  );
  const after = (await uds("GET", "/api/status")).body?.counts?.records ?? 0;
  result(
    "4 demo corpus",
    d.status === 200 && after > before,
    `the record grew from ${before} to ${after} entries in ${((Date.now() - t) / 1000).toFixed(1)} s`,
  );
  // the demo corpus lies in the past: its last entry's day block can be sealed today
  const headSeq = (await uds("GET", "/api/status")).body?.head?.seq;
  log(`ledger head after the import: ${headSeq}`);

  log("--- 5 question");
  // the bakery's line when this corpus has it, else a line of the corpus itself and its rarest word
  const text = existsSync(CORPUS) ? readFileSync(CORPUS, "utf8") : "";
  let q = "How many sourdough loaves does Theo bake on Saturdays?";
  let want = /\b60\b/;
  if (!text.includes("Theo bakes 60 sourdough loaves")) {
    const line = text
      .split("\n")
      .map((l) => {
        try {
          return JSON.parse(l);
        } catch {
          return null;
        }
      })
      .map((v) => String(v?.text ?? v?.content ?? ""))
      .find((s) => s.split(/\s+/).length >= 8);
    if (line) {
      q = line.slice(0, 160);
      const rare = line
        .split(/[^A-Za-z]+/)
        .filter((w) => w.length >= 6)
        .sort((a, b) => b.length - a.length)[0];
      want = new RegExp(rare ?? "\\w", "i");
    }
  }
  let ask = {};
  await waitFor(
    () => {
      ask = JSON.parse(cli(["--json", "ask", q]).out || "{}");
      return want.test(String(ask.claims?.[0]?.text ?? ""));
    },
    60_000,
    2000,
  );
  const claims = ask.claims ?? [];
  log(`asked: ${q}`);
  for (const c of claims.slice(0, 3))
    log(
      `  [${claims.indexOf(c) + 1}] ${String(c.text ?? "")
        .replace(/\s+/g, " ")
        .slice(0, 110)}  (${(c.sources ?? []).join(", ")})`,
    );
  result(
    "5 question",
    want.test(String(claims[0]?.text ?? "")) && (claims[0]?.sources ?? []).length > 0,
    `the first source answers it (${want}) and is cited`,
  );

  log("--- 6 proof");
  const sealed = cli(["seal"]);
  log(`seal: ${sealed.out.replace(/\s+/g, " ").slice(0, 160)}`);
  const seq = String(headSeq ?? "1");
  const out = join(ROOT, "proof");
  mkdirSync(out, { recursive: true });
  const prr = cli(["--json", "prove", seq || "1", "-o", out]);
  log(`prove ${seq}: ${prr.out.replace(/\s+/g, " ").slice(0, 200)}`);
  let pr = {};
  try {
    pr = JSON.parse(prr.out || "{}");
  } catch {
    pr = {};
  }
  const zip = pr.path ?? pr.file;
  const waits = /sealed tonight|seals at midnight/.test(prr.out);
  result(
    "6 proof",
    (!!zip && existsSync(zip)) || (waits ? "WAITS" : false),
    waits
      ? `entry ${seq}: its day block seals at 00:00 (a new record's day, as on the Mac, D-103); the installed cortex-verify checks the committed proof packages instead`
      : `proof package exported for entry ${seq || "1"}`,
  );
  if (!(zip && existsSync(zip))) {
    // the proof packages of the app's tests (app/src/alive/fixtures): intact, and one changed byte is caught
    const stranger = mkdtempSync(join(tmpdir(), "stranger-"));
    for (const f of ["proof-reveal.zip", "proof-sealed.zip"]) {
      cpSync(join(REPO, "app", "src", "alive", "fixtures", f), join(stranger, f));
      const v = sh(join(PROGRAMS, "cortex-verify.exe"), [join(stranger, f)], {
        env: { SystemRoot: process.env.SystemRoot, PATH: "" },
      });
      for (const l of v.out.split("\n").slice(-3)) log(`  cortex-verify ${f}: ${l}`);
      result("6 proof", v.code === 0 || v.code === 2, `the installed cortex-verify.exe on ${f} in a stranger's folder: exit ${v.code}`);
    }
    const bad = readFileSync(join(stranger, "proof-reveal.zip"));
    bad[Math.floor(bad.length / 2)] ^= 0xff;
    writeFileSync(join(stranger, "changed.zip"), bad);
    const c = sh(join(PROGRAMS, "cortex-verify.exe"), [join(stranger, "changed.zip")], {
      env: { SystemRoot: process.env.SystemRoot, PATH: "" },
    });
    log(`  cortex-verify changed.zip: ${c.out.split("\n").slice(-1)[0]}`);
    result("6 proof", c.code !== 0 && c.code !== 2, `a package with one changed byte is refused: exit ${c.code}`);
    rmSync(stranger, { recursive: true, force: true });
  }
  if (zip && existsSync(zip)) {
    const stranger = mkdtempSync(join(tmpdir(), "stranger-"));
    cpSync(zip, join(stranger, "proof.zip"));
    const v = sh(join(PROGRAMS, "cortex-verify.exe"), [join(stranger, "proof.zip")], {
      env: { SystemRoot: process.env.SystemRoot, PATH: "" },
    });
    for (const l of v.out.split("\n"))
      log(`  cortex-verify: ${l.split(stranger).join("<stranger>")}`);
    result(
      "6 proof",
      v.code === 0 || v.code === 2,
      `the installed standalone cortex-verify.exe: exit ${v.code} (0 valid with a public stamp, 2 holds but no public stamp: stamps are off)`,
    );
    rmSync(stranger, { recursive: true, force: true });
  }
}

async function views() {
  log("--- 7 every view headless, console errors counted");
  // the onboarding, done in the window in real life
  const ob = await uds("PUT", "/api/settings/onboarding.completed_at", { value: Date.now() });
  // the Set-Up screen's version (app/src/setup/store.ts SETUP_VERSION), done in the window in real life
  const su = await uds("PUT", "/api/settings/setup.completed_version", { value: "0.4.0" });
  log(`onboarding and Set Up marked done: ${ob.status}, ${su.status}`);
  const vite = spawn(
    process.execPath,
    [join(REPO, "app", "node_modules", "vite", "bin", "vite.js"), "--port", String(UI_PORT), "--strictPort"],
    {
      cwd: join(REPO, "app"),
      env: { ...process.env, CORTEX_DEV_HOME: REC },
      stdio: "ignore",
    },
  );
  const prof = mkdtempSync(join(tmpdir(), "cxws-"));
  const chromeExe = [
    join(process.env.ProgramFiles ?? "C:\\Program Files", "Google", "Chrome", "Application", "chrome.exe"),
    join(process.env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)", "Google", "Chrome", "Application", "chrome.exe"),
  ].find((p) => existsSync(p));
  if (!chromeExe) {
    result("7 views", false, "no Chrome on this runner");
    vite.kill();
    return;
  }
  const chrome = spawn(
    chromeExe,
    [
      "--headless=new",
      "--hide-scrollbars",
      "--remote-debugging-port=0",
      `--user-data-dir=${prof}`,
      "--window-size=1440,900",
      "about:blank",
    ],
    { stdio: "ignore" },
  );
  try {
    const served = await waitFor(
      async () =>
        (await fetch(`http://localhost:${UI_PORT}/`).catch(() => null))?.ok === true,
      90_000,
      500,
    );
    log(`front end on Vite: ${served}`);
    let port = 0;
    await waitFor(
      () => {
        const f = join(prof, "DevToolsActivePort");
        if (existsSync(f)) port = Number(readFileSync(f, "utf8").split("\n")[0]);
        return port > 0;
      },
      30_000,
      100,
    );
    const page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(
      (t) => t.type === "page",
    );
    const ws = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((r) => ws.addEventListener("open", r, { once: true }));
    let id = 1;
    const pend = new Map();
    const errors = [];
    let where = "start";
    ws.addEventListener("message", (e) => {
      const m = JSON.parse(e.data);
      if (m.id && pend.has(m.id)) {
        pend.get(m.id)(m);
        pend.delete(m.id);
      }
      if (m.method === "Runtime.exceptionThrown")
        errors.push([
          where,
          `exception: ${m.params.exceptionDetails?.exception?.description ?? m.params.exceptionDetails?.text}`,
        ]);
      if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error")
        errors.push([
          where,
          `console.error: ${m.params.args.map((a) => a.value ?? a.description ?? "").join(" ")}`,
        ]);
      // the development server has no icon file; the app's window never asks for one
      if (
        m.method === "Log.entryAdded" &&
        m.params.entry.level === "error" &&
        !String(m.params.entry.url ?? "").endsWith("/favicon.ico")
      )
        errors.push([where, `log: ${m.params.entry.text} ${m.params.entry.url ?? ""}`]);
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
    await send("Runtime.enable");
    await send("Log.enable");
    await send("Page.navigate", {
      url: `http://localhost:${UI_PORT}/#startfilm=off&motion=off`,
    });
    const ready = await waitFor(
      async () => (await js("window.__cortexReady === true")) === true,
      90_000,
      250,
    );
    log(`page ready: ${ready}`);
    await sleep(3000);
    // the page may still be loading or reload once on a slow runner: ask until the navigation is
    // there and the service's status has arrived
    let pages = [];
    const navReady = await waitFor(
      async () => {
        pages =
          (await js(
            `[...document.querySelectorAll('nav[aria-label=Main] button')].map((b) => b.getAttribute('aria-label') || b.innerText.trim()).filter(Boolean)`,
          )) ?? [];
        const connecting = await js(
          `document.body.innerText.includes('Connecting to the CORTEX service')`,
        );
        return pages.length > 0 && connecting === false;
      },
      60_000,
      500,
    );
    log(`navigation with ${pages.length} pages, service status arrived: ${navReady}`);
    if (!pages?.length)
      log(`no main navigation; the page shows: ${String(await js("document.body.innerText")).replace(/\s+/g, " ").slice(0, 240)}`);
    const opened = [];
    for (const label of pages ?? []) {
      where = `page ${label}`;
      const ok = await js(
        `(() => { const b = [...document.querySelectorAll('nav[aria-label=Main] button')].find((x) => (x.getAttribute('aria-label') || x.innerText.trim()) === ${JSON.stringify(label)}); if (!b || b.disabled) return false; b.click(); return true })()`,
      );
      await sleep(1800);
      if (ok) opened.push(label);
    }
    where = "page Settings";
    await js(`window.dispatchEvent(new Event('cortex:open-settings'))`);
    await sleep(1800);
    opened.push("Settings");
    where = "page Brain";
    await js(
      `(() => { const b = [...document.querySelectorAll('nav[aria-label=Main] button')].find((x) => /brain/i.test(x.getAttribute('aria-label') || x.innerText)); b && b.click() })()`,
    );
    await sleep(1500);
    // the forms the Brain offers (the same list as scripts/dod_run.mjs when the store does not say)
    const listed = await js(
      `(() => { try { return window.__cortexViz.getState().forms ?? null } catch { return null } })()`,
    );
    const forms = listed?.length
      ? listed
      : [
          "grid", "ribbon", "wheel", "spheres", "shells", "clusters", "folders", "stream", "flow",
          "chord", "clock", "calendar", "returns", "lifelines", "balance", "waves", "columns",
          "bars", "ranks", "quiet", "strata", "seals", "origins", "directions", "range", "bridges",
          "fieldtime", "transfers", "lineage",
        ];
    for (const f of forms) {
      where = `view ${f}`;
      await js(
        `(() => { try { window.__cortexViz.getState().setForm(${JSON.stringify(f)}); return true } catch (e) { return String(e) } })()`,
      );
      await sleep(1200);
      opened.push(f);
    }
    log(`opened ${opened.length}: ${opened.join(", ")}`);
    for (const [w, e] of errors) log(`  ${w}: ${e.slice(0, 200)}`);
    result(
      "7 views",
      ready && opened.length > 5 && errors.length === 0,
      `${opened.length} pages and views opened, ${errors.length} console errors or page exceptions`,
    );
    ws.close();
  } finally {
    const gone = new Promise((r) => chrome.once("exit", r));
    chrome.kill();
    vite.kill();
    await Promise.race([gone, sleep(10_000)]);
    // Windows keeps a dead program's files locked a moment longer: try a few times, never fail on it
    for (let i = 0; i < 10; i++) {
      try {
        rmSync(prof, { recursive: true, force: true });
        break;
      } catch {
        await sleep(1000);
      }
    }
  }
}

async function main() {
  const installer = process.argv[2];
  if (!installer || !existsSync(installer)) {
    process.stderr.write("use: node scripts/win_smoke.mjs <installer.exe>\n");
    process.exit(2);
  }
  rmSync(ROOT, { recursive: true, force: true });
  mkdirSync(HOME, { recursive: true });
  mkdirSync(dirname(LOG), { recursive: true });
  writeFileSync(
    LOG,
    `# Windows smoke run (scripts/win_smoke.mjs), ${new Date().toISOString()}, runner ${process.env.ImageOS ?? "?"} ${process.env.ImageVersion ?? ""}\n`,
  );
  try {
    install(installer);
    await release();
    if (await startPerson()) {
      await personSteps();
      await views();
    } else result("3 profile", false, "the person stand-in did not start");
  } catch (e) {
    result("run", false, `stopped: ${e?.stack ?? e}`);
  } finally {
    person?.kill();
    const fails = results.filter(([, ok]) => ok === false).length;
    log(`--- ${results.length} checks, ${fails} failed`);
    process.exitCode = fails ? 1 : 0;
  }
}
main();

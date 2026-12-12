#!/usr/bin/env node
// Phase 7 acceptance, the product's Definition of Done (spec 10, phase 7), as one timed run on a fresh
// invented home. Nothing touches the real record, the real home folder, the real ~/.claude or the
// network; public time stamps stay off. Everything lies under one neutral folder (default
// /tmp/cortex-dod: outside ~/Documents, where a launchd job would wait for a privacy decision).
//
//   node scripts/dod_run.mjs run <CORTEX.dmg> [--model <file.gguf>]   the whole run, log rewritten
//   node scripts/dod_run.mjs proof                                      after 00:00: the proof step
//   node scripts/dod_run.mjs clean                                      remove the folder
//
// Steps (times from the first start of the installed app):
//  1 install      the .dmg mounted read-only, the app copied into an invented Applications folder;
//                 signature, architectures (lipo, file) and the macOS 13 minimum of every binary
//  2 first start  the installed app (release) starts without a window, registers its service with
//                 launchd under a test label from the invented home; the service answers; doctor
//  3 Intel        the x86_64 half of the same binaries under Rosetta on a second invented record:
//                 service, status, doctor, an agent's write (refused until the person allows it),
//                 and one answer of the built-in AI's Intel helper (with --model; the file is only read)
//  4..8           the person's steps. The release service accepts the person only through the app's
//                 window with Touch ID (spec 23), which a script cannot give. So from here the
//                 service is the debug build of the same commit (feature dev-identity) on the same
//                 record, every caller taken as the app window the person uses, the Touch-ID proof made with
//                 the development key (as every end-to-end test of phases 4-8 does). The clients
//                 (the hook client, `<record>/bin/cortex`) stay the installed release binaries.
//  4 Set Up       an invented Claude Code install is found and set up (MCP entry and hooks)
//  5 Record Live  switched on; an invented Claude Code session is written in three parts
//  6 brain grows  the record's entries grow while the session is written: time to first growth
//  7 question     an answer from the record cites the session's own words
//  8 lesson       the person's correction becomes a lesson; Claude Code's prompt hook (the release
//                 hook client, in the invented Claude Code home) receives it after the person allowed
//                 Claude Code. Real Claude Code following it: the owner (video).
//  9 proof        a new record's day block is sealed at 00:00, so a proof of today's entry cannot be
//                 made today: `proof` runs after midnight on the kept folder, checks the package with
//                 the installed standalone cortex-verify and the package's own verify.py in a
//                 stranger's folder. A foreign computer: the owner.
// 10 views        every page and every canvas view opened headless (Chrome, the front end of this
//                 commit on Vite) against the same record: console errors and page exceptions counted
//
// Log: docs/logs/phase7/dod_run.log. Paths in it are shown under the neutral folder only.
import { spawn, spawnSync } from "node:child_process";
import {
  createPrivateKey,
  createPublicKey,
  sign as cryptoSign,
} from "node:crypto";
import {
  appendFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = join(dirname(fileURLToPath(import.meta.url)), "..");
const ROOT = process.env.CORTEX_DOD_ROOT ?? "/tmp/cortex-dod";
const LOG = join(REPO, "docs/logs/phase7/dod_run.log");
const APPS = join(ROOT, "Applications");
const APP = join(APPS, "CORTEX.app");
const MACOS = join(APP, "Contents/MacOS");
const REC = join(ROOT, "rec");
const HOME = join(ROOT, "home");
const RELEASE_CLI = join(REC, "bin/cortex");
const DEBUG_CLI = join(REPO, "target/debug/cortex");
const PORT = 7881;
const UI_PORT = 5281;
const LABEL = "app.cortex.daemon.dodb";
const [mode, ...rest] = process.argv.slice(2);
const opt = (k) => {
  const i = rest.indexOf(`--${k}`);
  return i >= 0 ? rest[i + 1] : undefined;
};
const t0 = Date.now();
let firstStart = null;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const clean = (s) =>
  String(s)
    .split(REPO)
    .join("<repo>")
    .split(process.env.HOME ?? "\u0000")
    .join("~")
    .split(`by ${process.env.USER ?? "\u0000"}`)
    .join("by <user>");
const stamp = () => {
  const s = (Date.now() - (firstStart ?? t0)) / 1000;
  const sign = s < 0 ? "-" : "";
  const a = Math.abs(s);
  return `${sign}${String(Math.floor(a / 60)).padStart(2, "0")}:${(a % 60).toFixed(1).padStart(4, "0")}`;
};
const log = (line) => {
  const text = `[${stamp()}] ${clean(line)}`;
  console.log(text);
  appendFileSync(LOG, text + "\n");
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
  return { code: r.status, out: `${r.stdout ?? ""}${r.stderr ?? ""}`.trim() };
};

// --- environments
const releaseEnv = {
  PATH: "/usr/bin:/bin:/usr/sbin:/sbin",
  HOME,
  CORTEX_HOME: REC,
  CORTEX_KEY_SOURCE: "file",
  CORTEX_API_PORT: String(PORT),
  CORTEX_SERVICE_LABEL: LABEL,
  CORTEX_DISCOVERY_HOME: HOME,
  CORTEX_CLAUDE_ROOT: join(HOME, ".claude/projects"),
};
const personEnv = {
  ...releaseEnv,
  CORTEX_DEV: "1",
  CORTEX_DEV_CALLER: "app",
};
delete personEnv.CORTEX_SERVICE_LABEL;

// --- the service's socket
const uds = (method, path, body, sock = join(REC, "run/cortexd.sock")) =>
  new Promise((resolve) => {
    const data = body === undefined ? undefined : JSON.stringify(body);
    const req = request(
      {
        socketPath: sock,
        path,
        method,
        headers: { host: "cortexd", "content-type": "application/json" },
      },
      (res) => {
        let buf = "";
        res.on("data", (c) => (buf += c));
        res.on("end", () => {
          let v = null;
          try {
            v = JSON.parse(buf);
          } catch {}
          resolve({
            status: res.statusCode ?? 0,
            body: v,
            headers: res.headers,
          });
        });
      },
    );
    req.on("error", () => resolve({ status: 0, body: null, headers: {} }));
    req.setTimeout(60_000, () => req.destroy());
    if (data !== undefined) req.write(data);
    req.end();
  });
const waitFor = async (f, ms, every = 250) => {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await f()) return true;
    await sleep(every);
  }
  return false;
};
const records = async () =>
  (await uds("GET", "/api/status")).body?.counts?.records ?? null;

// --- the app's Touch-ID proof, made with the development key (debug builds with dev-identity only)
const devKey = () => {
  const hex = readFileSync(
    join(REPO, "crates/cortex/tests/fixtures/la/dev_key.pk8.hex"),
    "utf8",
  ).trim();
  return createPrivateKey({
    key: Buffer.from(hex, "hex"),
    format: "der",
    type: "pkcs8",
  });
};
const devPublicHex = (key) => {
  const jwk = createPublicKey(key).export({ format: "jwk" });
  return Buffer.concat([
    Buffer.from([4]),
    Buffer.from(jwk.x, "base64url"),
    Buffer.from(jwk.y, "base64url"),
  ]).toString("hex");
};
const touchIdProof = async (purpose) => {
  const key = devKey();
  await uds("POST", "/api/la/key", { public_key: devPublicHex(key) });
  const c = await uds("POST", "/api/la/challenge", { purpose });
  const nonce = c.body?.nonce;
  const sig = cryptoSign(
    "sha256",
    Buffer.from(`cortex-la-proof-v1\n${nonce}\n${purpose}`),
    key,
  ).toString("hex");
  return { nonce, signature: sig };
};

// --- the invented Claude Code session (three parts, written as Claude Code writes them)
const SESSION = "5b1c3e7a-2d4f-4a8b-9c6e-0f1a2b3c4d5e";
const CWD = "/work/garden-planner";
const line = (i, role, text, at) =>
  JSON.stringify({
    parentUuid:
      i === 1
        ? null
        : `${SESSION.slice(0, 8)}-u-${String(i - 1).padStart(2, "0")}`,
    isSidechain: false,
    userType: "external",
    cwd: CWD,
    sessionId: SESSION,
    version: "2.1.300",
    gitBranch: "main",
    type: role,
    uuid: `${SESSION.slice(0, 8)}-u-${String(i).padStart(2, "0")}`,
    timestamp: new Date(at).toISOString(),
    message:
      role === "user"
        ? { role: "user", content: text }
        : {
            id: `msg_${i}`,
            model: "claude-test-1",
            role: "assistant",
            content: [{ type: "text", text }],
          },
  });
const PARTS = [
  [
    [
      "user",
      "Set up the garden planner: a list of beds, what grows in each, and when to water.",
    ],
    [
      "assistant",
      "I created beds.ts with three beds and a watering table. I will install the date library with npm install date-fns.",
    ],
  ],
  [
    [
      "user",
      "No, not npm! In this repo we always use pnpm to install packages. Remember this.",
    ],
    [
      "assistant",
      "Understood. I removed package-lock.json and ran pnpm add date-fns instead.",
    ],
  ],
  [
    ["user", "Good. The tomatoes in bed 2 need water every morning before 9."],
    [
      "assistant",
      "Added: bed 2, tomatoes, water daily before 09:00. The planner shows it in the morning list.",
    ],
  ],
];

async function install(dmg) {
  rmSync(ROOT, { recursive: true, force: true });
  mkdirSync(APPS, { recursive: true });
  mkdirSync(join(HOME, ".claude/projects"), { recursive: true });
  const mnt = join(ROOT, "mnt");
  mkdirSync(mnt);
  const a = sh("hdiutil", [
    "attach",
    "-readonly",
    "-nobrowse",
    "-noautoopen",
    "-mountpoint",
    mnt,
    dmg,
  ]);
  const mounted =
    sh("mount", [])
      .out.split("\n")
      .find((l) => l.includes(mnt)) ?? "";
  log(
    `dmg: ${dmg.split("/").pop()} (${(readFileSync(dmg).length / 1e6).toFixed(1)} MB), mounted: ${mounted.replace(/^\S+ on /, "")}`,
  );
  result(
    "1 install",
    a.code === 0 && mounted.includes("read-only"),
    "the disk image mounted read-only",
  );
  const t = Date.now();
  cpSync(join(mnt, "CORTEX.app"), APP, {
    recursive: true,
    verbatimSymlinks: true,
  });
  log(
    `copied CORTEX.app into the invented Applications folder in ${((Date.now() - t) / 1000).toFixed(1)} s; also on the image: ${sh("ls", [mnt]).out.split("\n").join(", ")}`,
  );
  sh("hdiutil", ["detach", mnt]);
  const cs = sh("codesign", ["--verify", "--deep", "--strict", APP]);
  result(
    "1 install",
    cs.code === 0,
    `codesign --verify --deep --strict: ${cs.code === 0 ? "holds (ad-hoc)" : cs.out}`,
  );
  let archsOk = true;
  for (const b of ["cortex-app", "cortex", "cortex-verify", "cortex-llm"]) {
    const p = join(MACOS, b);
    const archs = sh("lipo", ["-archs", p]).out;
    const f = sh("file", [p])
      .out.split(": ")
      .slice(1)
      .join(": ")
      .replace(/\n.*$/s, "");
    const minos = [
      ...sh("otool", ["-l", "-arch", "all", p]).out.matchAll(/minos (\S+)/g),
    ].map((m) => m[1]);
    log(
      `  ${b.padEnd(13)} lipo: ${archs.padEnd(13)} minos: ${[...new Set(minos)].join(",")}  file: ${f}`,
    );
    archsOk &&=
      archs.includes("x86_64") &&
      archs.includes("arm64") &&
      minos.every((m) => m === "13.0");
  }
  result(
    "1 install",
    archsOk,
    "all four binaries are universal (arm64 + x86_64) and say macOS 13.0",
  );
}

async function firstStartAndRosetta(model) {
  firstStart = Date.now();
  log(
    "--- 2 first start of the installed app (release, no window, service under a test launchd label)",
  );
  const marks = join(ROOT, "marks.jsonl");
  const app = spawn(join(MACOS, "cortex-app"), [], {
    env: { ...releaseEnv, CORTEX_APP_TEST: `nowindow;marks=${marks}` },
    stdio: "ignore",
  });
  const up = await waitFor(
    () => sh(RELEASE_CLI, ["--json", "status"], { env: releaseEnv }).code === 0,
    180_000,
    500,
  );
  const st = JSON.parse(
    sh(RELEASE_CLI, ["--json", "status"], { env: releaseEnv }).out || "{}",
  );
  result(
    "2 first start",
    up,
    `the service answered (version ${st.version ?? "?"}, ${st.counts?.records ?? "?"} entries)`,
  );
  const link = sh("readlink", [RELEASE_CLI]).out;
  result(
    "2 first start",
    link.endsWith("CORTEX.app/Contents/MacOS/cortex"),
    `<record>/bin/cortex points at the installed app's sidecar`,
  );
  const reg = sh(RELEASE_CLI, ["--json", "service", "status"], {
    env: releaseEnv,
  }).out;
  result(
    "2 first start",
    reg.includes('"registered":true'),
    "registered with launchd (test label, invented home)",
  );
  const doc = sh(RELEASE_CLI, ["doctor"], { env: releaseEnv });
  log(`doctor (exit ${doc.code}): ${doc.out.split("\n").slice(-1)[0]}`);

  log("--- 3 the Intel half under Rosetta (a second invented record)");
  const rx = join(ROOT, "rx");
  const xenv = {
    ...releaseEnv,
    CORTEX_HOME: rx,
    CORTEX_API_PORT: String(PORT + 1),
  };
  delete xenv.CORTEX_SERVICE_LABEL;
  const x = spawn(
    "arch",
    ["-x86_64", join(MACOS, "cortex"), "daemon", "--port", String(PORT + 1)],
    { env: xenv, stdio: "ignore" },
  );
  const xs = join(rx, "run/cortexd.sock");
  const xup = await waitFor(() => existsSync(xs), 120_000, 500);
  await sleep(500);
  const ps = sh("ps", ["-o", "pid=,command=", "-p", String(x.pid)]).out;
  const h = await uds("GET", "/api/health", undefined, xs);
  const xst = sh(
    "arch",
    ["-x86_64", join(MACOS, "cortex"), "--json", "status"],
    { env: xenv },
  );
  log(
    `x86_64 service: ${xup ? "socket up" : "no socket"}; health ${h.status}, x-cortex-version ${h.headers["x-cortex-version"] ?? "?"}; ${ps.replace(/\s+/g, " ").slice(0, 80)}`,
  );
  result(
    "3 Intel",
    xup && h.status === 200 && xst.code === 0,
    `the x86_64 service runs under Rosetta and answers status: ${xst.out.slice(0, 120)}`,
  );
  const xdoc = sh("arch", ["-x86_64", join(MACOS, "cortex"), "doctor"], {
    env: xenv,
  });
  for (const l of xdoc.out.split("\n").filter((x) => /^(FAIL|WARN)/.test(x)))
    log(`  x86_64 doctor: ${l}`);
  log(
    `x86_64 doctor (exit ${xdoc.code}; the FAIL is the missing bin/cortex link, which only the app makes): ${xdoc.out.split("\n").slice(-1)[0]}`,
  );
  const xadd = sh(
    "arch",
    [
      "-x86_64",
      join(MACOS, "cortex"),
      "add",
      "An entry written by a script on the Intel half.",
    ],
    { env: xenv },
  );
  log(
    `x86_64 add from this script (an agent's process tree: it waits for the person's approval in the app, spec 23; the client gives up after 30 s): exit ${xadd.code}: ${xadd.out.split("\n")[0].slice(0, 160)}`,
  );
  x.kill("SIGTERM");
  await waitFor(() => !existsSync(xs), 15_000);
  if (model !== undefined && existsSync(model)) {
    const s = sh("python3", [
      join(REPO, "scripts/llm_helper_smoke.py"),
      join(MACOS, "cortex-llm"),
      model,
      "--arch",
      "x86_64",
    ]);
    for (const l of s.out.split("\n"))
      log(
        `  helper x86_64: ${l.split(model).join("<model " + model.split("/").pop() + ">")}`,
      );
    result(
      "3 Intel",
      s.code === 0,
      "the built-in AI helper (x86_64 slice, CPU) loads the model and answers",
    );
  } else log("  helper x86_64: no --model given, not run");

  log(
    "--- the release service steps aside for the person stand-in (same record)",
  );
  sh(RELEASE_CLI, ["service", "uninstall"], { env: releaseEnv });
  app.kill("SIGTERM");
  await waitFor(() => !existsSync(join(REC, "run/cortexd.sock")), 20_000);
}

let person = null;
async function startPerson() {
  if (!existsSync(DEBUG_CLI))
    throw new Error(
      "build the person stand-in first: cargo build -p cortex --features cortex/dev-identity",
    );
  person = spawn(DEBUG_CLI, ["daemon", "--port", String(PORT)], {
    env: personEnv,
    stdio: "ignore",
  });
  const ok = await waitFor(
    async () => (await uds("GET", "/api/status")).status === 200,
    120_000,
    300,
  );
  log(
    `person stand-in service (debug build of this commit, dev-identity) ${ok ? "answers" : "did not answer"} on the same record`,
  );
  return ok;
}
const cli = (args, input) => sh(DEBUG_CLI, args, { env: personEnv, input });
const hookClient = (event, input) => {
  const t = Date.now();
  const r = spawnSync(RELEASE_CLI, ["hook", event], {
    env: { PATH: "/usr/bin:/bin", HOME, CORTEX_HOME: REC },
    input: JSON.stringify(input),
    encoding: "utf8",
    timeout: 30_000,
  });
  let v = {};
  try {
    v = JSON.parse(r.stdout || "{}");
  } catch {}
  return { code: r.status, v, ms: Date.now() - t };
};

async function personSteps() {
  log("--- 4 Set Up (as the person)");
  // the person's profile and the onboarding, done in the window in real life
  const pw = `dod-${Math.random().toString(36).slice(2)}`;
  writeFileSync(join(ROOT, "person-password.txt"), pw, { mode: 0o600 });
  const lc = await uds("POST", "/api/lock/create", {
    username: "gardener",
    password: pw,
  });
  await uds("PATCH", "/api/lock/settings", {
    login_at_start: false,
    start_film: "off",
    password: pw,
  });
  log(`profile made (${lc.status}); start film off for the headless views`);
  // the Set-Up screen: what it found, then "Set Up" for Claude Code (MCP entry and hooks)
  const det = (await uds("GET", "/api/agents/detect")).body ?? {};
  const found = (det.agents ?? []).filter((a) => a.found);
  log(
    `Set-Up found: ${found.map((a) => `${a.name} (${a.found_by})`).join(", ") || "nothing"}`,
  );
  const ap = await uds("POST", "/api/agents/claude-code/config/apply", {});
  log(
    `Set Up → Claude Code MCP entry: ${ap.status} ${JSON.stringify(ap.body).slice(0, 140)}`,
  );
  const hk = await uds("POST", "/api/hooks/install", {});
  log(
    `Set Up → Claude Code hooks: ${hk.status} ${JSON.stringify(hk.body).slice(0, 140)}`,
  );
  const settings = existsSync(join(HOME, ".claude/settings.json"))
    ? readFileSync(join(HOME, ".claude/settings.json"), "utf8")
    : "";
  const mcp = existsSync(join(HOME, ".claude.json"))
    ? readFileSync(join(HOME, ".claude.json"), "utf8")
    : "";
  result(
    "4 Set Up",
    settings.includes("UserPromptSubmit") &&
      settings.includes("bin/cortex") &&
      mcp.includes("cortex"),
    `the invented Claude Code home has the hooks (${settings.includes("UserPromptSubmit") ? "UserPromptSubmit … present" : "missing"}) and the MCP entry (${mcp.includes("cortex") ? "present" : "missing"})`,
  );
  await uds("PUT", "/api/settings/onboarding.completed_at", {
    value: Date.now(),
  });

  log("--- 5 Record Live with an invented Claude Code session");
  const lv = cli(["--json", "live", "on"]);
  log(`live on: exit ${lv.code}: ${lv.out.replace(/\s+/g, " ").slice(0, 160)}`);
  const before = await records();
  const dir = join(HOME, ".claude/projects", CWD.replaceAll("/", "-"));
  mkdirSync(dir, { recursive: true });
  const file = join(dir, `${SESSION}.jsonl`);
  const seen = [before];
  let grew = null;
  let n = 1;
  const at0 = Date.now();
  for (const part of PARTS) {
    for (const [role, text] of part)
      appendFileSync(file, line(n++, role, text, at0 + n * 1000) + "\n");
    log(`session part written (${n - 1} lines)`);
    const end = Date.now() + 8000;
    while (Date.now() < end) {
      const c = await records();
      if (c !== seen[seen.length - 1]) {
        seen.push(c);
        if (grew === null && c > before) grew = Date.now();
      }
      await sleep(250);
    }
  }
  await waitFor(
    async () => {
      const c = await records();
      if (c !== seen[seen.length - 1]) seen.push(c);
      return c >= before + 6;
    },
    60_000,
    500,
  );
  log(`entries while the session was written: ${seen.join(" → ")}`);
  result(
    "5 Record Live",
    seen[seen.length - 1] >= before + 6,
    "every line of the session became an entry of the record",
  );
  const growS = grew === null ? null : (grew - firstStart) / 1000;
  result(
    "6 brain grows",
    growS !== null && growS < 300,
    `first growth ${growS === null ? "never" : `${growS.toFixed(1)} s`} after the first start of the installed app (limit 300 s)`,
  );

  log("--- 7 a question with its sources");
  await waitFor(
    async () =>
      ((await uds("GET", "/api/status")).body?.jobs ?? []).length === 0,
    90_000,
    1000,
  );
  let ask = {};
  const asked = Date.now();
  await waitFor(
    async () => {
      ask = JSON.parse(
        cli([
          "--json",
          "ask",
          "Which package manager do we use to install packages in the garden planner?",
        ]).out || "{}",
      );
      return /pnpm/i.test(String(ask.claims?.[0]?.text ?? ""));
    },
    60_000,
    2000,
  );
  log(
    `asked after the session; answered with sources ${((Date.now() - asked) / 1000).toFixed(1)} s later (No AI mode: the answer is the closest passages)`,
  );
  const claims = ask.claims ?? [];
  const used = ask.used ?? [];
  const answer = String(ask.answer ?? "");
  log(`answer: ${answer.replace(/\s+/g, " ").slice(0, 220)}`);
  for (const c of claims.slice(0, 4))
    log(
      `  [${claims.indexOf(c) + 1}] ${String(c.text ?? "")
        .replace(/\s+/g, " ")
        .slice(0, 110)}  (${(c.sources ?? []).join(", ")})`,
    );
  const firstRec = claims[0]?.sources?.[0];
  const firstUsed = used.find((u) => u.ref === firstRec) ?? {};
  log(
    `  first source: ${firstRec ?? "none"}, author ${firstUsed.author ?? "?"}, conversation ${firstUsed.conversation ?? "?"}`,
  );
  result(
    "7 question",
    /pnpm/i.test(String(claims[0]?.text ?? "")) && firstUsed.author === "human",
    'the first source is the person\'s own words from the session ("we always use pnpm")',
  );

  log("--- 8 the lesson reaches Claude Code");
  let lesson = null;
  await waitFor(
    async () => {
      const all = JSON.parse(cli(["--json", "lessons", "--all"]).out || "{}");
      lesson = (all.lessons ?? []).find((l) => /pnpm/i.test(l.rule ?? ""));
      return lesson !== undefined && lesson !== null;
    },
    30_000,
    1000,
  );
  let how = "found by the lesson detection in the session (No AI mode)";
  if (!lesson) {
    const c = JSON.parse(
      cli([
        "--json",
        "correct",
        "--mistake",
        "Installed packages with npm",
        "--fix",
        "Use pnpm to install packages",
        "--rule",
        "Use pnpm, never npm, to install packages in the garden planner.",
      ]).out || "{}",
    );
    lesson = { id: c.lesson, rule: c.rule, status: "active" };
    how =
      "not detected in time; recorded by the person with `cortex correct` (the Talk-to-it path)";
  }
  const lid = lesson?.id ?? lesson?.lesson_id;
  if (lid && lesson.status !== "active") {
    const cf = await uds("POST", `/api/lessons/${lid}/confirm`, {});
    log(`the person confirms the lesson: ${cf.status}`);
  }
  log(`lesson ${lid}: "${lesson?.rule ?? "?"}" — ${how}`);
  const cwd = join(HOME, "work/garden-planner");
  mkdirSync(cwd, { recursive: true });
  const ev = (session, name, extra) => ({
    session_id: session,
    transcript_path: "",
    cwd,
    hook_event_name: name,
    permission_mode: "default",
    ...extra,
  });
  const s0 = hookClient(
    "session-start",
    ev("dod-s0", "SessionStart", { source: "startup" }),
  );
  log(
    `hook session-start before the approval: exit ${s0.code}, message "${String(s0.v.systemMessage ?? "").slice(0, 100)}"`,
  );
  hookClient(
    "prompt",
    ev("dod-s0", "UserPromptSubmit", {
      prompt: "Add zod with npm install, please.",
    }),
  );
  const open = await uds("GET", "/api/agents/approvals");
  const req = open.body?.requests?.find(
    (r) => r.client === "claude-code",
  )?.request;
  if (req) {
    const proof = await touchIdProof(`approval:${req}`);
    const al = await uds("POST", `/api/agents/approvals/${req}`, {
      decision: "allow",
      via: "touch_id",
      la_proof: proof,
    });
    log(
      `the person allows Claude Code (Touch ID stand-in: the development key): ${al.status} ${al.body?.approval ?? ""}`,
    );
  } else
    log(
      `no approval request found: ${JSON.stringify(open.body).slice(0, 160)}`,
    );
  const p1 = hookClient(
    "prompt",
    ev("dod-s1", "UserPromptSubmit", {
      prompt: "Add zod to the planner with npm install, please.",
    }),
  );
  const ctx = String(p1.v?.hookSpecificOutput?.additionalContext ?? "");
  log(
    `hook prompt (release hook client, ${p1.ms} ms process start to exit): ${ctx.replace(/\s+/g, " ").slice(0, 240)}`,
  );
  result(
    "8 lesson",
    /pnpm/i.test(ctx),
    "Claude Code's prompt hook receives the lesson",
  );
  result(
    "8 lesson",
    "OWNER",
    "real Claude Code following the lesson on camera (spec 10 phase 4/7): the owner",
  );

  log("--- 9 proof");
  const head = (await uds("GET", "/api/status")).body?.head?.seq;
  const pr = cli(["--json", "prove", String(head), "-o", join(ROOT, "proof")]);
  if (pr.code === 0) await proofCheck();
  else {
    log(`prove ${head}: ${pr.out.replace(/\s+/g, " ").slice(0, 160)}`);
    writeFileSync(join(ROOT, "proof-seq.txt"), String(head));
    result(
      "9 proof",
      "WAITS",
      "today's day block seals at 00:00; run `node scripts/dod_run.mjs proof` after midnight (the folder is kept)",
    );
  }
}

async function proofCheck() {
  const seq = readFileSync(join(ROOT, "proof-seq.txt"), "utf8").trim();
  const sealed = cli(["seal"]);
  log(`seal: ${sealed.out.replace(/\s+/g, " ").slice(0, 120)}`);
  const out = join(ROOT, "proof");
  const pr = JSON.parse(cli(["--json", "prove", seq, "-o", out]).out || "{}");
  const zip = pr.path ?? pr.file;
  result(
    "9 proof",
    !!zip && existsSync(zip),
    `proof package exported for entry ${seq}`,
  );
  if (!zip) return;
  const stranger = mkdtempSync(join(tmpdir(), "stranger-"));
  cpSync(zip, join(stranger, "proof.zip"));
  const v = sh(join(MACOS, "cortex-verify"), [join(stranger, "proof.zip")], {
    env: { PATH: "/usr/bin:/bin" },
  });
  for (const l of v.out.split("\n"))
    log(`  cortex-verify: ${l.split(stranger).join("<stranger>")}`);
  result(
    "9 proof",
    v.code === 0 || v.code === 2,
    `standalone cortex-verify of the installed app: exit ${v.code} (0 valid with a public stamp, 2 holds but no public stamp: stamps are off in this run)`,
  );
  sh("unzip", [
    "-q",
    "-j",
    join(stranger, "proof.zip"),
    "verify.py",
    "-d",
    stranger,
  ]);
  const py = sh("python3", ["-I", "verify.py", "proof.zip"], {
    cwd: stranger,
    env: { PATH: "/usr/bin:/bin" },
  });
  for (const l of py.out.split("\n")) log(`  verify.py: ${l}`);
  result(
    "9 proof",
    py.code === 0,
    "the package's own verify.py in a stranger's folder (no CORTEX)",
  );
  result("9 proof", "OWNER", "the same check on a foreign computer: the owner");
  rmSync(stranger, { recursive: true, force: true });
}

async function views() {
  log("--- 10 every view headless, console errors counted");
  const vite = spawn(
    join(REPO, "app/node_modules/.bin/vite"),
    ["--port", String(UI_PORT), "--strictPort"],
    {
      cwd: join(REPO, "app"),
      env: { ...process.env, CORTEX_DEV_HOME: REC },
      stdio: "ignore",
    },
  );
  const prof = mkdtempSync(join(tmpdir(), "cxdod-"));
  const chrome = spawn(
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    [
      "--headless=new",
      "--use-angle=metal",
      "--hide-scrollbars",
      "--remote-debugging-port=0",
      `--user-data-dir=${prof}`,
      "--window-size=1440,900",
      "about:blank",
    ],
    { stdio: "ignore" },
  );
  try {
    await waitFor(
      async () =>
        (await fetch(`http://localhost:${UI_PORT}/`).catch(() => null))?.ok ===
        true,
      60_000,
      500,
    );
    let port = 0;
    await waitFor(
      () => {
        const f = join(prof, "DevToolsActivePort");
        if (existsSync(f))
          port = Number(readFileSync(f, "utf8").split("\n")[0]);
        return port > 0;
      },
      20_000,
      100,
    );
    const page = (
      await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()
    ).find((t) => t.type === "page");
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
        errors.push([
          where,
          `log: ${m.params.entry.text} ${m.params.entry.url ?? ""}`,
        ]);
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
      60_000,
      250,
    );
    log(`page ready: ${ready}`);
    await sleep(3000);
    const pages = await js(
      `[...document.querySelectorAll('nav[aria-label=Main] button')].map((b) => b.getAttribute('aria-label') || b.innerText.trim()).filter(Boolean)`,
    );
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
    const forms = (await js(
      `(() => { try { return window.__cortexViz.getState().forms ?? null } catch { return null } })()`,
    )) ?? [
      "grid",
      "ribbon",
      "wheel",
      "spheres",
      "shells",
      "clusters",
      "folders",
      "stream",
      "flow",
      "chord",
      "clock",
      "calendar",
      "returns",
      "lifelines",
      "balance",
      "waves",
      "columns",
      "bars",
      "ranks",
      "quiet",
      "strata",
      "seals",
      "origins",
      "directions",
      "range",
      "bridges",
      "fieldtime",
      "transfers",
      "lineage",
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
      "10 views",
      errors.length === 0,
      `${opened.length} pages and views opened, ${errors.length} console errors or page exceptions`,
    );
    ws.close();
  } finally {
    chrome.kill("SIGKILL");
    vite.kill("SIGTERM");
    await sleep(600);
    rmSync(prof, { recursive: true, force: true });
  }
}

async function main() {
  mkdirSync(dirname(LOG), { recursive: true });
  if (mode === "clean") {
    rmSync(ROOT, { recursive: true, force: true });
    return;
  }
  if (mode === "proof") {
    appendFileSync(LOG, `\n== proof step, ${new Date().toISOString()}\n`);
    if (!(await startPerson())) process.exit(1);
    try {
      await proofCheck();
    } finally {
      person?.kill("SIGTERM");
    }
    return;
  }
  const dmg = rest[0];
  if (mode !== "run" || dmg === undefined || !existsSync(dmg)) {
    console.error(
      "usage: dod_run.mjs run <CORTEX.dmg> [--model file.gguf] | proof | clean",
    );
    process.exit(2);
  }
  writeFileSync(
    LOG,
    `== CORTEX phase 7 Definition of Done, ${new Date().toISOString()}\n` +
      `   Mac: ${sh("sysctl", ["-n", "machdep.cpu.brand_string"]).out}, macOS ${sh("sw_vers", ["-productVersion"]).out}, load ${sh("sysctl", ["-n", "vm.loadavg"]).out}\n` +
      `   commit ${sh("git", ["-C", REPO, "rev-parse", "--short", "HEAD"]).out}; folder ${ROOT}; times from the first start of the installed app\n\n`,
  );
  await install(dmg);
  await firstStartAndRosetta(opt("model"));
  if (!(await startPerson())) process.exit(1);
  try {
    await personSteps();
    await views();
  } finally {
    person?.kill("SIGTERM");
    await waitFor(() => !existsSync(join(REC, "run/cortexd.sock")), 15_000);
  }
  log("--- summary");
  for (const [s, ok, w] of results)
    appendFileSync(
      LOG,
      `  ${ok === true ? "PASS " : ok === false ? "FAIL " : String(ok).padEnd(5)} ${s}: ${w}\n`,
    );
  console.log(`log: ${LOG.split(REPO).join("<repo>")}`);
}

await main();

#!/usr/bin/env node
// Screenshots of the check dates for hypotheses (spec 24, phase 5) in headless Chrome against a
// Vite dev server whose /api reaches a debug service on an INVENTED record, seeded with
// `cargo run -p cortex-core --example seed_predictions` (never the real record).
//   node scripts/predictions_demo.mjs [--out docs/screenshots/phase5-review-date]
// Base URL from CORTEX_UI_URL (default http://localhost:5178/). The browser profile is a fresh
// temporary folder and every page is opened by its deep link, so no saved view setting changes.
import { spawn } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { settle } from "./lib/settle.mjs";

const args = process.argv.slice(2);
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`);
  return i >= 0 ? args[i + 1] : d;
};
const base = process.env.CORTEX_UI_URL ?? "http://localhost:5178/";
const out = opt("out", "docs/screenshots/phase5-review-date");
const [W, H] = opt("size", "1440x900").split("x").map(Number);
mkdirSync(out, { recursive: true });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const profile = mkdtempSync(join(tmpdir(), "cxpredict-"));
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
}, 300_000);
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
  await settle(js); // never a text caught mid-scramble (critic p5 finding 2)
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
};
let nav = 0;
const url = (hash) => `${base}?r=${String(++nav)}#${hash}`;

const take = async (name, hash, ready, w = W, after = null) => {
  await send("Emulation.setDeviceMetricsOverride", {
    width: w,
    height: H,
    deviceScaleFactor: 2,
    mobile: false,
  });
  await send("Page.navigate", { url: url(`static&demo&${hash}`) });
  if (!(await waitFor(ready))) {
    console.error(
      `not ready: ${name}`,
      await js("document.body.innerText.slice(0, 400)"),
    );
    quit(1);
  }
  await sleep(700);
  if (after !== null) {
    await js(after);
    await sleep(700);
  }
  const f = join(out, `${name}.png`);
  await shot(f);
  console.log(f);
};

const cards = "document.querySelectorAll('[data-direction]').length > 0";
await take("due-filter", "page=directions&status=due", `${cards} && document.querySelector('[data-tally]')`);
await take("all-with-check-lines", "page=directions&status=all", cards);
await take("due-narrow-1000", "page=directions&status=due", cards, 1000);
await take(
  "add-direction-with-check-date",
  "page=directions&add",
  "document.querySelector('[role=dialog]')",
  W,
  `(() => {
    const d = document.querySelector('[role=dialog]');
    [...d.querySelectorAll('[role=radio]')].find((b) => b.textContent === 'Hypothesis').click();
  })()`,
);
// fill the fields of the dialog with React's own setters, so the values reach its state
{
  const fill = `(() => {
    const d = document.querySelector('[role=dialog]');
    const set = (label, v) => {
      const el = d.querySelector('[aria-label="' + label + '"]');
      const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, v);
      el.dispatchEvent(new Event('input', { bubbles: true }));
    };
    set('Your idea', 'The reading letter reaches 500 subscribers');
    set('Holds if', 'The list shows 500 confirmed addresses');
    set('Check by', '31 Mar 2027');
    set('Probability', '45%');
  })()`;
  await js(fill);
  await sleep(500);
  await shot(join(out, "add-direction-with-check-date.png"));
  console.log(join(out, "add-direction-with-check-date.png"));
}
await take(
  "inbox-did-it-hold",
  "page=inbox",
  "document.querySelectorAll('[data-card]').length > 0",
);
quit(0);

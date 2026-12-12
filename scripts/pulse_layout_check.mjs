#!/usr/bin/env node
// Layout check of Pulse in the real browser (critic p5 item 3): at each width every tile's text stands
// inside its tile (nothing cut), no two pieces of text overlap, the weekday letters of "When you work"
// stand on their own rows of dots, the mouse on a tile opens its source and calculation, and no request
// leaves the machine (12 test 17).
//   node scripts/pulse_layout_check.mjs [--widths 1000,1440] [--height 2400] [--shots dir]
// Base URL from CORTEX_UI_URL (default http://localhost:5178/). Fresh browser profile, deep links only,
// so no saved view setting changes. Exit 1 on any finding; prints one JSON line per width.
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
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`);
  return i >= 0 ? args[i + 1] : d;
};
const base = process.env.CORTEX_UI_URL ?? "http://localhost:5178/";
const widths = opt("widths", "1000,1440").split(",").map(Number);
const H = Number(opt("height", "2400"));
const shots = opt("shots", "");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const profile = mkdtempSync(join(tmpdir(), "cxplc-"));
const chrome = spawn(
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  [
    "--headless=new",
    "--use-angle=metal",
    "--ignore-gpu-blocklist",
    "--hide-scrollbars",
    "--remote-debugging-port=0",
    `--user-data-dir=${profile}`,
    "--window-size=1440,900",
    "about:blank",
  ],
  { stdio: "ignore" },
);
const quit = (code) => {
  try {
    chrome.kill("SIGKILL");
  } catch {}
  try {
    // Chrome may still write its profile for a moment after the kill
    rmSync(profile, {
      recursive: true,
      force: true,
      maxRetries: 5,
      retryDelay: 200,
    });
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
// every request the page makes (12 test 17: nothing leaves the Mac while Pulse is open)
const requests = [];
ws.addEventListener("message", (e) => {
  const m = JSON.parse(e.data);
  if (m.method === "Network.requestWillBeSent")
    requests.push(m.params.request.url);
});
await send("Network.enable");
await send("Page.enable");
await send("Runtime.enable");

// in the page: every leaf piece of text of a tile (a text node's box), checked against its tile and
// against the others; the heatmap's letters against their rows of dots
const CHECK = `(() => {
  const out = { tiles: 0, cut: [], overlap: [], rows: [] }
  const boxOf = (n) => { const r = document.createRange(); r.selectNodeContents(n); return r.getBoundingClientRect() }
  for (const tile of document.querySelectorAll('[data-tile]')) {
    out.tiles++
    const id = tile.dataset.tile
    const t = tile.getBoundingClientRect()
    const texts = []
    const walk = document.createTreeWalker(tile, NodeFilter.SHOW_TEXT)
    while (walk.nextNode()) {
      const n = walk.currentNode
      if (n.textContent.trim() === '') continue
      const el = n.parentElement
      if (el.closest('[role="tooltip"]')) continue
      const cs = getComputedStyle(el)
      if (cs.visibility === 'hidden' || cs.display === 'none') continue
      const b = boxOf(n)
      if (b.width === 0 || b.height === 0) continue
      // cut: outside the tile, or clipped by an ellipsis/line clamp inside it
      if (b.left < t.left - 1 || b.right > t.right + 1 || b.top < t.top - 1 || b.bottom > t.bottom + 1)
        out.cut.push(id + ': ' + n.textContent.trim().slice(0, 40))
      if (el.scrollWidth > el.clientWidth + 1 && cs.textOverflow === 'ellipsis') out.cut.push(id + ' (ellipsis): ' + n.textContent.trim().slice(0, 40))
      if (el.scrollHeight > el.clientHeight + 2 && cs.webkitLineClamp !== 'none' && cs.overflow === 'hidden') out.cut.push(id + ' (clamped): ' + n.textContent.trim().slice(0, 40))
      texts.push({ b, s: n.textContent.trim().slice(0, 30), node: el })
    }
    // charts (svg, bars, the gauge) count as boxes too: no text over a chart
    for (const el of tile.querySelectorAll('svg, [data-matrix]')) {
      const b = el.getBoundingClientRect()
      if (b.width > 0 && b.height > 0 && !el.closest('[data-matrix] svg')) texts.push({ b, s: '<' + el.tagName.toLowerCase() + '>', chart: true, el })
    }
    for (let i = 0; i < texts.length; i++)
      for (let j = i + 1; j < texts.length; j++) {
        const a = texts[i], c = texts[j]
        if (a.chart && c.chart) continue
        // a chart's own labels (weekday letters, hours, the gauge's percent) belong to it
        if ((a.chart && c.node && a.el.contains(c.node)) || (c.chart && a.node && c.el.contains(a.node))) continue
        if (a.chart && a.el.contains(document.elementFromPoint((c.b.left + c.b.right) / 2, (c.b.top + c.b.bottom) / 2))) continue
        if (c.chart && c.el.contains(document.elementFromPoint((a.b.left + a.b.right) / 2, (a.b.top + a.b.bottom) / 2))) continue
        const ox = Math.min(a.b.right, c.b.right) - Math.max(a.b.left, c.b.left)
        const oy = Math.min(a.b.bottom, c.b.bottom) - Math.max(a.b.top, c.b.top)
        if (ox > 1 && oy > 1) out.overlap.push(id + ': "' + a.s + '" × "' + c.s + '"')
      }
  }
  // weekday letters: each letter's middle lies within its row of dots
  for (const row of document.querySelectorAll('[data-matrix] [data-row]')) {
    const letter = row.firstElementChild.getBoundingClientRect()
    const dot = row.querySelector('[data-level]').getBoundingClientRect()
    const mid = (letter.top + letter.bottom) / 2
    if (mid < dot.top - 2 || mid > dot.bottom + 2) out.rows.push('row ' + row.dataset.row)
  }
  return JSON.stringify(out)
})()`;

let bad = false;
if (shots !== "") mkdirSync(shots, { recursive: true });
for (const w of widths) {
  await send("Emulation.setDeviceMetricsOverride", {
    width: w,
    height: H,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await send("Page.navigate", {
    url: `${base}?r=${String(w)}#static&page=pulse&motion=off`,
  });
  const t0 = Date.now();
  while (Date.now() - t0 < 60_000) {
    if (
      await js(
        "!!document.querySelector('[data-tile]') && !!window.__cortexPulse?.getState().data",
      )
    )
      break;
    await sleep(200);
  }
  await sleep(1500);
  const r = JSON.parse(await js(CHECK));
  // the hover: the mouse on every tile opens its source and calculation
  const ids = JSON.parse(
    await js(
      `JSON.stringify([...document.querySelectorAll('[data-tile]')].map((t) => t.dataset.tile))`,
    ),
  );
  r.hoverMissing = [];
  for (const tid of ids) {
    const at = JSON.parse(
      await js(
        `(() => { const t = document.querySelector('[data-tile="${tid}"]'); t.scrollIntoView({ block: 'center' }); const b = t.getBoundingClientRect(); return JSON.stringify([b.left + b.width / 2, b.top + b.height / 2]) })()`,
      ),
    );
    await send("Input.dispatchMouseEvent", {
      type: "mouseMoved",
      x: at[0],
      y: at[1],
    });
    await sleep(150);
    const ok = await js(
      `(() => { const t = document.querySelector('[data-tile="${tid}"]'); const h = t.querySelector('[role="tooltip"]'); return t.hasAttribute('data-open') && getComputedStyle(h).visibility === 'visible' && /Source: /.test(h.textContent) && h.textContent.split('\\n')[1].length > 10 })()`,
    );
    if (!ok) r.hoverMissing.push(tid);
  }
  await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 1, y: 1 });
  if (shots !== "") {
    await js(
      "document.querySelector('section[aria-label=\"Pulse\"]').scrollTop = 0",
    );
    await sleep(300);
    const s = await send("Page.captureScreenshot", { format: "png" });
    writeFileSync(
      join(shots, `layout-${String(w)}.png`),
      Buffer.from(s.result.data, "base64"),
    );
  }
  // nothing but this machine: the page's own server and the service behind it
  r.outside = requests.filter(
    (u) =>
      !/^(https?:\/\/(localhost|127\.0\.0\.1)(:\d+)?\/|data:|blob:)/.test(u),
  );
  r.requests = requests.length;
  requests.length = 0;
  const fail =
    r.cut.length +
      r.overlap.length +
      r.rows.length +
      r.hoverMissing.length +
      r.outside.length >
      0 || r.tiles < 15;
  bad = bad || fail;
  console.log(JSON.stringify({ width: w, ok: !fail, ...r }));
}
quit(bad ? 1 : 0);

#!/usr/bin/env node
// Renders the cortex motion film (docs/reviews/phase12_motion.md) frame by frame in headless Chrome: the scene
// (scene.js) draws frame n as a pure function of n, the canvas is captured and piped into ffmpeg, so no
// frame is ever dropped or doubled and two renders give the same pictures. The music is the Promo
// Studio's own engine (promo/lib/music.mjs, D-108), mastered to −14 LUFS.
//
//   node promo/motion/render.mjs stills <16x9|9x16> <out dir> <t,t,…>   PNG stills at those times (s)
//   node promo/motion/render.mjs video  <16x9|9x16> <out.mp4>           the silent master, 60 fps
//   node promo/motion/render.mjs music  <out.wav>                       the track at −14 LUFS
//   node promo/motion/render.mjs mux    <video> <wav> <out.mp4>         picture + sound
//   node promo/motion/render.mjs sheets <video> <out dir>               frame sheets: every 0.25 s, every shot
//   node promo/motion/render.mjs compare <ref.mp4> <16x9 video> <out.png> the reference and ours side by side
//   node promo/motion/render.mjs verify <video>                         cuts on beats, black/repeated frames, loudness
//   node promo/motion/render.mjs finals <16x9 master> <9x16 master> <wav> <out dir>
//        cortex_motion_<fmt>.mp4 (music), ..._ohne_musik.mp4, Handy/… (< 30 MB each)
//
// Env: MOTION_ASSETS = the capture.mjs output folder (default /tmp/cxmotion/assets), MOTION_PORT (5288).
import { execSync, spawn } from "node:child_process";
import {
  createReadStream,
  existsSync,
  mkdirSync,
  readFileSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { createServer } from "node:http";
import { loadavg } from "node:os";
import { dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { launch } from "../lib/cdp.mjs";
import { blackFrames, frameDiffs, sceneCuts } from "../lib/check.mjs";
import { buildTrack, ffmpeg, loudness, probe } from "../lib/ff.mjs";
import { beatsOf } from "../lib/music.mjs";
import { BPM, DURATION, FPS, SPB } from "./timeline.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../..");
const ASSETS = process.env.MOTION_ASSETS ?? "/tmp/cxmotion/assets";
const PORT = Number(process.env.MOTION_PORT ?? 5288);
export const SIZES = { "16x9": [1920, 1080], "9x16": [1080, 1920] };
/** The film's track: the Promo Studio engine, 128 BPM, eight bars (15 s) and the tail. */
export const MUSIC = {
  seed: 108,
  bpm: BPM,
  arrangement: "intro:1 build:1 drop:4 build:1 drop:1",
  tail: 1.2,
};
export const LENGTH = DURATION;

/** The particle C of logo/cortex-logo.svg: every dot (x, y, r, rgb, alpha) and the spark's centre. */
export function cmark() {
  const svg = readFileSync(join(ROOT, "logo/cortex-logo.svg"), "utf8");
  const dots = [];
  let spark = null;
  for (const m of svg.matchAll(
    /<circle cx="([\d.]+)" cy="([\d.]+)" r="([\d.]+)" fill="([^"]+)"(?: fill-opacity="([\d.]+)")?\/>/g,
  )) {
    const [x, y, r] = [Number(m[1]), Number(m[2]), Number(m[3])];
    const fill = m[4];
    if (r >= 5) {
      if (fill === "#FF3B6B") spark = [x, y];
      continue;
    }
    let col;
    const rgb = fill.match(/rgb\((\d+), (\d+), (\d+)\)/);
    if (rgb) col = [Number(rgb[1]), Number(rgb[2]), Number(rgb[3])];
    else if (fill.startsWith("#"))
      col = [
        parseInt(fill.slice(1, 3), 16),
        parseInt(fill.slice(3, 5), 16),
        parseInt(fill.slice(5, 7), 16),
      ];
    else continue;
    dots.push([x, y, r, col, m[5] === undefined ? 1 : Number(m[5])]);
  }
  if (spark === null) throw new Error("no spark in the logo");
  return { dots, spark };
}

const TYPES = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".json": "application/json",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".woff2": "font/woff2",
};

function serve() {
  const cm = JSON.stringify(cmark());
  const fonts = join(ROOT, "app/node_modules/@fontsource/inter/files");
  const server = createServer((req, res) => {
    const url = decodeURIComponent(new URL(req.url, "http://x").pathname);
    let file = null;
    if (url === "/data/cmark.json") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(cm);
      return;
    }
    if (url.startsWith("/fonts/")) file = join(fonts, url.slice(7));
    else if (url.startsWith("/assets/")) file = join(ASSETS, url.slice(8));
    else file = join(HERE, url === "/" ? "index.html" : url.slice(1));
    if (file.includes("..") || !existsSync(file) || !statSync(file).isFile()) {
      res.writeHead(404);
      res.end();
      return;
    }
    res.writeHead(200, {
      "content-type": TYPES[extname(file)] ?? "application/octet-stream",
    });
    createReadStream(file).pipe(res);
  });
  return new Promise((r) => server.listen(PORT, "127.0.0.1", () => r(server)));
}

async function open(format) {
  const [w, h] = SIZES[format];
  const b = await launch({ width: w, height: h });
  await b.send("Emulation.setDeviceMetricsOverride", {
    width: w,
    height: h,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await b.send("Page.navigate", {
    url: `http://127.0.0.1:${PORT}/index.html?w=${w}&h=${h}`,
  });
  if (!(await b.waitFor("window.__motion !== undefined", 30_000)))
    throw new Error("scene did not load");
  await b.js("window.__motion.ready");
  return b;
}

const frameShot = (b) =>
  b.send("Page.captureScreenshot", { format: "png", optimizeForSpeed: true });

async function stills(format, dir, times) {
  mkdirSync(dir, { recursive: true });
  const b = await open(format);
  try {
    for (const t of times) {
      const n = Math.round(t * FPS);
      const name = await b.js(`window.__motion.frame(${n})`);
      const r = await frameShot(b);
      writeFileSync(
        join(dir, `f${String(n).padStart(4, "0")}.png`),
        Buffer.from(r.result.data, "base64"),
      );
      process.stdout.write(`${t.toFixed(2)}s ${name}\n`);
    }
  } finally {
    b.close();
  }
}

async function video(format, out) {
  const b = await open(format);
  const n = await b.js("window.__motion.frames");
  const ff = spawn(
    "ffmpeg",
    [
      "-hide_banner",
      "-loglevel",
      "error",
      "-y",
      "-f",
      "image2pipe",
      "-framerate",
      String(FPS),
      "-c:v",
      "png",
      "-i",
      "-",
      "-c:v",
      "libx264",
      "-preset",
      "slow",
      "-crf",
      "14",
      "-pix_fmt",
      "yuv420p",
      "-colorspace",
      "bt709",
      "-color_primaries",
      "bt709",
      "-color_trc",
      "bt709",
      "-movflags",
      "+faststart",
      "-r",
      String(FPS),
      out,
    ],
    { stdio: ["pipe", "inherit", "inherit"] },
  );
  const ms = [];
  try {
    for (let i = 0; i < n; i++) {
      const t0 = performance.now();
      await b.js(`window.__motion.frame(${i})`);
      const r = await frameShot(b);
      ms.push(performance.now() - t0);
      if (!ff.stdin.write(Buffer.from(r.result.data, "base64")))
        await new Promise((z) => ff.stdin.once("drain", z));
      if (i % 120 === 0) process.stdout.write(`frame ${i}/${n}\n`);
    }
  } finally {
    b.close();
    ff.stdin.end();
  }
  await new Promise((z) => ff.on("close", z));
  ms.sort((a, z) => a - z);
  const stat = {
    frames: n,
    ms_median: +ms[ms.length >> 1].toFixed(1),
    ms_p95: +ms[Math.floor(ms.length * 0.95)].toFixed(1),
    load1: +loadavg()[0].toFixed(2),
  };
  console.log(JSON.stringify(stat));
  return stat;
}

function music(outWav) {
  const raw = `${outWav}.full.wav`;
  const r = buildTrack(MUSIC, raw);
  // the film is 15.75 s: cut the track there with a short fade, then set the gain so the cut file lands
  // at −14 LUFS (the tail that was cut off held part of the loudness)
  let gain = 0;
  for (let round = 0; round < 4; round++) {
    ffmpeg([
      "-i",
      raw,
      "-af",
      `atrim=0:${LENGTH},afade=t=out:st=${LENGTH - 0.45}:d=0.45,volume=${gain}dB,alimiter=limit=0.89:level=false`,
      "-ar",
      "48000",
      "-c:a",
      "pcm_s16le",
      outWav,
    ]);
    const lu = loudness(outWav);
    if (Math.abs(lu.integrated + 14) <= 0.2) break;
    gain += -14 - lu.integrated;
  }
  const lu = loudness(outWav);
  console.log(
    JSON.stringify({
      beats: r.beats.bpm,
      key: r.key,
      gain_db: +gain.toFixed(2),
      loudness: lu,
    }),
  );
  return lu;
}

function mux(vid, wav, out) {
  const args = ["-i", vid];
  if (wav !== "-") args.push("-i", wav);
  args.push("-map", "0:v:0");
  if (wav !== "-")
    args.push("-map", "1:a:0", "-c:a", "aac", "-b:a", "256k", "-shortest");
  args.push("-c:v", "copy", "-movflags", "+faststart", out);
  ffmpeg(args);
}

// the moments of the reference (its laptop screen cut out) and ours that do the same job
export const PAIRS = [
  ["dust + vortex", 1.6, 1.9],
  ["collapse", 2.55, 2.7],
  ["logo lockup", 3.4, 3.5],
  ["3D word", 3.85, 4.05],
  ["typed word", 4.15, 4.5],
  ["type rows", 4.4, 4.95],
  ["zoom word", 4.6, 5.35],
  ["prompt box", 5.4, 6.3],
  ["answer", 6.35, 7.6],
  ["cards", 7.9, 8.6],
  ["word tunnel", 9.0, 9.8],
  ["mark grid", 9.95, 10.5],
  ["light grid", 10.35, 11.0],
  ["sphere", 10.85, 11.45],
  ["line drawing", 12.0, 12.6],
  ["ray burst", 12.8, 13.25],
  ["end lockup", 14.6, 14.6],
];

function sheets(vid, dir) {
  mkdirSync(dir, { recursive: true });
  const dur = Number(
    JSON.parse(
      execSync(
        `ffprobe -v error -show_entries format=duration -of json "${vid}"`,
        { encoding: "utf8" },
      ),
    ).format.duration,
  );
  const p = JSON.parse(
    execSync(
      `ffprobe -v error -show_entries stream=width,height -of json "${vid}"`,
      { encoding: "utf8" },
    ),
  ).streams[0];
  const tw = p.width > p.height ? 480 : 216;
  const cols = p.width > p.height ? 8 : 12;
  ffmpeg([
    "-i",
    vid,
    "-vf",
    `fps=4,scale=${tw}:-2,tile=${cols}x${Math.ceil((dur * 4) / cols)}:padding=4`,
    "-frames:v",
    "1",
    join(dir, "steps_025s.png"),
  ]);
  const shots = PAIRS.map((x) => x[2]);
  const sel = shots.map((t) => `eq(n\,${Math.round(t * FPS)})`).join("+");
  ffmpeg([
    "-i",
    vid,
    "-vf",
    `select='${sel}',scale=${tw * 2}:-2,tile=${p.width > p.height ? 4 : 6}x${p.width > p.height ? 5 : 3}:padding=6`,
    "-fps_mode",
    "passthrough",
    "-frames:v",
    "1",
    join(dir, "shots.png"),
  ]);
}

function compare(ref, vid, out) {
  // the reference is a phone filming a laptop: only its screen is used, cut to 16:9
  const parts = [];
  const tmp = `${out}.parts`;
  mkdirSync(tmp, { recursive: true });
  PAIRS.forEach(([, tr, to], i) => {
    const a = join(tmp, `${i}a.png`);
    const b = join(tmp, `${i}b.png`);
    ffmpeg([
      "-ss",
      String(tr),
      "-i",
      ref,
      "-frames:v",
      "1",
      "-vf",
      "crop=1040:585:40:640,scale=480:270",
      a,
    ]);
    ffmpeg([
      "-ss",
      String(to),
      "-i",
      vid,
      "-frames:v",
      "1",
      "-vf",
      "scale=480:270",
      b,
    ]);
    parts.push(a, b);
  });
  // pairs side by side (reference left, ours right), three pairs per row
  const n = PAIRS.length;
  const inputs = parts.flatMap((f) => ["-i", f]);
  const layout = [];
  for (let i = 0; i < n; i++) {
    const row = Math.floor(i / 3);
    const col = i % 3;
    layout.push(`${col * 980}_${row * 280}`, `${col * 980 + 486}_${row * 280}`);
  }
  ffmpeg([
    ...inputs,
    "-filter_complex",
    `xstack=inputs=${parts.length}:layout=${layout.join("|")}:fill=0x101014`,
    "-frames:v",
    "1",
    out,
  ]);
  execSync(`rm -rf "${tmp}"`);
}

function verify(vid) {
  const p = probe(vid);
  const v = p.streams.find((x) => x.codec_type === "video");
  const a = p.streams.find((x) => x.codec_type === "audio");
  const beats = beatsOf(MUSIC).beats.map((b) => b * FPS);
  // hard cuts the eye sees, and each one's distance to the nearest beat (half beats count: the
  // typing and the light grid turn on the off-beat), in frames
  const cuts = sceneCuts(vid, 0.3).map((t) => {
    const f = Math.round(t * FPS);
    const d = Math.min(
      ...beats.flatMap((b) => [
        Math.abs(f - b),
        Math.abs(f - (b + (FPS * SPB) / 2)),
      ]),
    );
    return { t: +t.toFixed(3), frame: f, offBeat: +d.toFixed(2) };
  });
  const diffs = frameDiffs(vid);
  const still = diffs
    .map((d, i) => [i, d])
    .filter(([i, d]) => i > 0 && d < 0.02)
    .map(([i]) => i);
  const out = {
    file: vid,
    size: `${v.width}x${v.height}`,
    fps: v.r_frame_rate,
    frames: Number(v.nb_frames),
    seconds: Number(p.format.duration),
    black: blackFrames(vid),
    repeatedFrames: still.length,
    repeated: still.slice(0, 20),
    cuts,
    cutsOffBeatOverOneFrame: cuts.filter((c) => c.offBeat > 1).length,
    loudness: a ? loudness(vid) : null,
  };
  console.log(JSON.stringify(out, null, 1));
  return out;
}

function finals(v16, v9, wav, dir) {
  mkdirSync(join(dir, "Handy"), { recursive: true });
  const out = [];
  for (const [fmt, v] of [
    ["16x9", v16],
    ["9x16", v9],
  ]) {
    const a = join(dir, `cortex_motion_${fmt}.mp4`);
    const b = join(dir, `cortex_motion_${fmt}_ohne_musik.mp4`);
    mux(v, wav, a);
    mux(v, "-", b);
    // phone copies: two-pass at a fixed rate, so each file stays under 30 MB
    for (const [src, name, music] of [
      [a, `cortex_motion_${fmt}.mp4`, true],
      [b, `cortex_motion_${fmt}_ohne_musik.mp4`, false],
    ]) {
      const dst = join(dir, "Handy", name);
      const log = join(dir, "Handy", `.pass-${fmt}`);
      const v = [
        "-c:v",
        "libx264",
        "-preset",
        "slow",
        "-b:v",
        "11M",
        "-maxrate",
        "14M",
        "-bufsize",
        "22M",
        "-pix_fmt",
        "yuv420p",
        "-passlogfile",
        log,
      ];
      ffmpeg(["-i", src, ...v, "-pass", "1", "-an", "-f", "mp4", "/dev/null"]);
      ffmpeg([
        "-i",
        src,
        ...v,
        "-pass",
        "2",
        ...(music ? ["-c:a", "aac", "-b:a", "192k"] : ["-an"]),
        "-movflags",
        "+faststart",
        dst,
      ]);
      execSync(`rm -f "${log}"*`);
      out.push(dst);
    }
    out.push(a, b);
  }
  for (const f of out)
    console.log(`${(statSync(f).size / 1e6).toFixed(1)} MB  ${f}`);
}

const main = process.argv[1] === fileURLToPath(import.meta.url);
const [cmd, a1, a2, a3] = main ? process.argv.slice(2) : [];
if (!main) {
  // imported (tests): nothing to run
} else if (cmd === "verify") verify(a1);
else if (cmd === "finals") finals(a1, a2, a3, process.argv[6]);
else if (cmd === "sheets") sheets(a1, a2);
else if (cmd === "compare") compare(a1, a2, a3);
else if (cmd === "music") music(a1);
else if (cmd === "mux") mux(a1, a2, a3);
else if (cmd === "stills" || cmd === "video") {
  const server = await serve();
  try {
    if (cmd === "stills") await stills(a1, a2, a3.split(",").map(Number));
    else await video(a1, a2);
  } finally {
    server.close();
  }
} else {
  console.error("usage: render.mjs stills|video|music|mux …");
  process.exit(2);
}

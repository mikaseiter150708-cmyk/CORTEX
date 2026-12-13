#!/usr/bin/env node
// Frame time of the particle engine with Flow (VIEW → MOTION → Flow), spec 09 §1.6 and the 60-fps rule
// (100k points on this Mac). Opens the engine lab (`#engine&n=…&flow=…`) of a running dev server in
// headless Chrome at 1440 × 900, 2x, and times k engine frames back to back, GPU-synced, at rest and
// in a morph, for Flow off, gentle and strong in every flow mode, Strong once with its Trails (D-116, the
// default) and once without. Prints one line per case and the load.
//   node scripts/flow_bench.mjs [base=http://localhost:5173/] [n=100000] [k=120]
import { loadavg } from 'node:os'
import { launch } from '../promo/lib/cdp.mjs'

const base = process.argv[2] ?? 'http://localhost:5173/'
const n = Number(process.argv[3] ?? 100000)
const k = Number(process.argv[4] ?? 120)
const rows = []
for (const [flow, trails] of [['off', 'off'], ['gentle', 'off'], ['strong', 'off'], ['strong', 'on']]) {
  for (const mode of flow === 'off' ? [0] : [0, 1, 2, 3]) {
    const b = await launch({ width: 1440, height: 900 })
    try {
      await b.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 2, mobile: false })
      await b.send('Page.navigate', { url: `${base}#engine&n=${n}&flow=${flow}&flowMode=${mode}&trails=${trails}` })
      if (!(await b.waitFor('typeof window.__cortexBench === "function"', 60_000))) throw new Error('no engine lab')
      await b.js('new Promise((r) => setTimeout(r, 1500))')
      await b.js(`window.__cortexBench(30, false)`)
      const rest = await b.js(`window.__cortexBench(${k}, false)`)
      const morph = await b.js(`window.__cortexBench(${k}, true)`)
      rows.push({ flow, trails, mode, rest: +rest.toFixed(2), morph: +morph.toFixed(2) })
      console.log(`n ${n}  flow ${flow.padEnd(6)} trails ${trails.padEnd(3)} mode ${mode}  rest ${rest.toFixed(2)} ms/frame  morph ${morph.toFixed(2)} ms/frame  (60 fps = 16.7 ms)  load ${loadavg()[0].toFixed(2)}`)
    } finally {
      b.close()
    }
  }
}

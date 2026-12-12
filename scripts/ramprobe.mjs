#!/usr/bin/env node
// Where the memory of the page is (spec/20_wenig_ram.md §4.3): starts the service and the app like
// scripts/ramcheck.mjs, lets the page come to rest, and writes what `footprint` and `vmmap --summary`
// say about the WebContent and the WebKit GPU process (IOSurface, IOAccelerator, MALLOC, JS VM, …).
//
//   node scripts/ramprobe.mjs --label before [--test "unfocused;hash=demo=round"] [--wait 18000] [--shot f.png]
//   --home DIR  --port N     record folder and port of the measured service (never the dev service)
//
// Output: target/ramprobe-<label>/{web_content,web_gpu}.{footprint,regions,vmmap}.txt and a short table.
import { spawn, spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const args = process.argv.slice(2)
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
const home = resolve(root, opt('home', 'target/ram-home-100000'))
const port = Number(opt('port', '7789'))
const label = opt('label', 'probe')
const test = opt('test', 'unfocused')
const wait = Number(opt('wait', '18000'))
const bin = (name) => join(root, 'target', 'release', name)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const env = {
  ...process.env,
  CORTEX_HOME: home,
  CORTEX_KEY_SOURCE: 'file',
  CORTEX_DEV: '1',
  CORTEX_DISCOVERY_HOME: join(home, 'home'),
}
const family = () => {
  const out = spawnSync('python3', [join(root, 'scripts/ram_family.py'), '--home', home], { encoding: 'utf8' })
  try {
    return JSON.parse(out.stdout).processes
  } catch {
    return []
  }
}

mkdirSync(join(home, 'home'), { recursive: true })
const service = spawn(bin('cortex'), ['daemon', '--port', String(port)], { env, stdio: 'ignore' })
let app = 0
let exit = 0
try {
  for (let i = 0; i < 300 && !existsSync(join(home, 'api.port')); i++) await sleep(200)
  for (let i = 0; i < 100; i++) {
    try {
      const p = readFileSync(join(home, 'api.port'), 'utf8').trim()
      if ((await fetch(`http://127.0.0.1:${p}/api/health`)).status > 0) break
    } catch {
      await sleep(200)
    }
  }
  const out = spawnSync('python3', [join(root, 'scripts/ram_family.py'), '--spawn', bin('cortex-app')], {
    env: { ...env, CORTEX_APP_TEST: test },
    encoding: 'utf8',
  })
  app = Number(out.stdout.trim())
  if (!Number.isInteger(app) || app <= 0) throw new Error(`the app did not start: ${out.stderr}`)
  for (let i = 0; i < 240 && !family().some((p) => p.role === 'web_content'); i++) await sleep(250)
  await sleep(wait)
  const dir = join(root, 'target', `ramprobe-${label}`)
  mkdirSync(dir, { recursive: true })
  const rows = family()
  // a covered window is hidden for the page: say so with the numbers
  const seen = spawnSync('swift', [join(root, 'scripts/window_seen.swift')], { encoding: 'utf8' })
  console.log(`window ${seen.stdout.trim() || '(not looked at)'}`)
  for (const p of rows) {
    console.log(`${p.role.padEnd(12)} pid ${String(p.pid).padEnd(7)} ${(p.bytes / 1048576).toFixed(1)} MiB`)
    if (p.role !== 'web_content' && p.role !== 'web_gpu') continue
    for (const [name, tool, a] of [
      ['footprint', 'footprint', [String(p.pid)]],
      ['regions', 'footprint', ['-v', String(p.pid)]], // every region with its size: surfaces by size
      ['vmmap', 'vmmap', ['--summary', String(p.pid)]],
    ]) {
      const r = spawnSync(tool, a, { encoding: 'utf8', maxBuffer: 64 * 1048576 })
      writeFileSync(join(dir, `${p.role}.${name}.txt`), `${r.stdout}\n${r.stderr}`)
    }
  }
  // `--shot file.png`: a picture of the app's window as it is (not brought to the front), to see
  // that the measured page shows what it should
  const shot = opt('shot', '')
  if (shot !== '') {
    const id = spawnSync('swift', [join(root, 'scripts/window_id.swift'), 'cortex-app'], { encoding: 'utf8' }).stdout.trim()
    if (id !== '') spawnSync('screencapture', ['-x', '-o', '-l', id, resolve(root, shot)])
    console.log(id === '' ? 'no window to take a picture of' : `picture in ${shot}`)
  }
  console.log(`written to ${dir}`)
} catch (e) {
  console.error(String(e?.message ?? e))
  exit = 2
} finally {
  if (app > 0) {
    try {
      process.kill(app, 'SIGTERM')
    } catch {
      /* already gone */
    }
    await sleep(1500)
  }
  service.kill('SIGTERM')
}
process.exit(exit)

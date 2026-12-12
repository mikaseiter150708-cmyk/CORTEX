#!/usr/bin/env node
// Part of promo/studio.sh seed: makes the invented record's sign-in profile ("demo", a random password
// kept in the record folder, 0600), turns the sign-in at start and the start film off, installs the
// demo corpus through the service and the Range demo links, and waits for the service's jobs. Only
// talks to 127.0.0.1.   node promo/lib/setup.mjs <record folder>
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { randomBytes } from 'node:crypto'
import { join } from 'node:path'
import { request } from 'node:http'

const home = process.argv[2]
if (!home) {
  console.error('usage: setup.mjs <record folder>')
  process.exit(2)
}
const token = readFileSync(join(home, 'api.token'), 'utf8').trim()
const port = Number(readFileSync(join(home, 'api.port'), 'utf8').trim())
const api = (method, path, body) =>
  new Promise((resolve, reject) => {
    const data = body === undefined ? undefined : JSON.stringify(body)
    const req = request(
      { host: '127.0.0.1', port, path, method, headers: { 'x-cortex-token': token, 'content-type': 'application/json' } },
      (res) => {
        let buf = ''
        res.on('data', (c) => (buf += c))
        res.on('end', () => {
          let v = {}
          try {
            v = JSON.parse(buf)
          } catch {}
          if ((res.statusCode ?? 500) >= 400) reject(new Error(`${method} ${path}: ${res.statusCode} ${buf.slice(0, 300)}`))
          else resolve(v)
        })
      },
    )
    req.on('error', reject)
    if (data !== undefined) req.write(data)
    req.end()
  })
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
for (let i = 0; i < 60; i++) {
  try {
    await api('GET', '/api/lock')
    break
  } catch {
    await sleep(500)
  }
}
const pwFile = join(home, 'demo-password.txt')
if (!existsSync(pwFile)) {
  writeFileSync(pwFile, `demo-${randomBytes(12).toString('hex')}`, { mode: 0o600 })
  await api('POST', '/api/lock/create', { username: 'demo', password: readFileSync(pwFile, 'utf8').trim() })
}
const password = readFileSync(pwFile, 'utf8').trim()
const lock = await api('GET', '/api/lock')
if (lock.locked === true) await api('POST', '/api/lock/unlock', { username: 'demo', password })
await api('PATCH', '/api/lock/settings', { login_at_start: false, start_film: 'off', password })
console.log('installing the demo corpus…')
console.log(JSON.stringify(await api('POST', '/api/demo/install', {})))
console.log(JSON.stringify(await api('POST', '/api/range/demo-links', {})))
// the lesson of the "Never again" film (style F), made the way an agent makes it after a correction:
// the record's own correction tool (the corpus's conversation demo-conv-0513 is that correction)
console.log(
  JSON.stringify(
    await api('POST', '/api/tools/correct', {
      mistake: 'Started a forty-minute render without asking.',
      fix: 'Ask first, the machine is needed.',
      rule: 'Ask before starting a render that runs longer than a few minutes.',
      severity: 'high',
    }),
  ),
)
// three more corrections of the demo corpus as lessons, for the variants of the "Never again" film
for (const c of [
  { mistake: 'Committed straight to main.', fix: 'Use a branch and a pull request.', rule: 'Never commit to main. Always a branch and a pull request.', severity: 'high' },
  { mistake: 'Deleted old asset folders without asking.', fix: 'Show the list first and wait for a yes.', rule: 'Never delete files without showing the list first and waiting for a yes.', severity: 'critical' },
  { mistake: 'Wrote the invoice in EUR.', fix: 'Invoices are in CHF.', rule: 'Invoices are always in CHF.', severity: 'med' },
])
  console.log(JSON.stringify(await api('POST', '/api/tools/correct', c)))
for (let i = 0; i < 300; i++) {
  const st = await api('GET', '/api/status')
  if ((st.jobs ?? []).length === 0 && i > 4) break
  await sleep(1000)
}
console.log(JSON.stringify((await api('GET', '/api/status')).counts))

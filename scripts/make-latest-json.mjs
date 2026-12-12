#!/usr/bin/env node
// 07 §8.5/§8.7: the updater manifest from the release artefacts.
//   node scripts/make-latest-json.mjs <bundle dir> <version> [notes]   → latest.json on stdout
// The download URL is the endpoint's folder from tauri.release.conf.json (the owner's host).
// A universal build serves both platforms with the same archive (07 §8.7 [prüfen]).
import { readFileSync, existsSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const [dir, version, notes = ''] = process.argv.slice(2)
if (!dir || !version) {
  console.error('usage: make-latest-json.mjs <bundle dir> <version> [notes]')
  process.exit(2)
}
const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const rel = JSON.parse(readFileSync(join(root, 'app/src-tauri/tauri.release.conf.json'), 'utf8'))
const endpoint = rel.plugins?.updater?.endpoints?.[0] ?? ''
if (endpoint.includes('OWNER')) {
  console.error('tauri.release.conf.json still names the placeholder update host')
  process.exit(3)
}
const archive = join(dir, 'macos', 'CORTEX.app.tar.gz')
const sigFile = `${archive}.sig`
if (!existsSync(archive) || !existsSync(sigFile)) {
  console.error(`missing ${archive} or its .sig (createUpdaterArtifacts in tauri.release.conf.json)`)
  process.exit(1)
}
const base = endpoint.slice(0, endpoint.lastIndexOf('/') + 1)
const entry = { signature: readFileSync(sigFile, 'utf8').trim(), url: `${base}CORTEX_${version}_universal.app.tar.gz` }
const manifest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: { 'darwin-aarch64': entry, 'darwin-x86_64': entry },
}
process.stdout.write(JSON.stringify(manifest, null, 2) + '\n')

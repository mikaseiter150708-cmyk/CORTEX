#!/usr/bin/env node
// The code lines of the start film (spec 21 §3): about 600 real lines of CORTEX's own source — Rust from
// `crates/**/*.rs`, TypeScript from `app/src/**/*.ts(x)` — chosen at build time and written to
// `app/src/boot/codelines.txt` (≤ 40 KB). The film draws the brain with them; nothing of the record
// ever goes in.
//
//   node scripts/build_codelines.mjs            write the file
//   node scripts/build_codelines.mjs --check    exit 1 when the file is not what the source gives now
//
// Filters (all required, §3): no comments at all (so no names in comments), no test code or test data
// (test files, fixtures, everything after `#[cfg(test)]`), no URLs, e-mail or IP addresses, no paths
// with user names, nothing that looks like a key (sk-/ghp_ prefixes, base64 or hex runs ≥ 24, high
// entropy tokens), no words about secrets, plain printable ASCII only (the film's glyph atlas), at most
// 64 characters, leading white space removed. Lines that look like CORTEX are preferred: function
// signatures, impl blocks, match arms, shader lines, the record's own words (seal, ledger, recall …).
import { readdirSync, readFileSync, writeFileSync, statSync } from 'node:fs'
import { dirname, join, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const OUT = join(root, 'app/src/boot/codelines.txt')
const WANT = 600
const MAX_BYTES = 40 * 1024
const PER_FILE = 10

/** Every file below `dir` with one of the extensions, sorted (the result must not depend on the disk). */
function walk(dir, exts, out = []) {
  for (const name of readdirSync(dir).sort()) {
    if (name === 'node_modules' || name === 'target' || name.startsWith('.')) continue
    const p = join(dir, name)
    const st = statSync(p)
    if (st.isDirectory()) walk(p, exts, out)
    else if (exts.some((e) => name.endsWith(e))) out.push(p)
  }
  return out
}

/** Test code and test data never appear in the film. */
function isTestFile(rel) {
  return (
    /(^|\/)(tests?|fixtures|benches|examples)\//.test(rel) ||
    /\.test\.tsx?$/.test(rel) ||
    /(_test|_tests)\.rs$/.test(rel) ||
    /fixtures?\.tsx?$/.test(rel) ||
    rel.startsWith('app/src/boot/') // the film's own code does not draw itself
  )
}

const URL_RE = /\b[a-z][a-z0-9+.-]*:\/\/|www\.|\.(com|org|net|io|dev|app|ch|de)\b/i
const MAIL_RE = /[^\s@]+@[^\s@]+\.[a-z]{2,}/i
const IP_RE = /\b\d{1,3}(\.\d{1,3}){3}\b|\b[0-9a-f]{1,4}(:[0-9a-f]{1,4}){3,7}\b|::1\b/i
const USER_PATH_RE = /\/Users\/|\/home\/|[A-Z]:\\\\|~\/|\$HOME|Application Support/i
const KEY_PREFIX_RE = /\b(sk|pk|rk)-[A-Za-z0-9]|ghp_|gho_|github_pat_|xox[abp]-|AKIA[0-9A-Z]/
const B64_RE = /[A-Za-z0-9+/_-]{24,}={0,2}/
const HEX_RE = /[0-9a-fA-F]{24,}/
const SECRET_WORDS = /passw|secret|token|api[_-]?key|credential|private|keychain|salt|nonce|recovery/i
// words of the person's own world that must not show up even in code (owner, user names, real sources)
const PERSONAL = /mika|seiter|lena|clx|downloads|desktop|documents/i

/** Shannon entropy in bits per character. */
function entropy(s) {
  const n = new Map()
  for (const ch of s) n.set(ch, (n.get(ch) ?? 0) + 1)
  let h = 0
  for (const c of n.values()) {
    const p = c / s.length
    h -= p * Math.log2(p)
  }
  return h
}

/** A token of ≥ 20 characters with high entropy looks like a key. */
function keyish(line) {
  for (const tok of line.split(/[^A-Za-z0-9+/=_-]+/)) {
    if (tok.length >= 20 && entropy(tok) > 3.6) return true
  }
  return false
}

/** Whether a trimmed source line may be shown. */
export function allowed(line) {
  if (line.length < 18 || line.length > 64) return false
  if (!/^[\x20-\x7e]+$/.test(line)) return false // printable ASCII only (the glyph atlas)
  if (/^(\/\/|\/\*|\*|#!|#\[|\/\/\/|<!--)/.test(line)) return false // comments, attributes, shebangs
  if (line.includes('//') || line.includes('/*') || line.includes('*/')) return false // trailing comments
  if (/^(use |import |export \{|export \* |mod |extern )/.test(line)) return false // plumbing
  if (/^[})\];,]+$/.test(line)) return false
  if (URL_RE.test(line) || MAIL_RE.test(line) || IP_RE.test(line) || USER_PATH_RE.test(line)) return false
  if (KEY_PREFIX_RE.test(line) || B64_RE.test(line) || HEX_RE.test(line) || keyish(line)) return false
  if (SECRET_WORDS.test(line) || PERSONAL.test(line)) return false
  if (/\btest|assert|expect\(|fixture|example|dummy|lorem/i.test(line)) return false // test data
  if (/console\.|println!|eprintln!|dbg!/.test(line)) return false
  // string literals carry prose or data, not code: at most a short one
  const lits = line.match(/(["'`])(?:\\.|(?!\1).)*\1/g) ?? []
  if (lits.some((l) => l.length > 18 || /\s/.test(l.slice(1, -1)))) return false
  return true
}

/** How much a line looks like CORTEX (spec 21 §3). */
function score(line, rust) {
  let s = 0
  if (/^(pub(\([a-z]+\))? )?(async )?fn /.test(line)) s += 6
  if (/^(export )?(async )?function |=> \{$|\): [A-Za-z<>[\]| ]+ \{$/.test(line)) s += 5
  if (/^impl\b|^(pub )?(struct|enum|trait|type) /.test(line)) s += 5
  if (/=>/.test(line) && rust) s += 3
  if (/\b(vec[234]|mat4|uniform|gl_Position|texelFetch|sampler2D|smoothstep|mix\()/.test(line)) s += 5
  if (/\b(record|lesson|seal|ledger|recall|cortex|brain|spark|memory|anatomy|sealed|verify|merkle)/i.test(line))
    s += 4
  if (/\b(let|const|match|if|for|return)\b/.test(line)) s += 1
  if (/[{(]/.test(line)) s += 1
  // longer lines draw longer paths; very short ones look like noise
  s += Math.min(3, (line.length - 18) / 12)
  return s
}

/** FNV-1a, for a stable tie-break that is not the file order. */
function fnv(s) {
  let h = 0x811c9dc5
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i)
    h = Math.imul(h, 0x01000193) >>> 0
  }
  return h
}

export function collect() {
  const files = [
    ...walk(join(root, 'crates'), ['.rs']),
    ...walk(join(root, 'app/src'), ['.ts', '.tsx']).filter((f) => !f.endsWith('.d.css.ts')),
  ]
  const seen = new Set()
  const picked = []
  for (const f of files) {
    const rel = relative(root, f).split(sep).join('/')
    if (isTestFile(rel)) continue
    const rust = f.endsWith('.rs')
    let text = readFileSync(f, 'utf8')
    if (rust) {
      const cut = text.indexOf('#[cfg(test)]')
      if (cut >= 0) text = text.slice(0, cut)
    }
    const mine = []
    for (const raw of text.split('\n')) {
      const line = raw.trim()
      if (seen.has(line) || !allowed(line)) continue
      seen.add(line)
      mine.push({ line, s: score(line, rust), h: fnv(line) })
    }
    // at most a few lines per file, its most CORTEX-like ones: the film shows the whole program
    mine.sort((a, b) => b.s - a.s || a.h - b.h)
    picked.push(...mine.slice(0, PER_FILE))
  }
  picked.sort((a, b) => b.s - a.s || a.h - b.h)
  const out = []
  let bytes = 0
  for (const p of picked) {
    if (out.length >= WANT || bytes + p.line.length + 1 > MAX_BYTES) break
    out.push(p.line)
    bytes += p.line.length + 1
  }
  // the film draws them in its own seeded order; the file is sorted by hash so neighbours are unrelated
  out.sort((a, b) => fnv(a) - fnv(b))
  return `${out.join('\n')}\n`
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const text = collect()
  if (process.argv.includes('--check')) {
    const now = readFileSync(OUT, 'utf8')
    if (now !== text) {
      console.error('app/src/boot/codelines.txt is out of date: run node scripts/build_codelines.mjs')
      process.exit(1)
    }
    process.exit(0)
  }
  writeFileSync(OUT, text)
  const lines = text.trim().split('\n')
  console.log(JSON.stringify({ lines: lines.length, bytes: Buffer.byteLength(text) }))
}

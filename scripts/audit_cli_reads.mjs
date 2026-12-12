#!/usr/bin/env node
// Spec 23 §4: the one-time look back after the CLI read gap was closed (D-066). Read-only.
//
// Counts, from one record, everything the person's own profiles (`cli` on the socket, `app` with
// the token) read through `recall_log` since the beginning — by client, by time of day and by space —
// what went out (`egress_log`), and how many `human` entries came in through the quick capture
// (the route a forged `x-cortex-tty: 1` used). It prints counts only: no query, no entry, no title.
// Nothing is deleted; suspicious `human` entries are for the person to look at in the Inbox.
//
//   node scripts/audit_cli_reads.mjs --home <record folder> [--bin <cortex binary>] [--markdown]
//                                    [--write-doc <docs/SECURITY.md> --label <name of the record>]
//
// `--write-doc` writes the section itself (spec 23 §4, §5 test 11): it replaces what stands between
// `<!-- audit-cli-reads:begin -->` and `<!-- audit-cli-reads:end -->` in that file (or adds both
// markers at the end) and leaves the rest of the document as it is. Counts only, as on stdout.
//
// The work is done by the hidden command `cortex audit-cli-reads`, which opens the database with
// SQLITE_OPEN_READ_ONLY and `query_only`, runs no migration and creates no key. The record's key
// comes from where the record keeps it: `CORTEX_KEY_SOURCE=file` for development records
// (`dev.key`), else the keychain — so on the person's own record, only the person runs this.
import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const args = process.argv.slice(2)
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
const home = opt('home')
if (!home) {
  console.error('usage: node scripts/audit_cli_reads.mjs --home <record folder> [--bin <cortex>] [--markdown]')
  process.exit(2)
}
const bin =
  opt('bin') ??
  [join(root, 'target/release/cortex'), join(root, 'target/debug/cortex')].find((p) => existsSync(p)) ??
  'cortex'
const r = spawnSync(bin, ['--json', '--home', resolve(home), 'audit-cli-reads'], {
  encoding: 'utf8',
  env: { ...process.env, CORTEX_HOME: resolve(home) },
})
if (r.status !== 0) {
  console.error(r.stdout || r.stderr || `cortex exited with ${r.status}`)
  process.exit(1)
}
const v = JSON.parse(r.stdout)
const doc = opt('write-doc')
if (!args.includes('--markdown') && !doc) {
  console.log(JSON.stringify(v, null, 2))
  process.exit(0)
}
const table = (rows, cols) =>
  rows.length === 0
    ? '_none_\n'
    : `| ${cols.join(' | ')} |\n|${cols.map(() => '---').join('|')}|\n` +
      rows.map((x) => `| ${cols.map((c) => x[c] ?? '').join(' | ')} |`).join('\n') +
      '\n'
const day = (ms) => (ms ? new Date(ms).toISOString().slice(0, 10) : '–')
const t = v.reads_total ?? {}
const label = opt('label', 'Record')
const section = [
  `**${label}** — look back of ${new Date().toISOString().slice(0, 10)} (counts only, read-only).`,
  '',
  `Reads of the person's own profiles: **${t.reads ?? 0}** (${day(t.first_ms)} … ${day(t.last_ms)}).`,
  '',
  'By client and door:',
  '',
  table(v.reads_by_client, ['client', 'channel', 'reads']),
  'By time of day (local):',
  '',
  table(v.reads_by_time_of_day, ['time_of_day', 'reads']),
  'By space of the entries returned:',
  '',
  table(v.reads_by_space, ['space', 'ai_access', 'reads', 'items']),
  'Ways out (egress_log) of those profiles:',
  '',
  table(v.egress_by_route, ['route', 'outcome', 'n']),
  `\`human\` entries of the quick capture (socket or window, not told apart before D-066): **${v.human_entries_via_quick_capture?.human_quick_captures ?? 0}**.`,
  '',
].join('\n')
if (!doc) {
  console.log(section)
  process.exit(0)
}
// write the section into the document between its markers; everything else stays as it is
const BEGIN = '<!-- audit-cli-reads:begin -->'
const END = '<!-- audit-cli-reads:end -->'
const text = existsSync(doc) ? readFileSync(doc, 'utf8') : ''
const block = `${BEGIN}\n${section}\n${END}`
const a = text.indexOf(BEGIN)
const b = text.indexOf(END)
const next =
  a >= 0 && b > a
    ? text.slice(0, a) + block + text.slice(b + END.length)
    : `${text.replace(/\n*$/, '\n\n')}${block}\n`
writeFileSync(`${doc}.tmp`, next)
renameSync(`${doc}.tmp`, doc)
console.log(`wrote the look back into ${doc}`)

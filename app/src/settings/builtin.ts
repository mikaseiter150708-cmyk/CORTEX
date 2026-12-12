// The built-in AI (spec 22) as the app shows it: what `GET /api/builtin` says (offer, models of the
// catalogue with what was measured and their licences, what is installed, the quality per task, the
// download), and the pure sentences of §1 and §6 built from it.
import { z } from 'zod'

const Score = z
  .object({
    f1: z.number().nullable().optional(),
    json_valid: z.number().nullable().optional(),
    quote_fidelity: z.number().nullable().optional(),
    quality: z.string().nullable().optional(),
    note: z.string().optional(),
  })
  .loose()

export const Entry = z
  .object({
    name: z.string(),
    display: z.string(),
    version: z.string(),
    tier: z.string(),
    default: z.boolean(),
    license: z.string(),
    license_url: z.string(),
    notice: z.string(),
    size: z.string(),
    size_bytes: z.number(),
    params_b: z.number(),
    host: z.string(),
    revision: z.string(),
    installed: z.boolean(),
    partial_bytes: z.number(),
    measured: z
      .object({
        device: z.string().nullable().optional(),
        words_per_s: z.number().nullable().optional(),
        tokens_out_per_s: z.number().nullable().optional(),
        tasks: z.record(z.string(), Score).optional(),
      })
      .loose(),
  })
  .loose()
export type Entry = z.infer<typeof Entry>

const Offer = z.union([
  z.object({
    offered: z.literal('yes'),
    tier: z.string(),
    default: z.string(),
    choices: z.array(z.string()),
  }),
  z.object({ offered: z.literal('no'), reason: z.string() }),
])

export const Builtin = z
  .object({
    offer: Offer,
    engine: z.string(),
    mode: z.unknown(),
    model: z.string().nullable(),
    choices: z.array(Entry),
    installed: z.array(z.string()),
    catalogue: z
      .object({
        this_tier: z.string(),
        models: z.array(Entry.extend({ allowed: z.boolean() })),
        not_offered: z.array(
          z.object({ name: z.string(), display: z.string(), tier: z.string(), reason: z.string() }).loose(),
        ),
        empty_tiers: z.array(z.object({ tier: z.string(), reason: z.string() }).loose()),
      })
      .loose()
      .optional(),
    quality: z.record(z.string(), z.string()),
    quality_lines: z.array(z.string()),
    subscription_found: z.boolean().optional(),
    bench: z.object({ words_per_s: z.number().optional() }).loose().nullable().optional(),
    download: z
      .object({
        job: z.string(),
        status: z.string(),
        progress: z.number(),
        detail: z.unknown(),
        error: z.string().nullable().optional(),
      })
      .nullable(),
    leave: z.object({ name: z.string(), host: z.string().nullable(), last: z.unknown() }).loose(),
    runtime: z.object({
      name: z.string(),
      version: z.string(),
      license: z.string(),
      license_url: z.string(),
      notice: z.string(),
    }),
  })
  .loose()
export type Builtin = z.infer<typeof Builtin>

/** The sentence for Macs without Apple silicon (spec 22 §1). */
export const NOT_APPLE_SILICON = 'Built-in AI needs Apple silicon. Use a subscription, Ollama or No AI.'

/** The line under "Built-in AI (offline)" in the onboarding (spec 22 §1). */
export function offlineLine(size: string): string {
  return `Runs on this Mac. Nothing leaves it. One download of ${size}.`
}

/** The model the onboarding would download: the default of this Mac's tier. */
export function defaultEntry(b: Builtin | null): Entry | null {
  if (b === null || b.offer.offered !== 'yes') return null
  const want = b.offer.default
  return b.choices.find((e) => e.name === want) ?? null
}

/** Is "Built-in AI" the recommended choice? (spec 22 §1: offered and no subscription or key found) */
export function recommended(b: Builtin | null): boolean {
  return b !== null && b.offer.offered === 'yes' && b.subscription_found !== true
}

/** "≈ 38 words/s on this Mac", from the benchmark on this Mac; before it ran, the catalogue's
 *  measurement of the chosen model with the device it was measured on ("≈ 21 words/s · 26 tokens/s,
 *  measured on an Apple M2 Pro, 16 GB"); null when neither exists. */
export function speedText(b: Builtin | null): string | null {
  const w = b?.bench?.words_per_s
  if (w !== undefined && Number.isFinite(w) && w > 0) return `≈ ${String(Math.round(w))} words/s on this Mac`
  const e = b?.choices.find((c) => c.name === b.model)
  const mw = e?.measured.words_per_s
  if (e === undefined || mw === null || mw === undefined || !(mw > 0)) return null
  const tok = e.measured.tokens_out_per_s
  const device = (e.measured.device ?? '').replace(/\s*\(.*\)\s*$/, '')
  return `≈ ${String(Math.round(mw))} words/s${tok !== null && tok !== undefined && tok > 0 ? ` · ${tok.toFixed(1)} tokens/s` : ''}${device === '' ? '' : `, measured on an ${device}`}`
}

/** One row per task for Settings → Models: the task and how it runs ("full", "No-AI method
 *  (built-in model not good enough yet)"). Without a model every task runs the No-AI way: one
 *  sentence instead of six rows that say the same (critic round 2). */
export function qualityRows(b: Builtin | null): { task: string; runs: string }[] | string {
  if (b === null) return []
  if (b.model === null || !b.installed.includes(b.model))
    return 'Until a model is on this Mac, every task uses the No-AI method.'
  return b.quality_lines.map((l) => {
    const at = l.indexOf(': ')
    return at < 0 ? { task: l, runs: '' } : { task: l.slice(0, at), runs: l.slice(at + 2) }
  })
}

/** The quality line of Settings: "Lessons: full · Notes: draft quality · Ask: full" (spec 22 §1, §6). */
export function qualityLine(b: Builtin | null): string {
  return (b?.quality_lines ?? []).join(' · ')
}

type DownloadDetail = { done?: number; total?: number; bytes_per_s?: number; eta_s?: number | null }

const gb = (n: number): string => `${(n / 1e9).toFixed(1)} GB`

/** The download as Activity shows it: "1.2 GB of 4.9 GB · 18 MB/s · 3 min left" (spec 22 §1). */
export function downloadText(b: Builtin | null): string | null {
  const d = b?.download
  if (d === null || d === undefined) return null
  if (d.status === 'failed') return d.error ?? 'The download failed.'
  return progressText(d.detail, d.status)
}

/** The progress of a download job from its detail: size, speed, time left (the status line too). */
export function progressText(detail: unknown, status = 'running'): string {
  const x = (detail ?? {}) as DownloadDetail
  const parts: string[] = []
  if (typeof x.done === 'number' && typeof x.total === 'number') parts.push(`${gb(x.done)} of ${gb(x.total)}`)
  if (typeof x.bytes_per_s === 'number' && x.bytes_per_s > 0)
    parts.push(`${String(Math.round(x.bytes_per_s / 1e6))} MB/s`)
  if (typeof x.eta_s === 'number')
    parts.push(x.eta_s < 90 ? `${String(x.eta_s)} s left` : `${String(Math.round(x.eta_s / 60))} min left`)
  if (status === 'paused') parts.push('paused')
  if (status === 'retry_wait') parts.push('continues shortly')
  return parts.length > 0 ? parts.join(' · ') : 'starting…'
}

/** Licence rows for Settings → About → Licenses: the runtime, then every model on this Mac. */
export function licenseRows(
  b: Builtin | null,
): { what: string; license: string; url: string; notice: string }[] {
  if (b === null) return []
  const out = [
    {
      what: `${b.runtime.name} ${b.runtime.version} (runtime of the built-in AI)`,
      license: b.runtime.license,
      url: b.runtime.license_url,
      notice: b.runtime.notice,
    },
  ]
  for (const e of b.choices.filter((c) => c.installed)) {
    out.push({
      what: `${e.display} ${e.version} (built-in AI model)`,
      license: e.license,
      url: e.license_url,
      notice: e.notice,
    })
  }
  return out
}

/** The Mac sizes of the three tiers (spec 22 §2). */
export const TIER_MACS: Record<string, string> = {
  small: '8 GB',
  medium: '16–24 GB',
  large: '32 GB and more',
}

/** The Macs a model serves: its own group and every larger one (a model is never offered above the
 *  memory it needs, spec 22 §2). */
export const TIER_UP: Record<string, string> = {
  small: '8 GB and more',
  medium: '16 GB and more',
  large: '32 GB and more',
}

/** One row of "Change model": a model of the catalogue, a model measured and not taken, or a tier
 *  without a model of its own (critic round 3: the list held only the model in use). */
export type CatalogueRow =
  | { kind: 'model'; entry: Entry; tier: string; inUse: boolean; allowed: boolean }
  | { kind: 'not_offered'; display: string; tier: string; reason: string }
  | { kind: 'empty'; tier: string; reason: string }

const TIER_ORDER = ['small', 'medium', 'large']

/** The rows of "Change model", by tier: the models first, then what was measured and not taken,
 *  then the tiers that have no model; and the sentence about this Mac under the table. */
export function catalogueRows(b: Builtin | null): { rows: CatalogueRow[]; line: string } {
  if (b === null) return { rows: [], line: '' }
  const c = b.catalogue
  const models = c?.models ?? b.choices.map((e) => ({ ...e, allowed: true }))
  const rows: CatalogueRow[] = []
  for (const t of TIER_ORDER) {
    for (const e of models.filter((m) => m.tier === t))
      rows.push({
        kind: 'model',
        entry: e,
        tier: t,
        inUse: e.name === b.model && e.installed,
        allowed: e.allowed,
      })
    for (const n of (c?.not_offered ?? []).filter((m) => m.tier === t))
      rows.push({ kind: 'not_offered', display: n.display, tier: t, reason: n.reason })
    for (const n of (c?.empty_tiers ?? []).filter((m) => m.tier === t))
      rows.push({ kind: 'empty', tier: t, reason: n.reason })
  }
  const here = c === undefined ? '' : (TIER_MACS[c.this_tier] ?? '')
  const line =
    here === ''
      ? 'The catalogue comes with app updates; nothing is looked up on the internet.'
      : `This Mac is in the ${here} group: it can run every model for its group and the groups below. The catalogue comes with app updates; nothing is looked up on the internet.`
  return { rows, line }
}

import { describe, expect, it } from 'vitest'
import {
  Builtin,
  catalogueRows,
  defaultEntry,
  downloadText,
  licenseRows,
  offlineLine,
  qualityLine,
  qualityRows,
  recommended,
  speedText,
} from './builtin'

const entry = {
  name: 'small-model',
  display: 'Small Model',
  version: '2512',
  tier: 'small',
  default: true,
  license: 'Apache-2.0',
  license_url: 'https://huggingface.co/x/blob/abc/LICENSE',
  notice: 'Small Model by Someone, Apache-2.0.',
  size: '2.1 GB',
  size_bytes: 2_147_023_008,
  params_b: 3.4,
  host: 'huggingface.co',
  revision: 'abc',
  installed: true,
  partial_bytes: 0,
  measured: {},
}

const base = Builtin.parse({
  offer: { offered: 'yes', tier: 'small', default: 'small-model', choices: ['small-model'] },
  engine: 'builtin',
  mode: 'local',
  model: 'small-model',
  choices: [entry],
  installed: ['small-model'],
  quality: { classify: 'full', notes: 'no_ai' },
  quality_lines: ['Sorting: full', 'Notes: No-AI method (built-in model not good enough yet)'],
  subscription_found: false,
  bench: { words_per_s: 37.6, engine: 'builtin' },
  download: null,
  leave: { name: 'Model download', host: 'huggingface.co', last: { at: 1_796_288_400_000 } },
  runtime: { name: 'llama.cpp', version: 'v1.1.1', license: 'MIT', license_url: 'u', notice: 'ggml authors' },
})

describe('built-in AI in Settings (spec 22 §1, §6)', () => {
  it('says the speed measured on this Mac, the quality per task and the one-line promise', () => {
    expect(speedText(base)).toBe('≈ 38 words/s on this Mac')
    expect(speedText({ ...base, bench: null })).toBeNull()
    expect(qualityLine(base)).toBe('Sorting: full · Notes: No-AI method (built-in model not good enough yet)')
    expect(offlineLine('2.1 GB')).toBe('Runs on this Mac. Nothing leaves it. One download of 2.1 GB.')
    expect(defaultEntry(base)?.name).toBe('small-model')
    expect(recommended(base)).toBe(true)
    expect(recommended({ ...base, subscription_found: true })).toBe(false)
  })

  it('falls back to the speed measured for the catalogue, with its device (critic round 2)', () => {
    const measured = Builtin.parse({
      ...base,
      bench: null,
      choices: [
        {
          ...entry,
          measured: {
            device: "Apple M2 Pro, 16 GB (the owner's Mac, under its usual load)",
            words_per_s: 20.6,
            tokens_out_per_s: 26.1,
          },
        },
      ],
    })
    expect(speedText(measured)).toBe('≈ 21 words/s · 26.1 tokens/s, measured on an Apple M2 Pro, 16 GB')
  })

  it("has one row per task and one sentence without a model; never the team's wording", () => {
    const rows = qualityRows(base)
    expect(rows).toEqual([
      { task: 'Sorting', runs: 'full' },
      { task: 'Notes', runs: 'No-AI method (built-in model not good enough yet)' },
    ])
    expect(qualityRows({ ...base, model: null })).toBe(
      'Until a model is on this Mac, every task uses the No-AI method.',
    )
    expect(JSON.stringify(rows)).not.toContain('critic')
  })

  it('shows a download with size, speed and time left, paused or failed', () => {
    const d = (status: string, detail: unknown, error: string | null = null): Builtin => ({
      ...base,
      download: { job: 'j', status, progress: 0.25, detail, error },
    })
    expect(downloadText(d('running', { done: 1.2e9, total: 4.9e9, bytes_per_s: 18e6, eta_s: 205 }))).toBe(
      '1.2 GB of 4.9 GB · 18 MB/s · 3 min left',
    )
    expect(downloadText(d('paused', { done: 1.2e9, total: 4.9e9 }))).toBe('1.2 GB of 4.9 GB · paused')
    expect(
      downloadText(
        d('failed', {}, 'The model file did not match its checksum and was deleted. Try the download again.'),
      ),
    ).toContain('checksum')
    expect(downloadText(base)).toBeNull()
  })

  it('lists the runtime and the installed model with their licences (test 16)', () => {
    const r = licenseRows(base)
    expect(r.map((x) => x.license)).toEqual(['MIT', 'Apache-2.0'])
    expect(r[0]?.what).toContain('llama.cpp v1.1.1')
    expect(r[1]?.notice).toBe('Small Model by Someone, Apache-2.0.')
  })
})

describe('the window reports how fluid it is (spec 22 §5, test 10)', () => {
  it('turns frames between two looks into a frame rate, nothing when nothing was drawn', async () => {
    const { fpsBetween } = await import('./builtinFrames')
    expect(fpsBetween(100, 400, 5000)).toBe(60)
    expect(fpsBetween(100, 340, 5000)).toBe(48)
    expect(fpsBetween(100, 100, 5000)).toBeNull()
  })
})

describe('"Change model" lists the whole catalogue (spec 22 §1, §2; critic round 3)', () => {
  const withCat = Builtin.parse({
    ...base,
    catalogue: {
      this_tier: 'medium',
      models: [
        { ...entry, allowed: true },
        { ...entry, name: 'big', display: 'Big Model', tier: 'large', installed: false, allowed: false },
      ],
      not_offered: [
        { name: 'nine', display: 'Nine B', tier: 'medium', reason: 'Measured, not taken: too slow.' },
      ],
      empty_tiers: [{ tier: 'medium', reason: 'Uses the small one.' }],
    },
  })
  it('has every model, the one in use marked, the ones too large for this Mac greyed, by tier', () => {
    const { rows, line } = catalogueRows(withCat)
    expect(rows.map((r) => r.kind)).toEqual(['model', 'not_offered', 'empty', 'model'])
    const first = rows[0]
    expect(first?.kind === 'model' && first.inUse).toBe(true)
    const last = rows[3]
    expect(last?.kind === 'model' && last.allowed).toBe(false)
    expect(line).toContain('16–24 GB')
  })
  it('without the catalogue part of an older service still lists the choices', () => {
    expect(catalogueRows(base).rows).toHaveLength(1)
  })
})

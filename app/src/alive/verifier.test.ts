// @vitest-environment node
// The static proof verifier (06 §5.6, `public/proof-verifier.html`) checks the same packages as
// `cortex-verify`: the fixtures are made by the Rust test `alive_proof_fixture`, which also checks
// them with `cortex-verify`.
import { describe, expect, it } from 'vitest'
import html from '../../public/proof-verifier.html?raw'
import revealUrl from './fixtures/proof-reveal.zip?inline'
import sealedUrl from './fixtures/proof-sealed.zip?inline'

interface Check {
  id: string
  status: string
  detail: string
}
interface Verifier {
  verifyProof: (b: ArrayBuffer) => Promise<{ result: string; checks: Check[]; text: string | null }>
  fmtUs: (us: number) => string
}

function load(): Verifier {
  const m = /<script type="module" id="cortex-verifier">([\s\S]*?)<\/script>/.exec(html)
  if (m === null) throw new Error('no verifier script in the page')
  // the page's module without its `export`s, run as a function (the page part needs a document)
  const code = (m[1] ?? '').replace(/^(\s*)export /gm, '$1')
  // eslint-disable-next-line @typescript-eslint/no-implied-eval
  const make = new Function(`${code}\nreturn { verifyProof, fmtUs }`) as () => Verifier
  return make()
}

function fixture(dataUrl: string): ArrayBuffer {
  const b64 = dataUrl.slice(dataUrl.indexOf(',') + 1)
  return Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)).buffer
}

function status(checks: Check[]): Record<string, string> {
  return Object.fromEntries(checks.map((c) => [c.id, c.status]))
}

describe('proof verifier page', () => {
  it('accepts a revealed proof: P1–P7 hold, the stamps are left to cortex-verify', async () => {
    const v = load()
    const r = await v.verifyProof(fixture(revealUrl))
    expect(status(r.checks)).toEqual({
      P1: 'OK',
      P2: 'OK',
      P3: 'OK',
      P4: 'OK',
      P5: 'OK',
      P6: 'OK',
      P7: 'OK',
      P8: 'SKIP',
      P9: 'SKIP',
    })
    expect(r.result).toBe('INCOMPLETE')
    expect(r.text).toContain('café sign')
  })

  it('accepts a sealed proof without showing content', async () => {
    const v = load()
    const r = await v.verifyProof(fixture(sealedUrl))
    expect(status(r.checks)['P3']).toBe('SKIP')
    expect(r.result).toBe('INCOMPLETE')
    expect(r.text).toBeNull()
  })

  it('refuses a changed package', async () => {
    const v = load()
    const bytes = new Uint8Array(fixture(revealUrl))
    // change one byte inside the stored fingerprint.bin
    const name = new TextEncoder().encode('block/fingerprint.bin')
    let at = -1
    for (let i = 0; i < bytes.length - name.length; i++) {
      if (name.every((c, j) => bytes[i + j] === c)) {
        at = i
        break
      }
    }
    expect(at).toBeGreaterThan(0)
    const data = at + name.length
    bytes[data] = (bytes[data] ?? 0) ^ 0xff
    const r = await v.verifyProof(bytes.buffer)
    expect(r.result).toBe('INVALID')
    const bad = await v.verifyProof(new TextEncoder().encode('not a zip').buffer)
    expect(bad.checks[0]?.status).toBe('FAIL')
  })

  it('formats sealed_at like cortex-verify', () => {
    const v = load()
    expect(v.fmtUs(1_796_115_600_123_456)).toBe('2026-12-01T09:00:00.123456Z')
  })
})

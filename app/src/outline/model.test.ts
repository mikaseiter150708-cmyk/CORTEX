// Spec 02 tests 16 and 17 on the app's side: typing never commits per key stroke; one commit after
// 2 s without a change; leaving an unchanged block commits nothing. (The sealing itself — exactly one
// ledger entry per commit, none for unchanged words — is crates/cortex-core/tests/superset.rs.)
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Block } from '../superset/api'
import { closeRef, dotOf, makeWriter, openRef, readable, refsIn, sealLine, visibleBlocks } from './model'

const blk = (id: string, depth: number, extra: Partial<Block> = {}): Block => ({
  id,
  parent_id: null,
  sort: 0,
  depth,
  text: '',
  record_id: null,
  seq: null,
  version: 0,
  verified: false,
  collapsed: false,
  has_children: false,
  referenced_by: 0,
  edited_at: null,
  ...extra,
})

describe('the writer', () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  it('test 16: 200 characters typed without a pause commit exactly once, 2 s after the last key', async () => {
    const commits: string[] = []
    const w = makeWriter(
      (_, t) => {
        commits.push(t)
        return Promise.resolve()
      },
      () => '',
    )
    let text = ''
    for (let i = 0; i < 200; i++) {
      text += String.fromCharCode(97 + (i % 26))
      w.type('blk_aaaaaaaaaa', text)
      await vi.advanceTimersByTimeAsync(120) // a fast typist: never 2 s still
    }
    expect(commits).toEqual([])
    await vi.advanceTimersByTimeAsync(1999 - 120)
    expect(commits).toEqual([])
    await vi.advanceTimersByTimeAsync(200)
    expect(commits).toEqual([text])
    expect(text.length).toBe(200)
    await vi.advanceTimersByTimeAsync(10_000)
    expect(commits.length).toBe(1)
  })

  it('test 17: leaving an unchanged block commits nothing; a changed one at once', async () => {
    const commits: string[] = []
    const w = makeWriter(
      (_, t) => {
        commits.push(t)
        return Promise.resolve()
      },
      () => 'same words',
    )
    w.type('blk_aaaaaaaaaa', 'same words ')
    await w.leave('blk_aaaaaaaaaa')
    expect(commits).toEqual([])
    w.type('blk_aaaaaaaaaa', 'other words')
    expect(w.dirty('blk_aaaaaaaaaa')).toBe(true)
    await w.leave('blk_aaaaaaaaaa')
    expect(commits).toEqual(['other words'])
    await vi.advanceTimersByTimeAsync(5000)
    expect(commits.length).toBe(1)
  })

  it('closing the note commits what is still open', async () => {
    const commits: [string, string][] = []
    const w = makeWriter(
      (id, t) => {
        commits.push([id, t])
        return Promise.resolve()
      },
      () => '',
    )
    w.type('blk_a', 'one')
    w.type('blk_b', 'two')
    await w.flush()
    expect(commits).toEqual([
      ['blk_a', 'one'],
      ['blk_b', 'two'],
    ])
  })
})

describe('outline rules', () => {
  it('a folded block hides its children only', () => {
    const v = visibleBlocks([
      blk('a', 0, { collapsed: true, has_children: true }),
      blk('b', 1),
      blk('c', 2),
      blk('d', 0),
      blk('e', 1),
    ])
    expect(v.map((b) => b.id)).toEqual(['a', 'd', 'e'])
  })

  it('the dot says sealed, open or referenced (02 §5.4)', () => {
    expect(dotOf(blk('a', 0), false)).toBe('open')
    expect(dotOf(blk('a', 0, { record_id: 'rec_1' }), false)).toBe('sealed')
    expect(dotOf(blk('a', 0, { record_id: 'rec_1' }), true)).toBe('open')
    expect(dotOf(blk('a', 0, { record_id: 'rec_1', referenced_by: 2 }), false)).toBe('referenced')
  })

  it('references and embeds are read and written', () => {
    expect(refsIn('see ((blk_aaaaaaaaaa)) and !((blk_bbbbbbbbbb)) ((blk_aaaaaaaaaa))')).toEqual([
      { id: 'blk_aaaaaaaaaa', embed: false },
      { id: 'blk_bbbbbbbbbb', embed: true },
    ])
    expect(openRef('x !((pla', 8)).toEqual({ start: 2, typed: 'pla', embed: true })
    expect(openRef('x ((done)) y', 12)).toBeNull()
    expect(closeRef('x ((pla', 7, 'blk_aaaaaaaaaa')).toEqual({ text: 'x ((blk_aaaaaaaaaa))', caret: 20 })
  })
})

describe('a block reads without raw ids (critic 8A C14)', () => {
  it('shows the words of a referenced block and drops an embed from the line', () => {
    const w = (id: string): string | null | undefined =>
      id === 'blk_bftcdh16j8' ? 'Write the getting-started guide' : id === 'blk_gone000000' ? null : undefined
    expect(readable('Docs follow the plan in ((blk_bftcdh16j8))', w)).toBe(
      'Docs follow the plan in “Write the getting-started guide”',
    )
    expect(readable('Before tagging: !((blk_ms68dkn9zh))', w)).toBe('Before tagging:')
    expect(readable('See ((blk_gone000000)).', w)).toBe('See (block not found).')
  })
})

describe('the 2-s seal, visible (critic 8A C15)', () => {
  it('says the words wait while they change, then the entry and the new version', () => {
    expect(sealLine(true, undefined)).toBe('Not sealed yet · seals 2 s after you stop')
    expect(sealLine(true, { version: 3, seq: 9 })).toBe('Not sealed yet · seals 2 s after you stop')
    expect(sealLine(false, undefined)).toBeNull()
    expect(sealLine(false, { version: 1, seq: 1204 })).toBe('Sealed · entry #1,204')
    expect(sealLine(false, { version: 2, seq: 1210 })).toBe('Sealed · entry #1,210 · version 2 (was 1)')
  })
})

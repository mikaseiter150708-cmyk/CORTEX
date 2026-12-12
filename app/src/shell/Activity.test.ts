import { describe, expect, it } from 'vitest'
import { activityRows, jobLine, kindLabel, statusWord, type ActivityJob } from './Activity'
import { downloadText, Builtin } from '../settings/builtin'

const NOW = 1_796_288_400_000
const job = (over: Partial<ActivityJob>): ActivityJob => ({
  id: 'job_1',
  type: 'model_download',
  payload: { model: 'qwen3.5-4b' },
  status: 'running',
  progress: 0.42,
  progress_detail: { done: 1_151_193_913, total: 2_740_937_888, bytes_per_s: 18_000_000, eta_s: 88 },
  error: null,
  created_at: NOW - 60_000,
  ...over,
})

describe('Activity, the job monitor (08 §5.37, spec 22 §1)', () => {
  it('shows the model download with the same sentence as Settings → Models', () => {
    const j = job({})
    const b = { download: { job: j.id, status: j.status, progress: j.progress, detail: j.progress_detail } }
    expect(jobLine(j)).toBe(downloadText(b as unknown as Builtin))
    expect(jobLine(j)).toBe('1.2 GB of 2.7 GB · 18 MB/s · 88 s left')
    expect(kindLabel(j.type)).toBe('Model download')
  })
  it('says paused, done and failed in words', () => {
    expect(jobLine(job({ status: 'paused' }))).toContain('paused')
    expect(statusWord('paused')).toBe('paused')
    expect(jobLine(job({ status: 'done', progress: 1 }))).toBe('2.7 GB · checked')
    expect(jobLine(job({ status: 'failed', error: 'The file did not match its checksum.' }))).toBe(
      'The file did not match its checksum.',
    )
  })
  it('lists unfinished work first, finished work of the last day after it, never internal ticks', () => {
    const rows = activityRows(
      [
        job({ id: 'a', status: 'done', created_at: NOW - 3_600_000 }),
        job({ id: 'b', status: 'running' }),
        job({ id: 'c', status: 'done', created_at: NOW - 3 * 86_400_000 }),
        job({ id: 'd', type: 'pulse_minutely', status: 'queued' }),
      ],
      NOW,
    )
    expect(rows.map((r) => r.id)).toEqual(['b', 'a'])
  })
  it('never shows an internal job name', () => {
    expect(kindLabel('some_new_step')).toBe('Background work')
  })
})

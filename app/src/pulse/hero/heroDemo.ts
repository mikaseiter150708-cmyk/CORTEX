// Seeded demo numbers for the hero scenes' films and stills (`#herodemo`): an invented busy afternoon,
// so every scene shows its data binding. The scene says "Demo numbers" while they show; the app itself
// always reads `GET /api/p6b/pulse/hero`.
import type { Hero } from './scenes'

const DAYS = 90
const SPACES = ['Atlas', 'Harbor', 'Kiln', 'Orbit', 'Pebble', 'Tidepool']
const day = (i: number): string => {
  const d = new Date(Date.UTC(2026, 8, 12 + i))
  return d.toISOString().slice(0, 10)
}
const wave = (d: number, r: number): number =>
  Math.max(0, Math.round(14 * Math.exp(-(((d - 18 - r * 11) % 60) ** 2) / 90) + 6 * Math.sin(d / 5 + r) + 5))

export const HERO_DEMO: Hero = {
  core: { tokens_per_min: 6_400, sessions_live: 3, recalls_last_min: 4 },
  flow: { ingest_per_min: 9, growth_7d: 1_840, growth_prev_7d: 1_210 },
  beams: [
    { agent: 'claude_code', label: 'Claude Code', tokens_5m: 48_200 },
    { agent: 'codex_cli', label: 'Codex CLI', tokens_5m: 21_900 },
    { agent: 'gemini_cli', label: 'Gemini CLI', tokens_5m: 9_400 },
    { agent: 'cursor', label: 'Cursor', tokens_5m: 30_100 },
    { agent: 'windsurf', label: 'Windsurf', tokens_5m: 4_300 },
  ],
  terrain: {
    days: Array.from({ length: DAYS }, (_, i) => day(i)),
    spaces: SPACES,
    cells: SPACES.flatMap((_, r) => Array.from({ length: DAYS }, (_, d) => wave(d, r))),
    peaks: [
      { day: day(18), total: 25, label: 'Atlas' },
      { day: day(40), total: 22, label: 'Kiln' },
      { day: day(62), total: 24, label: 'Pebble' },
    ],
  },
  events: [{ kind: 'lesson', at: 0, line: 'NEW LESSON · Ask before a schema change' }],
  cursor: 1,
  auto_seconds: 45,
}

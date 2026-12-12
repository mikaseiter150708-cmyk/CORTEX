import { defineConfig } from 'vitest/config'

export default defineConfig({
  // binary fixtures (the canvas snapshot of answers/fixture, the proof packages of alive/fixtures) are
  // imported as data URLs
  assetsInclude: ['**/*.bin', '**/*.zip'],
  test: { environment: 'jsdom', include: ['src/**/*.test.ts', 'src/**/*.test.tsx'] },
})

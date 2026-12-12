// Tests of the Promo Studio (run from the repository root):
//   app/node_modules/.bin/vitest run --config promo/vitest.config.mjs
// A plain object: vitest's own config helper lives in app/node_modules, not here.
export default {
  root: import.meta.dirname,
  test: { include: ['test/**/*.test.mjs'], environment: 'node', testTimeout: 120_000 },
}

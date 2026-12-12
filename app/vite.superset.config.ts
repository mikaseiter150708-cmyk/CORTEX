// Development only (scripts/superset_demo.mjs): the app's dev server on another port for headless
// screenshots and films, so the owner's own dev server (5178) is never touched. The proxy drops the
// browser's Origin header: the service lets a development page in only from 5178.
import react from '@vitejs/plugin-react'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { defineConfig } from 'vite'

const root = resolve(import.meta.dirname)
const home = resolve(root, '..', process.env.CORTEX_SUPERSET_HOME ?? '.dev-home')
const port = readFileSync(resolve(home, 'api.port'), 'utf8').trim()
const token = readFileSync(resolve(home, 'api.token'), 'utf8').trim()

const proxy = {
  '/api': {
    target: `http://127.0.0.1:${port}`,
    changeOrigin: true,
    headers: { 'x-cortex-token': token },
    configure: (p) => {
      p.on('proxyReq', (req) => {
        req.removeHeader('origin')
      })
    },
  },
}

export default defineConfig({
  root,
  // `vite build --config …` then `vite preview --config …`: the frame-time measurement on the
  // production build (scripts/superset_demo.mjs perf)
  build: { target: 'safari16', outDir: resolve(root, '..', 'target', 'superset-ui') },
  preview: { port: Number(process.env.CORTEX_UI_PORT ?? 5196), strictPort: true, proxy },
  plugins: [react()],
  clearScreen: false,
  server: {
    port: Number(process.env.CORTEX_UI_PORT ?? 5195),
    strictPort: true,
    fs: { allow: [resolve(root, '..')] },
    proxy,
  },
})

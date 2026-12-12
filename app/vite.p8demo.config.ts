import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

// Development only, for scripts/p8_reader_demo.mjs: like vite.config.ts, but the /api proxy reaches a
// service on an invented record named by CORTEX_DEMO_HOME (a debug service with `dev-identity`, started
// with CORTEX_DEV=1 under target/, writes its port and token there) and the server listens on
// CORTEX_DEMO_UI_PORT (default 5231).
function demoApi(): Record<string, object> {
  const home = process.env['CORTEX_DEMO_HOME']
  if (home === undefined) return {}
  try {
    const port = readFileSync(resolve(home, 'api.port'), 'utf8').trim()
    const token = readFileSync(resolve(home, 'api.token'), 'utf8').trim()
    return {
      '/api': {
        target: `http://127.0.0.1:${port}`,
        changeOrigin: true,
        headers: { 'x-cortex-token': token },
        // the service allows the page's origin only for the main dev server's port; this proxy is the
        // page's own server, so the request goes on without an Origin (as from the CLI)
        configure: (proxy) => {
          proxy.on('proxyReq', (req) => {
            req.removeHeader('origin')
          })
        },
      },
    }
  } catch {
    return {}
  }
}

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: Number(process.env['CORTEX_DEMO_UI_PORT'] ?? '5231'),
    strictPort: true,
    proxy: demoApi(),
    fs: { allow: [resolve(__dirname, '..')] },
  },
})

import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

// Development only: proxy /api to the dev service (.dev-home) and add its token, so the browser
// never holds it. The Tauri window gets url and token from Rust instead (src/lib/api.ts). Since spec
// 23 the token is not on the disk; only a debug service built with `--features dev-identity` and
// started with CORTEX_DEV=1 on .dev-home still writes .dev-home/api.token for this proxy.
function devApi(): Record<string, object> {
  try {
    // CORTEX_DEV_HOME: another invented record (a worktree's own service), default .dev-home
    const home = process.env['CORTEX_DEV_HOME'] ?? resolve(__dirname, '../.dev-home')
    const port = readFileSync(resolve(home, 'api.port'), 'utf8').trim()
    const token = readFileSync(resolve(home, 'api.token'), 'utf8').trim()
    return {
      '/api': {
        target: `http://127.0.0.1:${port}`,
        changeOrigin: true,
        // the service allows the development origin http://localhost:5178 only; a second dev server
        // on another port (a worktree's, a test run's) is the same proxy holding the same token
        headers: { 'x-cortex-token': token, origin: 'http://localhost:5178' },
      },
    }
  } catch {
    return {}
  }
}

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  // assets/anatomy (spec 16) lives beside the app code with its own licence
  server: { port: 5178, strictPort: true, proxy: devApi(), fs: { allow: [resolve(__dirname, '..')] } },
  build: { target: 'safari16', outDir: 'dist' },
})

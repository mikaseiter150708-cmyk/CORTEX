// Vite for the screenshot scripts (scripts/p4_shots.mjs): the app of vite.config.ts on another port
// (CORTEX_SHOTS_PORT, default 5241), so a run never takes the owner's dev server on 5178. The proxy
// drops the page's Origin header: the development service accepts only the 5178 origin, and a request
// without one is checked by its token alone (the token the proxy adds, never the browser).
import { defineConfig, mergeConfig, type ProxyOptions } from 'vite'
import base from './vite.config'

const port = Number(process.env['CORTEX_SHOTS_PORT'] ?? '5241')
const proxy = (base.server?.proxy ?? {}) as Record<string, ProxyOptions>
const api = proxy['/api']

export default mergeConfig(
  base,
  defineConfig({
    server: {
      port,
      strictPort: true,
      proxy:
        api === undefined
          ? {}
          : {
              '/api': {
                ...api,
                configure: (p) => {
                  p.on('proxyReq', (req) => {
                    req.removeHeader('origin')
                  })
                },
              },
            },
    },
  }),
)

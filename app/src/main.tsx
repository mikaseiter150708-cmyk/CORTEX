// Entry point: local fonts (no CDN, 08 §2.4), tokens, base rules, the window.
import '@fontsource/inter/400.css'
import '@fontsource/inter/500.css'
import '@fontsource/inter/600.css'
// 700 only for the wordmark's "cor" (21 §4, as the website); the browser loads it when it is drawn
import '@fontsource/inter/700.css'
import '@fontsource/jetbrains-mono/400.css'
import '@fontsource/jetbrains-mono/500.css'
import './design/tokens.css'
import './design/base.css'
import './design/themes.css'
import './design/palettes-ink.css'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { App } from './App'
import { EngineLab } from './canvas/EngineLab'
import { Launcher } from './launcher/Launcher'
import { GpuLab } from './canvas/GpuLab'
import { shellMark } from './lib/shellBridge'
import { applyStoredAppearance } from './design/appearance'
// the shot tooling's settle() reads how many texts still scramble (critic 8A X1)
import './lib/settle'

const hash = new URLSearchParams(window.location.hash.slice(1))
shellMark('page_script') // a measurement's first sign of the page: its code is loaded and runs
// the theme stands before the first frame, the sign-in window included (design/appearance.ts)
applyStoredAppearance()

const root = document.getElementById('root')
if (root !== null) {
  createRoot(root).render(
    <StrictMode>
      {/* the launcher window (`#launcher`, 02 §9); engine labs for development and acceptance runs
          (`#engine`, `#gpulab`, `#simtest`) */}
      {hash.has('launcher') ? (
        <Launcher />
      ) : hash.has('engine') ? (
        <EngineLab />
      ) : hash.has('gpulab') || hash.has('simtest') ? (
        <GpuLab />
      ) : (
        <App />
      )}
    </StrictMode>,
  )
}

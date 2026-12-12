// What the native side of the app tells the page and what the page tells it back (spec 20 §3.1).
// In a browser (development) none of this exists: every call here is then a no-op.

declare global {
  interface Window {
    /** which window of this start of the app this is; a reopen shows the saved picture, no boot */
    __CORTEX_WINDOW__?: { opened: number; reopen: boolean; test: boolean }
    __TAURI_INTERNALS__?: {
      invoke: (cmd: string, args?: unknown, options?: { headers: Record<string, string> }) => Promise<unknown>
    }
    /** called by the app when the window closes: save, then say so */
    __cortexFlush?: () => void
    /** a reopened window asks for its saved state and picture before the page's code has even loaded
     *  (the app's start script sends both requests); each answer is taken once */
    __CORTEX_EARLY__?: { view?: Promise<unknown>; layout?: Promise<ArrayBuffer | null> }
  }
}

/** True in a window the person opened again after closing it (not the first window of a start). */
export function isReopen(): boolean {
  return window.__CORTEX_WINDOW__?.reopen === true
}

/** True while a measurement listens to the marks (`CORTEX_APP_TEST=marks=…`). */
export function isMeasured(): boolean {
  return window.__CORTEX_WINDOW__?.test === true
}

function invoke(cmd: string, args?: unknown, headers?: Record<string, string>): Promise<unknown> {
  const t = window.__TAURI_INTERNALS__
  if (t === undefined) return Promise.resolve(undefined)
  try {
    return t.invoke(cmd, args, headers === undefined ? undefined : { headers }).catch(() => undefined)
  } catch {
    return Promise.resolve(undefined)
  }
}

/** An instant of the page's life for a measurement; `at` is the page's own clock (ms since it started). */
export function shellMark(name: string, info: Record<string, unknown> = {}): void {
  if (!isMeasured()) return
  void invoke('window_mark', { name, info: { ...info, at: performance.now() } })
}

/** The page has saved what the next window needs: the app may destroy this one. */
export function shellFlushed(): void {
  void invoke('window_flushed')
}

/** A picture of the canvas for a measurement (`<marks>.<name>.png`). */
export async function shellShot(name: string, png: Blob): Promise<void> {
  if (!isMeasured()) return
  await invoke('test_shot', new Uint8Array(await png.arrayBuffer()), { 'x-shot': name })
}

/** Open the log folder in the Finder (the crash notice, 07 §8.10). */
export function openLogFolder(): void {
  void invoke('open_log_folder')
}

/** Set-Up "The cortex command" (07 §1.1): the shell links `/usr/local/bin/cortex` after macOS asked
 *  for the administrator password. The path, or null (no shell, cancelled, a development record):
 *  then the service links `~/.local/bin/cortex` instead. */
export async function linkCommandInShell(): Promise<string | null> {
  const r = (await invoke('setup_link_command')) as { ok?: boolean; path?: string } | undefined
  return r?.ok === true && typeof r.path === 'string' ? r.path : null
}

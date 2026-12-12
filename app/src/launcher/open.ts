// The main window's side of the launcher (02 §9): a chosen line or `⌘Enter` arrives as the event
// `cortex:open` with `{kind, id}` (the shell sends it after showing the window).
import { useAi } from '../ai/store'
import { useWrite } from '../alive/store'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'

export type OpenTarget = { kind: string; id: string }

/** Show what the launcher chose. */
export function openFromLauncher(t: OpenTarget): void {
  const nav = useNav.getState()
  switch (t.kind) {
    case 'record':
      nav.setPage('brain')
      void useStore.getState().select(t.id)
      return
    case 'ask':
      void useAi.getState().send(t.id)
      return
    case 'note':
      nav.setPage('write')
      void useWrite.getState().open(t.id)
      return
    case 'entity':
    case 'folder':
      nav.setNavTab('spaces')
      nav.setPage('navigator')
      return
    default:
      break
  }
  switch (t.id) {
    case 'open-today':
      nav.setReviewTab('today')
      nav.setPage('review')
      return
    case 'open-inbox':
      nav.setReviewTab('inbox')
      nav.setPage('review')
      return
    case 'open-ledger':
    case 'show-clock':
      nav.setFilesTab('ledger')
      nav.setPage('files')
      return
    case 'open-reader':
      nav.setFilesTab('reader')
      nav.setPage('files')
      return
    case 'open-plugins':
      window.location.hash = 'page=settings&part=plugins'
      nav.setPage('settings')
      return
    case 'new-note':
      nav.setPage('write')
      return
    default:
      nav.setPage('brain')
  }
}

/** Listen for the launcher's event; returns the clean-up. */
export function listenLauncher(): () => void {
  const on = (e: Event): void => {
    const d = (e as CustomEvent<unknown>).detail
    if (typeof d === 'object' && d !== null && 'kind' in d && 'id' in d) {
      if (typeof d.kind === 'string' && typeof d.id === 'string') openFromLauncher({ kind: d.kind, id: d.id })
    }
  }
  window.addEventListener('cortex:open', on)
  return () => {
    window.removeEventListener('cortex:open', on)
  }
}

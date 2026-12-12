// The window (spec/08 §4): native title bar, zones A–D. Data comes only from the REST API (07 §1.4).
// Before a successful sign-in (spec 21) the window holds the canvas and the sign-in only: no panel is
// mounted and nothing of the record is asked for (boot/flow.ts `recordOpen`). The canvas keeps its
// place in the tree from the film to the app, so the one graphics context lives through the start.
import { useEffect, useState, type ReactElement } from 'react'
import { useLab } from './agents/store'
import { onAiEvent } from './ai/events'
import { useAi } from './ai/store'
import { YourAI } from './ai/YourAI'
import ai from './ai/ai.module.css'
import { CrashNotice } from './crash/CrashNotice'
import { OnboardingScreen } from './onboarding/OnboardingScreen'
import { SetupScreen } from './setup/SetupScreen'
import { useMemoryInspector } from './you/store'
import { useStartFlow } from './boot/flow'
import { afterStart, onLockEvent, startPage, watchLock } from './boot/start'
import { StartLayer } from './boot/StartLayer'
import { QuickCapture } from './alive/QuickCapture'
import { listenLauncher } from './launcher/open'
import { CarrySheet } from './carry/CarrySheet'
import { ModelRuns } from './modelruns/ModelRuns'
import { CrtBoot } from './crt/CrtBoot'
import { startCrtBoot } from './crt/store'
import boot from './boot/login.module.css'
import { subscribe } from './lib/api'
import { pageTitle, useNav } from './lib/nav'
import { isLab, LAB_LABELS } from './canvas/lab/names'
import { useViz } from './canvas/vizStore'
import { useWrite } from './alive/store'
import { notePressure, watchPressure } from './lib/pressure'
import { addDropped } from './hub/store'
import { useLedger } from './ledger/store'
import { useStore } from './lib/store'
import { usePulse } from './pulse/store'
import { Canvas } from './shell/Canvas'
import { Inspector } from './shell/Inspector'
import { Sidebar } from './shell/Sidebar'
import { ViewDrawer } from './shell/ViewDrawer'
import s from './shell/shell.module.css'
import { RECORD_SWITCHED } from './lib/recordSwitch'

/** `#ask=` is sent once per page load (the effect runs again after a sign-in). */
let askedFromHash = false

export function App(): ReactElement {
  // the start is decided from the lock (GET /api/lock) before anything else is mounted
  const [decided, setDecided] = useState(false)
  useEffect(() => {
    void startPage().finally(() => {
      setDecided(true)
    })
    return watchLock()
  }, [])
  return decided ? <Window /> : <div className={s.window} />
}

function Window(): ReactElement {
  const app = useStartFlow((st) => st.stage === 'app')
  const refreshStatus = useStore((st) => st.refreshStatus)
  const search = useStore((st) => st.search)
  const noteNew = useStore((st) => st.noteNew)
  const entryOpen = useLedger((st) => st.selEntry !== null)
  const detailOpen = useStore((st) => st.selectedId !== null) || entryOpen
  const page = useNav((st) => st.page)
  const filesTab = useNav((st) => st.filesTab)
  const youTab = useNav((st) => st.youTab)
  const reviewTab = useNav((st) => st.reviewTab)
  const navTab = useNav((st) => st.navTab)
  const labTab = useLab((st) => st.tab)
  const form = useViz((st) => st.form)
  // zone D2 (08 §4.7): Your AI and the inspector exclude each other
  const aiOpen = useAi((st) => st.open)
  const selected = useStore((st) => st.selectedId)
  useEffect(() => {
    // a point or a citation opened in the inspector: D replaces D2
    if (selected !== null) useAi.getState().setOpen(false)
  }, [selected])
  // what the launcher (⌥Space, 02 §9) chose opens here, once the record is open
  useEffect(() => (app ? listenLauncher() : undefined), [app])
  // a file or folder dropped on the window (the shell sends `cortex:drop`) goes to the Bring-in hub
  useEffect(() => {
    if (!app) return undefined
    const dropped = (e: Event): void => {
      const paths = (e as CustomEvent<unknown>).detail
      if (Array.isArray(paths)) void addDropped(paths.filter((p): p is string => typeof p === 'string'))
    }
    window.addEventListener('cortex:drop', dropped)
    return () => {
      window.removeEventListener('cortex:drop', dropped)
    }
  }, [app])

  useEffect(() => {
    if (!app) return
    afterStart()
    // the CRT theme's retro start: a letter from the day's numbers (14 §4.2), once per window
    if (!new URLSearchParams(window.location.hash.slice(1)).has('demo')) startCrtBoot()
    // Deep link for tests and screenshots: #q=<search>&sel=<record id>
    const h = new URLSearchParams(window.location.hash.slice(1))
    const q = h.get('q')
    const sel = h.get('sel')
    if (q !== null) useStore.getState().setQuery(q)
    if (sel !== null) void useStore.getState().select(sel)
    // #page=ledger opens Files → Ledger; with &seq=<n> it jumps to that entry and opens it, with
    // &day=<yyyy-mm-dd> it shows that day block, &author= / &op= set the filters, &verify runs Verify ledger
    // #page=sources opens Files → Sources (the Bring-in hub)
    // #page=settings opens Settings → Advanced (memory, 20 §3.7)
    if (h.get('page') === 'settings') useNav.getState().setPage('settings')
    // #page=lessons opens You → Lessons, #page=inbox opens Review → Inbox (their own parameters are
    // read by the pages)
    if (h.get('page') === 'lessons') useNav.getState().setPage('you')
    if (h.get('page') === 'inbox') useNav.getState().setPage('review')
    // #page=spaces opens Navigator → Spaces, #page=directions opens Lab → Directions
    if (h.get('page') === 'spaces') {
      useNav.getState().setNavTab('spaces')
      useNav.getState().setPage('navigator')
    }
    // #page=collections (&type=book&view=board&q=…) and #page=canvases (&board=cnv_…): Navigator →
    // Collections / Canvases (02 §3–§4; their own parameters are read by the pages)
    if (h.get('page') === 'collections' || h.get('page') === 'canvases') {
      useNav.getState().setNavTab(h.get('page') === 'collections' ? 'collections' : 'canvases')
      useNav.getState().setPage('navigator')
    }
    if (h.get('page') === 'directions') useNav.getState().setPage('lab')
    // #page=notebooks opens Lab → Notebooks (its own parameters are read by the page)
    if (h.get('page') === 'notebooks') useNav.getState().setPage('notebooks')
    // phase 8: #page=studio, #page=research (Lab), #page=reader (Files → Reader), #page=daily
    // (Review → Daily Review); their own parameters are read by the pages
    if (h.get('page') === 'studio') useNav.getState().setPage('studio')
    if (h.get('page') === 'research') useNav.getState().setPage('research')
    if (h.get('page') === 'reader') {
      useNav.getState().setFilesTab('reader')
      useNav.getState().setPage('files')
    }
    if (h.get('page') === 'daily') {
      useNav.getState().setReviewTab('daily')
      useNav.getState().setPage('review')
    }
    // #page=council and #page=code open Lab → Council / Lab → Code (phase 6; &session=<conv_…> for Code)
    if (h.get('page') === 'council' || h.get('page') === 'code') {
      useLab.getState().setTab(h.get('page') === 'council' ? 'Council' : 'Code')
      useNav.getState().setPage('lab')
    }
    // #page=you&tab=lessons|memory|recall_log, #page=learn, #page=setup, #page=onboarding (phase 4 pages); #ai opens Your AI and
    // #ask=<sentence> sends it (screenshots, tests)
    if (h.get('page') === 'you') {
      const tab = h.get('tab')
      useNav
        .getState()
        .setYouTab(tab === 'memory' || tab === 'recall_log' || tab === 'looking_back' ? tab : 'lessons')
      useNav.getState().setPage('you')
      const entity = h.get('entity')
      if (entity !== null) void useMemoryInspector.getState().choose(entity)
    }
    if (h.get('page') === 'learn') useNav.getState().setPage('learn')
    // phase 6: #page=today (Review → Today), #page=write (the editor), #page=you&tab=looking_back
    if (h.get('page') === 'today') {
      useNav.getState().setReviewTab('today')
      useNav.getState().setPage('review')
    }
    // #page=day (&day=YYYY-MM-DD&turn=yaw,pitch): Review → Day, the time line of one day (17 A)
    if (h.get('page') === 'day') {
      useNav.getState().setReviewTab('day')
      useNav.getState().setPage('review')
    }
    if (h.get('page') === 'write') {
      // &note=<note_…> opens that note in the editor (screenshots, films)
      const note = h.get('note')
      if (note !== null) void useWrite.getState().open(note)
      useNav.getState().setPage('write')
    }
    if (h.get('page') === 'setup') useNav.getState().setPage('setup')
    if (h.get('page') === 'onboarding') useNav.getState().setPage('onboarding')
    if (h.has('ai') || h.has('ask')) useAi.getState().setOpen(true)
    const sentence = h.get('ask')
    if (sentence !== null && !askedFromHash) {
      askedFromHash = true
      window.setTimeout(() => void useAi.getState().send(sentence), 1500)
    }
    // #page=pulse opens Pulse (12), with &wall as the wall
    if (h.get('page') === 'pulse') {
      useNav.getState().setPage('pulse')
      if (h.has('wall')) usePulse.getState().setWall(true)
    }
    // #page=numbers opens the table builder (its own parameters are read by the page)
    if (h.get('page') === 'numbers') useNav.getState().setPage('numbers')
    if (h.get('page') === 'sources') {
      useNav.getState().setFilesTab('sources')
      useNav.getState().setPage('files')
    }
    if (h.get('page') === 'ledger') {
      useNav.getState().setPage('files')
      const ledger = useLedger.getState()
      const author = h.get('author')
      const op = h.get('op')
      if (author !== null || op !== null) ledger.setFilter({ author: author ?? 'all', op: op ?? 'all' })
      const seq = Number(h.get('seq') ?? '')
      const dayIso = h.get('day')
      if (h.has('verify')) ledger.setVerifyOpen(true)
      void ledger.reload().then(async () => {
        if (Number.isInteger(seq) && seq > 0) await useLedger.getState().jumpTo(seq)
        else if (dayIso !== null) {
          const i = useLedger.getState().data?.days.findIndex((d) => d.day === dayIso) ?? -1
          if (i >= 0) useLedger.getState().showDay(i)
        }
      })
      if (Number.isInteger(seq) && seq > 0) useLedger.setState({ openSeq: seq })
    }
  }, [app])

  useEffect(() => {
    // no status (it counts the record), no polling and no live stream before the sign-in
    if (!app) return undefined
    void refreshStatus()
    // `#static` (screenshots, tests): no polling and no live stream, so a page can settle.
    if (new URLSearchParams(window.location.hash.slice(1)).has('static')) return undefined
    const t = window.setInterval(() => void refreshStatus(), 5000)
    const stopPressure = watchPressure()
    const stop = subscribe((kind, data) => {
      if (kind === 'memory.pressure') {
        // 20 §3.6: the service is under memory pressure (or no longer); lib/pressure tells who listens
        notePressure(data)
      } else if (onAiEvent(kind, data)) {
        // recall and lessons: the canvas shows the AI's moments (ai/events.ts)
      } else if (kind === 'lock.state') {
        // the record locked while the window is open: back to the sign-in (21 §1)
        onLockEvent(data)
      } else if (kind === 'records.added') {
        const ids = (data as { ids?: unknown[]; count?: number } | null)?.ids
        noteNew(Array.isArray(ids) ? ids.length : 1)
        void refreshStatus()
        if (useStore.getState().query === '') void search('')
      } else {
        void refreshStatus()
      }
    })
    // the tutorial's demo record came in or went (08 §5.17): counts and results anew
    const onSwitch = (): void => {
      void refreshStatus()
      void search('')
    }
    window.addEventListener(RECORD_SWITCHED, onSwitch)
    return () => {
      window.removeEventListener(RECORD_SWITCHED, onSwitch)
      window.clearInterval(t)
      stopPressure()
      stop()
    }
  }, [app, refreshStatus, search, noteNew])

  return (
    <div className={s.window} data-start={app ? undefined : ''}>
      <header className={s.titlebar} data-tauri-drag-region data-boot-scramble="300">
        {app
          ? pageTitle(
              page,
              filesTab,
              youTab,
              reviewTab,
              navTab,
              isLab(form) ? LAB_LABELS[form] : null,
              labTab,
            )
          : null}
      </header>
      <div
        className={`${s.zones} ${app && (detailOpen || aiOpen) ? s.detailOpen : ''} ${app && aiOpen ? ai.zonesAi : ''} ${app ? '' : boot.startZones}`}
      >
        {app ? <Sidebar /> : null}
        <Canvas />
        {app ? aiOpen ? <YourAI /> : <Inspector /> : null}
        {app ? <ViewDrawer /> : null}
      </div>
      {app && page === 'setup' ? <SetupScreen /> : null}
      {app && page === 'onboarding' ? <OnboardingScreen /> : null}
      {app ? <CrashNotice /> : null}
      {app ? null : <StartLayer />}
      <QuickCapture />
      {app ? <CarrySheet /> : null}
      {app ? <CrtBoot /> : null}
      {/* a model call that runs: its stage, time and Cancel (critic 8A G15) */}
      {app ? <ModelRuns /> : null}
    </div>
  )
}

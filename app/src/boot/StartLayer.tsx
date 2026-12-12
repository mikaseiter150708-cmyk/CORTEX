// What the page shows over the canvas while the start runs (spec 21 §1–§2): the sign-in window from the
// film's act C to the welcome, and — only when no film drives the start (`filmDriven` false, e.g. a
// build without `startfilm.ts`) — the plain hand-overs of 21 §7 Off: the window at once, "Welcome,
// {name}" standing for 800 ms, then the app.
import { useEffect, type ReactElement } from 'react'
import { useStartFlow } from './flow'
import { LoginPanel } from './LoginPanel'
import { useLock } from './lockStore'
import { displayName } from './model'
import s from './login.module.css'

/** How long "Welcome, {name}" stands when no film writes it (21 §7 Off). */
export const STATIC_WELCOME_MS = 800

export function StartLayer(): ReactElement | null {
  const stage = useStartFlow((st) => st.stage)
  const withWindow = useStartFlow((st) => st.withWindow)
  const filmDriven = useStartFlow((st) => st.filmDriven)
  const name = useStartFlow((st) => st.displayName)

  // no film: the window stands at once
  useEffect(() => {
    if (stage === 'film' && !filmDriven) useStartFlow.getState().setStage('signin')
  }, [stage, filmDriven])

  // the sign-in is switched off (21 §5): the start goes on to the welcome without a window
  useEffect(() => {
    if (stage === 'signin' && !withWindow)
      useStartFlow.getState().signedIn(displayName(useLock.getState().lock))
  }, [stage, withWindow])

  // no film: the welcome stands, then the app
  useEffect(() => {
    if (stage !== 'welcome' || filmDriven) return undefined
    const t = window.setTimeout(() => {
      useStartFlow.getState().setStage('app')
    }, STATIC_WELCOME_MS)
    return () => {
      window.clearTimeout(t)
    }
  }, [stage, filmDriven])

  if (stage === 'app') return null
  return (
    <>
      {withWindow ? <LoginPanel /> : null}
      {stage === 'welcome' && !filmDriven && name !== null ? (
        <p className={s.welcome} role="status">
          Welcome, {name}
        </p>
      ) : null}
    </>
  )
}

// A plugin's own view (02 §10.4 rule 4): its HTML in a frame with `sandbox="allow-scripts"` and no
// `allow-same-origin` (an opaque origin: no cookies, no storage, no access to this page) and a CSP
// without any network. Data reaches it only by `postMessage` from the host.
import { type ReactElement } from 'react'
import { VIEW_CSP, viewDocument } from './model'
import s from './plugins.module.css'

export function PluginView({ title, html }: { title: string; html: string }): ReactElement {
  return (
    <iframe
      className={s.view}
      title={title}
      sandbox="allow-scripts"
      referrerPolicy="no-referrer"
      // the attribute form of the policy where the engine knows it; the meta tag inside holds it too
      {...{ csp: VIEW_CSP }}
      srcDoc={viewDocument(html)}
    />
  )
}

// The service worker: pairing, "Save this page" and the chat turns the content script sees. It keeps
// the port and the extension's own token in chrome.storage.local and talks only to 127.0.0.1.
import { DEFAULT_PORT, post, said } from './lib/local.js'

async function link() {
  const v = await chrome.storage.local.get(['port', 'token'])
  return { port: v.port ?? DEFAULT_PORT, token: v.token ?? null }
}

/** The page as the person sees it: its address and its HTML, read in the tab. */
async function pageOf(tabId) {
  const [res] = await chrome.scripting.executeScript({
    target: { tabId },
    func: () => ({ url: location.href, html: document.documentElement.outerHTML, title: document.title }),
  })
  return res && res.result
}

async function handle(msg) {
  if (msg.type === 'pair') {
    const port = Number(msg.port) || DEFAULT_PORT
    const r = await post(port, '/api/ext/pair', { code: String(msg.code ?? '').trim() })
    if (r.status === 200 && r.body && r.body.token) {
      await chrome.storage.local.set({ port, token: r.body.token })
      return { ok: true, text: 'Paired with CORTEX' }
    }
    return { ok: false, text: r.status === 400 ? 'The code is wrong or too old' : said(r.status, r.body) }
  }
  if (msg.type === 'status') {
    const l = await link()
    return { ok: true, paired: l.token !== null, port: l.port }
  }
  if (msg.type === 'unpair') {
    await chrome.storage.local.remove(['token'])
    return { ok: true, text: 'Unpaired' }
  }
  const l = await link()
  if (l.token === null) return { ok: false, text: 'Pair with CORTEX first' }
  if (msg.type === 'save') {
    const page = await pageOf(msg.tabId)
    if (!page || !/^https?:/.test(page.url)) return { ok: false, text: 'Only web pages can be saved' }
    const r = await post(l.port, '/api/ext/save', { url: page.url, html: page.html }, l.token)
    // the popup names the page it kept (critic 7A finding 9)
    const text = said(r.status, r.body)
    const title = (page.title || '').trim().slice(0, 60)
    return {
      ok: r.status === 200,
      text: r.status === 200 && title !== '' ? `${text}: “${title}”` : text,
      item: r.body && r.body.item,
    }
  }
  if (msg.type === 'turns') {
    const r = await post(l.port, '/api/ext/ingest', msg.payload, l.token)
    return { ok: r.status === 200, status: r.status, text: said(r.status, r.body) }
  }
  return { ok: false, text: 'unknown message' }
}

/** Pairing and saving come only from the extension's own popup; a web page's content script may
 *  only hand in chat turns. */
function allowed(msg, sender) {
  if (sender.id !== chrome.runtime.id) return false
  const own = typeof sender.url === 'string' && sender.url.startsWith(`chrome-extension://${chrome.runtime.id}/`)
  return msg.type === 'turns' ? !own : own
}

chrome.runtime.onMessage.addListener((msg, sender, reply) => {
  if (!msg || !allowed(msg, sender)) {
    reply({ ok: false, text: 'not allowed' })
    return false
  }
  handle(msg).then(reply, (e) => reply({ ok: false, text: String(e && e.message ? e.message : e) }))
  return true
})

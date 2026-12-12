// On claude.ai (and, after "Allow on this site", chatgpt.com and gemini.google.com): watch the chat
// with a MutationObserver, never the network, no cookies (04 §15.30). Finished turns go to the
// service worker, which hands them to CORTEX on this Mac. While Record Live is off nothing is kept
// and nothing is buffered: pause is pause.
;(async () => {
  const cap = await import(chrome.runtime.getURL('lib/capture.js'))
  const site = location.hostname
  let pack
  try {
    pack = await (await fetch(chrome.runtime.getURL(`selectors/${site}.json`))).json()
  } catch {
    return
  }
  const tracker = new cap.Tracker()
  const tick = async () => {
    const id = cap.conversationId(location.href, pack)
    if (id === null) return
    const turns = cap.readTurns(document, pack)
    const ready = tracker.due(turns, Date.now(), cap.streaming(document, pack))
    if (ready.length === 0) return
    const now = new Date().toISOString()
    const r = await chrome.runtime.sendMessage({
      type: 'turns',
      payload: {
        site,
        conversation_id: id,
        url: location.href,
        title: document.title,
        messages: ready.map((t) => ({ ...t, observed_at: now })),
      },
    })
    // 409: Record Live is off; the turns are not kept back for later either
    if (r && (r.ok || r.status === 409)) tracker.mark(ready)
  }
  let timer = null
  const later = () => {
    clearTimeout(timer)
    timer = setTimeout(() => void tick(), cap.STABLE_MS + 100)
  }
  new MutationObserver(later).observe(document.body, { subtree: true, childList: true, characterData: true })
  setInterval(() => void tick(), 5_000)
  later()
})()

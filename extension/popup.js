// The popup: pair once, then "Save this page" (04 §15.29: keep what you see, even behind a login).
// On chatgpt.com and gemini.google.com "Allow on this site" asks Chrome for the right to read the
// chat (optional host permission, 04 §15.30).
const $ = (id) => document.getElementById(id)
const send = (msg) => chrome.runtime.sendMessage(msg)
const OPTIONAL = { 'chatgpt.com': 'https://chatgpt.com/*', 'gemini.google.com': 'https://gemini.google.com/*' }

async function activeTab() {
  const [t] = await chrome.tabs.query({ active: true, currentWindow: true })
  return t
}

async function show() {
  const st = await send({ type: 'status' })
  $('pair').hidden = st.paired
  $('paired').hidden = !st.paired
  $('port').value = String(st.port)
  $('where').textContent = st.paired ? `127.0.0.1:${String(st.port)}` : 'not paired'
  const t = await activeTab()
  const host = t && t.url ? new URL(t.url).hostname : ''
  const want = OPTIONAL[host]
  if (want && st.paired) {
    const has = await chrome.permissions.contains({ origins: [want] })
    $('allow').hidden = has
  }
}

$('doPair').addEventListener('click', async () => {
  const r = await send({ type: 'pair', code: $('code').value, port: $('port').value })
  $('said').textContent = r.text
  await show()
})

$('save').addEventListener('click', async () => {
  const t = await activeTab()
  $('said').textContent = 'Saving…'
  const r = await send({ type: 'save', tabId: t.id })
  $('said').textContent = r.text
})

$('unpair').addEventListener('click', async () => {
  const r = await send({ type: 'unpair' })
  $('said').textContent = r.text
  await show()
})

$('allow').addEventListener('click', async () => {
  const t = await activeTab()
  const host = new URL(t.url).hostname
  const origin = OPTIONAL[host]
  if (!origin) return
  const ok = await chrome.permissions.request({ origins: [origin] })
  if (ok) {
    await chrome.scripting.registerContentScripts([
      { id: `chat-${host}`, matches: [origin], js: ['content.js'], runAt: 'document_idle' },
    ])
    $('said').textContent = 'Allowed. Reload the page to start.'
  }
  await show()
})

void show()

// The extension's only way to the network: the CORTEX service on this Mac (07 §7, 04 §15.30).
// Every request goes to http://127.0.0.1:<port>; nothing else is ever fetched.

export const DEFAULT_PORT = 7788

/** The address of a route of the local service; refuses anything that is not a port number. */
export function local(port, path) {
  const p = Number(port)
  if (!Number.isInteger(p) || p < 1024 || p > 65535) throw new Error('port must be 1024–65535')
  if (!path.startsWith('/api/ext/')) throw new Error('only the extension routes')
  return `http://127.0.0.1:${String(p)}${path}`
}

/** POST JSON to the local service; `{status, body}`. */
export async function post(port, path, body, token) {
  const headers = { 'content-type': 'application/json' }
  if (token) headers.authorization = `Bearer ${token}`
  const r = await fetch(local(port, path), {
    method: 'POST',
    headers,
    body: JSON.stringify(body),
    credentials: 'omit',
    cache: 'no-store',
  })
  let json = null
  try {
    json = await r.json()
  } catch {
    json = null
  }
  return { status: r.status, body: json }
}

/** The words the popup shows for an answer (04 §15.30: 401 → "Pair again", 409 → "Paused"). */
export function said(status, body) {
  if (status === 200 || status === 202) return 'Saved in CORTEX'
  if (status === 401) return 'Pair again'
  if (status === 409) return 'Paused: Record Live is off'
  if (status === 423) return 'CORTEX is locked'
  const m = body && body.error && body.error.message
  return m ? String(m) : `CORTEX did not answer (${String(status)})`
}

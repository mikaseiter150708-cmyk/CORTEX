// What the content script reads from a chat page (04 §15.30): the turns in order, by the site's
// versioned selector pack (selectors/<site>.json), and which of them are finished: a turn is
// finished when its text has not changed for 2 s and the page shows no streaming indicator. Pure
// functions over a DOM root, so they can be tested without Chrome.

export const STABLE_MS = 2000

/** The conversation id from the page's address, by the pack's pattern; null when not a chat. */
export function conversationId(url, pack) {
  const m = new RegExp(pack.id).exec(new URL(url).pathname)
  return m ? m[1] : null
}

/** The turns on the page: `{index, role, text}` in document order. */
export function readTurns(root, pack) {
  const out = []
  const nodes = root.querySelectorAll(pack.turns)
  let i = 0
  for (const n of nodes) {
    let role = null
    if (pack.role.attr) {
      const v = n.getAttribute(pack.role.attr)
      role = v === 'user' ? 'user' : v ? 'assistant' : null
    } else if (n.matches(pack.role.user)) role = 'user'
    else if (n.matches(pack.role.assistant)) role = 'assistant'
    const text = (n.innerText ?? n.textContent ?? '').replace(/\s+\n/g, '\n').trim()
    if (role && text !== '') out.push({ index: i++, role, text })
  }
  return out
}

/** Is the page still writing an answer? */
export function streaming(root, pack) {
  return pack.streaming ? root.querySelector(pack.streaming) !== null : false
}

/** Remembers when each turn's text last changed and what was sent, so a turn goes once per text. */
export class Tracker {
  constructor() {
    this.seen = new Map() // index → {text, since}
    this.sent = new Map() // index → text
  }

  /** The finished turns not sent yet (a regenerated answer with new text goes again). */
  due(turns, now, busy) {
    const ready = []
    for (const t of turns) {
      const s = this.seen.get(t.index)
      if (!s || s.text !== t.text) {
        this.seen.set(t.index, { text: t.text, since: now })
        continue
      }
      if (!busy && now - s.since >= STABLE_MS && this.sent.get(t.index) !== t.text) ready.push(t)
    }
    return ready
  }

  /** The service took them (or already had them). */
  mark(turns) {
    for (const t of turns) this.sent.set(t.index, t.text)
  }
}

// The phase-6 "alive" shots (rework L), read by `scripts/p6l_alive.mjs shots`. `ctx` carries ids the
// living demo state made (the witnessed mail entry). Each shot: a hash of the page, an optional script
// that acts on it (a click, a key), and how long the page needs to settle.
const key = (code, k, mods) =>
  `window.dispatchEvent(new KeyboardEvent('keydown', { code: '${code}', key: '${k}', bubbles: true, ${mods} }))`;
const scrollTo = (label) =>
  `document.querySelector('[aria-label="${label}"]')?.scrollIntoView({ block: 'start' }); true`;
// type into the editor's text field the way a person does (React sees the input event)
const typeInto = (sel, text) => `(async () => {
  // the note opens after the page: wait for its text field to hold the note
  let el = null
  for (let i = 0; i < 100; i++) {
    el = document.querySelector('${sel}')
    if (el && el.value !== '') break
    await new Promise((r) => setTimeout(r, 100))
  }
  if (!el) return false
  el.focus()
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
  set.call(el, ${JSON.stringify(text)})
  el.selectionStart = el.selectionEnd = ${text.length}
  el.dispatchEvent(new Event('input', { bubbles: true }))
  return true
})()`;

export default (ctx) => [
  {
    name: "today",
    hash: "page=today",
    delay: 2500,
    ready:
      'document.body.innerText.includes("strength 0") && document.body.innerText.includes("cortex — Today")',
  },
  {
    name: "today-lower",
    ready: 'document.body.innerText.includes("strength 0")',
    hash: "page=today",
    delay: 2500,
    act: `(() => { const b = document.querySelector('[data-page="today"] > div:last-child'); if (b) b.scrollTop = b.scrollHeight; return !!b })()`,
  },
  { name: "day", hash: `page=day&day=${ctx.day}`, delay: 2500 },
  {
    name: "day-turned",
    hash: `page=day&day=${ctx.day}&turn=-16,22`,
    delay: 2500,
  },
  {
    name: "sources-activity",
    ready:
      'document.body.innerText.includes("NOT BUILT YET") && document.body.innerText.includes("Import again") && !document.body.innerText.includes("Connecting to the CORTEX")',
    hash: "page=sources",
    delay: 3000,
    act: scrollTo("Activity"),
  },
  {
    name: "witnesses",
    hash: `sel=${ctx.witnessed}`,
    delay: 3500,
    until:
      'document.body.innerText.includes("Prove this entry") && !document.body.innerText.includes("are loading")',
    act: `document.querySelector('[aria-label="Witnesses"]')?.scrollIntoView({ block: 'center' }); true`,
  },
  {
    name: "write-link-popover",
    hash: `page=write&note=${ctx.note}`,
    delay: 2500,
    act: typeInto("textarea", ctx.noteBody + "\n\nSee also [[P"),
    after: 1500,
    until: "document.querySelector('[aria-label=\"Link a note\"]') !== null",
  },
  {
    name: "settings-memory",
    hash: "page=settings&part=memory",
    delay: 2500,
    until: 'document.body.innerText.toLowerCase().includes("evaluation")',
  },
  {
    name: "settings-proxy",
    hash: "page=settings&part=memory proxy",
    delay: 2500,
    until: 'document.body.innerText.includes("Notes app")',
  },
  {
    name: "settings-leave",
    hash: "page=settings&part=what can leave this mac",
    delay: 2500,
    until: 'document.body.innerText.toLowerCase().includes("chrome extension")',
  },
  {
    name: "looking-back",
    hash: "page=you&tab=looking_back",
    delay: 2000,
    until: 'document.body.innerText.includes("came back")',
  },
  {
    name: "quick-capture",
    ready: 'document.body.innerText.includes("strength 0")',
    hash: "page=today",
    delay: 2500,
    act: key("KeyK", "k", "metaKey: true, altKey: true"),
    after: 800,
    act2: `(async () => { for (let i = 0; i < 50 && !document.querySelector('[aria-label="Quick capture"] input'); i++) await new Promise((r) => setTimeout(r, 100)); const el = document.querySelector('[aria-label="Quick capture"] input, [aria-label="Quick capture"] textarea'); if (!el) return false; const proto = el.tagName === 'INPUT' ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype; Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, 'note Ask the printer for a matt sample'); el.dispatchEvent(new Event('input', { bubbles: true })); return true })()`,
    after2: 600,
  },
  {
    name: "pulse",
    hash: "page=pulse",
    delay: 4000,
    ready:
      'document.querySelector(\'[data-tile="TRANSFERS"]\') !== null && !document.body.innerText.includes("Loading Pulse")',
  },
  {
    name: "pulse-range-energy",
    hash: "page=pulse",
    delay: 4000,
    ready:
      'document.body.innerText.includes("factors not checked yet") && document.querySelector(\'[data-tile="TRANSFERS"]\') !== null',
    // the lower part of Pulse at full size: the RANGE, BRIDGES, TRANSFERS tiles and the energy tiles
    clip: { x: 200, y: 524, width: 1240, height: 376 },
  },
  {
    name: "proof-verifier",
    url: "proof-verifier.html",
    wait: 'document.getElementById("file") !== null',
    delay: 800,
    file: {
      selector: "#file",
      path: "app/src/alive/fixtures/proof-reveal.zip",
    },
    after: 1000,
    until: 'document.querySelector(".verdict") !== null',
  },
];

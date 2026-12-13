// A visible pointer for a take (the owner's references show a cursor clicking the view panel): drawn
// into the page as a small arrow, moved by the recorder on the film clock, and every click, hover and
// menu choice is REAL browser input (CDP Input.dispatchMouseEvent) at the arrow's tip, so the app's own
// buttons, its picking and its hover cards answer it. Only the pointer itself, its click ring and the
// open menu of a native <select> are drawn by the recorder: headless Chrome never paints a native
// popup menu, so the menu is built from the select's real options at the select's place.
//
// Script words (events of a take; targets: a button's label, `sel:<label>` a dropdown by its label,
// `opt:<option>` a row of the open menu, `at:x,y` a point of the canvas in fractions):
//   move <target> [seconds]     glide there (eased, a slight arc) on the film clock
//   click                       press and release at the tip (real input)
//   menu <label>                press on the dropdown <label>: its menu opens
//   choose <option>             release on the menu row: the select takes it (a real change event)
//   sweep x0,y0 x1,y1 seconds   glide across the canvas: the app's hover cards pop as points pass
//   hide | show                 the pointer leaves the picture or comes back
//
// `continuous: true` (the owner: "the cursor must not teleport"): a glide runs on the FILM's clock,
// counted only on frames the edit shows, so the pointer stands still between two shots and goes on
// from where it was after the cut; its seconds are film seconds.

/** The page side: the arrow, its click ring, the menu. Installed once after the app is ready. */
export const CURSOR_PAGE = `(() => {
  if (window.__promoCur) return true
  const d = document.createElement('div')
  d.id = 'promo-cursor'
  d.style.cssText = 'position:fixed;left:0;top:0;width:0;height:0;z-index:2147483647;pointer-events:none;will-change:transform'
  d.innerHTML = '<div id="promo-ring" style="position:absolute;border-radius:50%;border:1.5px solid rgba(255,255,255,.9);opacity:0"></div>' +
    '<svg id="promo-arrow" width="30" height="30" viewBox="0 0 30 30" style="position:absolute;left:-2px;top:-2px;transform-origin:2px 2px;overflow:visible;filter:drop-shadow(0 1px 1.5px rgba(0,0,0,.55))">' +
    '<path d="M2 2 L2 21.5 L7 16.9 L10.4 24.6 L13.6 23.2 L10.3 15.6 L17 15.6 Z" fill="#111" stroke="#fff" stroke-width="1.6" stroke-linejoin="round"/></svg>'
  document.body.appendChild(d)
  const ring = d.querySelector('#promo-ring')
  const arrow = d.querySelector('#promo-arrow')
  window.__promoCur = (x, y, press, r, shown) => {
    d.style.transform = 'translate3d(' + x + 'px,' + y + 'px,0)'
    d.style.opacity = shown ? '1' : '0'
    arrow.style.transform = press ? 'scale(0.86)' : 'none'
    if (r >= 0 && r < 1) {
      const s = 8 + 34 * Math.sqrt(r)
      ring.style.width = ring.style.height = s + 'px'
      ring.style.left = ring.style.top = (-s / 2) + 'px'
      ring.style.opacity = String((1 - r) * 0.9)
    } else ring.style.opacity = '0'
    return true
  }
  // the dropdown's menu, built from the real <select> (macOS style: the chosen row over the select)
  const findSelect = (label) => {
    for (const l of document.querySelectorAll('label')) {
      const t = l.querySelector('span')
      const s = l.querySelector('select')
      if (s && t && t.textContent.trim() === label && s.offsetParent !== null) return s
    }
    return null
  }
  let menu = null
  window.__promoMenu = {
    open(label, accent) {
      const sel = findSelect(label)
      if (!sel) throw new Error('no dropdown ' + label)
      this.close()
      const r = sel.getBoundingClientRect()
      const cs = getComputedStyle(sel)
      menu = document.createElement('div')
      menu.id = 'promo-menu'
      menu.dataset.label = label
      menu.style.cssText = 'position:fixed;z-index:2147483646;pointer-events:none;background:rgba(32,32,36,.97);border:1px solid rgba(255,255,255,.16);' +
        'border-radius:7px;padding:4px;box-shadow:0 10px 30px rgba(0,0,0,.6);font:' + cs.fontWeight + ' ' + Math.max(11, parseFloat(cs.fontSize)) + 'px ' + cs.fontFamily + ';color:#eee;min-width:' + Math.round(r.width + 18) + 'px'
      const rows = []
      for (const o of sel.options) {
        const row = document.createElement('div')
        row.dataset.opt = o.textContent.trim()
        row.style.cssText = 'padding:3px 18px 3px 20px;border-radius:4px;white-space:nowrap;position:relative;line-height:16px'
        row.innerHTML = (o.selected ? '<span style="position:absolute;left:6px">✓</span>' : '') + o.textContent
        menu.appendChild(row)
        rows.push(row)
      }
      document.body.appendChild(menu)
      const k = Math.max(0, sel.selectedIndex)
      const rowH = rows[0] ? rows[0].getBoundingClientRect().height : 22
      let top = r.top - 4 - k * rowH
      top = Math.max(8, Math.min(window.innerHeight - menu.offsetHeight - 8, top))
      menu.style.left = Math.round(r.left - 8) + 'px'
      menu.style.top = Math.round(top) + 'px'
      menu.dataset.accent = accent
      return true
    },
    hover(opt) {
      if (!menu) return false
      for (const row of menu.children) {
        const on = row.dataset.opt === opt
        row.style.background = on ? menu.dataset.accent : 'transparent'
        row.style.color = on ? '#fff' : '#eee'
      }
      return true
    },
    choose(opt) {
      const label = menu ? menu.dataset.label : null
      const sel = label ? findSelect(label) : null
      this.close()
      if (!sel) throw new Error('no open menu')
      const o = [...sel.options].find((x) => x.textContent.trim() === opt)
      if (!o) throw new Error('no option ' + opt)
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(sel, o.value)
      sel.dispatchEvent(new Event('change', { bubbles: true }))
      return true
    },
    close() {
      if (menu) menu.remove()
      menu = null
      return true
    },
    rowAt(x, y) {
      if (!menu) return null
      for (const row of menu.children) {
        const r = row.getBoundingClientRect()
        if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) return row.dataset.opt
      }
      return null
    },
  }
  return true
})()`

/** Where a target lies, in page px (evaluated in the page when a glide starts). */
export function targetJs(spec) {
  const q = JSON.stringify
  if (spec.startsWith('at:')) {
    const [fx, fy] = spec.slice(3).split(',').map(Number)
    return `(() => { const c = document.querySelector('canvas'); const r = c.getBoundingClientRect(); return [r.left + r.width * ${fx}, r.top + r.height * ${fy}] })()`
  }
  if (spec.startsWith('opt:'))
    return `(() => { const m = document.getElementById('promo-menu'); const row = m && [...m.children].find((x) => x.dataset.opt === ${q(spec.slice(4))}); if (!row) throw new Error('no menu row ' + ${q(spec.slice(4))}); const r = row.getBoundingClientRect(); return [r.left + Math.min(r.width * 0.45, 46), r.top + r.height * 0.55] })()`
  if (spec.startsWith('sel:'))
    return `(() => { for (const l of document.querySelectorAll('label')) { const t = l.querySelector('span'); const s = l.querySelector('select'); if (s && t && t.textContent.trim() === ${q(spec.slice(4))} && s.offsetParent !== null) { const r = s.getBoundingClientRect(); return [r.left + r.width * 0.42, r.top + r.height * 0.58] } } throw new Error('no dropdown ' + ${q(spec.slice(4))}) })()`
  // a button by its label: the lens's first, else any visible one
  return `(() => {
    const all = [...document.querySelectorAll('section[aria-label="lens"] button'), ...document.querySelectorAll('button')]
    const b = all.find((x) => x.textContent.trim() === ${q(spec)} && x.offsetParent !== null && !x.disabled)
    if (!b) throw new Error('no button ' + ${q(spec)})
    const r = b.getBoundingClientRect(); return [r.left + r.width * 0.55, r.top + r.height * 0.6]
  })()`
}

const ease = (u) => (u < 0.5 ? 4 * u * u * u : 1 - Math.pow(-2 * u + 2, 3) / 2)

/** The recorder side: the pointer's state on the film clock, driven by the take's events. */
export class Cursor {
  constructor(b, { fps, speed, accent = '#e0523a', start = [1100, 600], continuous = false }) {
    this.b = b
    this.fps = fps
    this.speed = speed
    this.continuous = continuous
    /** frames shown so far (the film's clock of a continuous pointer) */
    this.shown_ = 0
    this.accent = accent
    this.pos = [...start]
    this.glide = null
    this.pressFrame = -1e9
    this.ringFrame = -1e9
    this.shown = true
    this.last = null
    this.menuOpen = false
  }

  static WORDS = new Set(['move', 'click', 'menu', 'choose', 'sweep', 'hide', 'show'])

  async install() {
    await this.b.js(CURSOR_PAGE)
  }

  /** Frames of the take for `s` seconds of app time. */
  frames(s) {
    return Math.max(1, Math.round((s * this.fps) / this.speed))
  }

  async mouse(type, extra = {}) {
    const [x, y] = this.pos
    await this.b.send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: type === 'mouseMoved' ? 0 : 1, ...extra })
  }

  /** One event of the take at take frame `f`. */
  async command(word, arg, f) {
    switch (word) {
      case 'move': {
        const m = arg.match(/^(.*?)(?:\s+([\d.]+))?$/)
        const to = await this.b.js(targetJs(m[1].trim()))
        const secs = Number(m[2] ?? 0.3)
        // a move of (almost) no time is a placement before the film (the first shot's button): a
        // continuous glide only advances on frames the edit shows, so before the first shot it never
        // arrived and the first click went to the empty canvas
        if (secs <= 0.02) {
          this.pos = to
          this.glide = null
          return
        }
        this.glide = this.continuous
          ? { from: [...this.pos], to, f0: this.shown_, f1: this.shown_ + Math.max(1, Math.round(secs * this.fps)), film: true }
          : { from: [...this.pos], to, f0: f, f1: f + this.frames(secs) }
        return
      }
      case 'sweep': {
        const m = arg.match(/^([\d.]+),([\d.]+)\s+([\d.]+),([\d.]+)\s+([\d.]+)$/)
        if (!m) throw new Error(`sweep needs "x0,y0 x1,y1 seconds": ${arg}`)
        const a = await this.b.js(targetJs(`at:${m[1]},${m[2]}`))
        const z = await this.b.js(targetJs(`at:${m[3]},${m[4]}`))
        this.pos = a
        this.glide = { from: a, to: z, f0: f, f1: f + this.frames(Number(m[5])), straight: true }
        return
      }
      case 'click':
        await this.mouse('mousePressed')
        await this.mouse('mouseReleased')
        this.pressFrame = f
        this.ringFrame = f
        return
      case 'menu':
        await this.b.js(`window.__promoMenu.open(${JSON.stringify(arg)}, ${JSON.stringify(this.accent)})`)
        this.menuOpen = true
        this.pressFrame = f
        this.ringFrame = f
        return
      case 'choose':
        await this.b.js(`window.__promoMenu.choose(${JSON.stringify(arg)})`)
        this.menuOpen = false
        this.pressFrame = f
        return
      case 'hide':
        this.shown = false
        return
      case 'show':
        this.shown = true
        return
      default:
        throw new Error(`unknown pointer word ${word}`)
    }
  }

  /** Before stepping take frame `f`: where the pointer is; a move over the page is real input.
   *  `visible`: the edit shows this frame (a continuous pointer only moves on those). */
  async frame(f, visible = true) {
    const g = this.glide
    if (g !== null) {
      const now = g.film ? this.shown_ : f
      const u = Math.min(1, (now - g.f0) / Math.max(1, g.f1 - g.f0))
      const s = g.straight ? u : ease(u)
      const dx = g.to[0] - g.from[0]
      const dy = g.to[1] - g.from[1]
      // a hand's slight arc: off the straight line by 6 % of the way at the middle
      const arc = g.straight ? 0 : Math.sin(Math.PI * s) * 0.06
      this.pos = [g.from[0] + dx * s - dy * arc, g.from[1] + dy * s + dx * arc]
      if (u >= 1) this.glide = null
    }
    const x = +this.pos[0].toFixed(1)
    const y = +this.pos[1].toFixed(1)
    const press = f - this.pressFrame < this.frames(0.09)
    const ring = (f - this.ringFrame) / this.frames(0.32)
    const key = `${x},${y}`
    if (this.shown && key !== this.last) {
      this.last = key
      await this.mouse('mouseMoved')
      if (this.menuOpen) {
        const row = await this.b.js(`window.__promoMenu.rowAt(${x}, ${y})`)
        await this.b.js(`window.__promoMenu.hover(${JSON.stringify(row)})`)
      }
    }
    await this.b.js(`window.__promoCur(${x}, ${y}, ${press}, ${ring.toFixed(4)}, ${this.shown})`)
    if (visible) this.shown_++
  }
}

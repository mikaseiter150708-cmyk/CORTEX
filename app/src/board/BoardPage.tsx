// Navigator → Canvases (02 §3, 08 §5.20): boards as open `.canvas` files. Cards are live windows on
// the record (a note changed elsewhere shows its new words here), arrows between objects become typed
// links (`Linked`), groups are frames (`⌘G`), Arrange morphs the cards in 800 ms, and "Fill from
// question" lays out up to 60 cards in phases as a preview to keep or discard. Moving is layout and
// never a ledger entry; a text card is an entry of its own.
//
// Drawing: cards in view are elements; cards out of view are not drawn; below 0.4× every card is a
// rectangle on one canvas (02 §3.4: 5,000 cards at 60 fps).
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as RPointerEvent,
  type ReactElement,
} from 'react'
import { getJson } from '../lib/api'
import page from '../ledger/ledger.module.css'
import { NavigatorTabs } from '../spaces/NavigatorTabs'
import { ARROW_RELS, type Card } from '../superset/api'
import { z } from 'zod'
import {
  anchor,
  DETAIL_ZOOM,
  countLine,
  fit,
  Grid,
  labelSpot,
  nearSide,
  previewCamera,
  refsInDrop,
  relName,
  sides,
  toBoard,
  viewArea,
  zoomAt,
  type Rect,
  type Side,
} from './model'
import { useBoard } from './store'
import s from './board.module.css'

/** Focus a field the person just opened (a new board's name, a card's words), once. */
function focusOnce(el: HTMLElement | null): void {
  if (el !== null && document.activeElement !== el) el.focus()
}

type Tool = 'select' | 'card' | 'group' | 'arrow' | 'text'
const TOOLS: { tool: Tool; label: string; key: string }[] = [
  { tool: 'select', label: 'Select', key: 'v' },
  { tool: 'card', label: 'Card', key: 'c' },
  { tool: 'group', label: 'Group', key: 'g' },
  { tool: 'arrow', label: 'Arrow', key: 'a' },
  { tool: 'text', label: 'Text', key: 't' },
]

const KIND: Record<string, string> = {
  record: 'Entry',
  note: 'Note',
  entity: 'Entity',
  lesson: 'Lesson',
  decision: 'Decision',
  direction: 'Direction',
  dead_end: 'Dead end',
}

declare global {
  interface Window {
    __cortexBoard?: typeof useBoard
  }
}

type Drag =
  | { kind: 'pan'; sx: number; sy: number; cx: number; cy: number }
  | { kind: 'move'; ids: string[]; bx: number; by: number; moved: boolean }
  | { kind: 'resize'; id: string; bx: number; by: number; w: number; h: number }
  | { kind: 'arrow'; from: string; side: Side; x: number; y: number }

/** An excerpt that starts with the card's title loses it (critic 8A C6: the title twice). */
function withoutTitle(excerpt: string, title: string): string {
  const t = title.trim().replace(/[.…]+$/, '')
  if (t === '' || !excerpt.toLowerCase().startsWith(t.toLowerCase())) return excerpt
  return excerpt
    .slice(t.length)
    .replace(/^[\s.:,;–-]+/, '')
    .trim()
}

function cardText(c: Card): { kind: string; title: string; body: string } {
  if (c.live !== null) {
    if (c.live.tombstone !== null)
      return { kind: KIND[c.live.type] ?? c.live.type, title: c.live.tombstone, body: '' }
    return {
      kind: KIND[c.live.type] ?? c.live.type,
      title: c.live.title,
      body: withoutTitle(c.live.excerpt, c.live.title),
    }
  }
  if (c.kind === 'link') return { kind: 'Link', title: c.label.replace(/^https?:\/\//, ''), body: c.label }
  if (c.kind === 'file') return { kind: 'File', title: c.label.split('/').pop() ?? c.label, body: c.label }
  const [first, ...rest] = c.label.split('\n')
  return { kind: 'Text', title: first ?? '', body: rest.join('\n').trim() }
}

function Lod({
  rects,
  cam,
  w,
  h,
  show,
}: {
  rects: Rect[]
  cam: { x: number; y: number; zoom: number }
  w: number
  h: number
  show: boolean
}): ReactElement {
  const ref = useRef<HTMLCanvasElement>(null)
  const colours = useRef<{ key: string; line: string; fill: string } | null>(null)
  useEffect(() => {
    const cv = ref.current
    if (cv === null) return
    const dpr = window.devicePixelRatio || 1
    if (cv.width !== Math.round(w * dpr)) cv.width = Math.round(w * dpr)
    if (cv.height !== Math.round(h * dpr)) cv.height = Math.round(h * dpr)
    const g = cv.getContext('2d')
    if (g === null) return
    g.setTransform(dpr, 0, 0, dpr, 0, 0)
    g.clearRect(0, 0, w, h)
    if (!show) return
    // the colours are read once per theme, not per frame (a style read per frame costs a layout)
    const key = document.documentElement.dataset['theme'] ?? ''
    if (colours.current === null || colours.current.key !== key) {
      const css = getComputedStyle(cv)
      colours.current = {
        key,
        line: css.getPropertyValue('--line-strong').trim(),
        fill: css.getPropertyValue('--hover-bg').trim(),
      }
    }
    g.strokeStyle = colours.current.line
    g.fillStyle = colours.current.fill
    g.lineWidth = 1
    g.beginPath()
    for (const r of rects) {
      const x = r.x * cam.zoom + cam.x
      const y = r.y * cam.zoom + cam.y
      const rw = Math.max(1, r.width * cam.zoom)
      const rh = Math.max(1, r.height * cam.zoom)
      g.rect(Math.round(x) + 0.5, Math.round(y) + 0.5, rw, rh)
    }
    g.fill()
    g.stroke()
  }, [rects, cam, w, h, show])
  return <canvas ref={ref} className={s.lod} style={{ width: w, height: h }} aria-hidden />
}

export function BoardPage(): ReactElement {
  const boards = useBoard((st) => st.boards)
  const board = useBoard((st) => st.board)
  const rects = useBoard((st) => st.rects)
  const cam = useBoard((st) => st.camera)
  const selected = useBoard((st) => st.selected)
  const arrowSel = useBoard((st) => st.arrow)
  const preview = useBoard((st) => st.preview)
  const keepSel = useBoard((st) => st.keepSel)
  const toast = useBoard((st) => st.toast)
  const error = useBoard((st) => st.error)
  const loading = useBoard((st) => st.loading)
  const [tool, setTool] = useState<Tool>('select')
  const [size, setSize] = useState({ w: 1200, h: 700 })
  const [drag, setDrag] = useState<Drag | null>(null)
  const [space, setSpace] = useState(false)
  const [editor, setEditor] = useState<{ key: string | null; x: number; y: number; text: string } | null>(
    null,
  )
  const [relMenu, setRelMenu] = useState<{ edge: string; x: number; y: number } | null>(null)
  const [arrangeOpen, setArrangeOpen] = useState(false)
  const [asking, setAsking] = useState<string | null>(null)
  const [naming, setNaming] = useState<string | null>(null)
  const [search, setSearch] = useState<{ q: string; items: { id: string; title: string }[] } | null>(null)
  const [rawOpen, setRawOpen] = useState(false)
  const stage = useRef<HTMLDivElement>(null)
  const fitted = useRef<string | null>(null)
  const st = useBoard.getState()

  useEffect(() => {
    window.__cortexBoard = useBoard
    const h = new URLSearchParams(window.location.hash.slice(1))
    void useBoard.getState().load(h.get('board'))
    const t = window.setInterval(() => {
      void useBoard.getState().poll()
    }, 2000)
    return () => {
      window.clearInterval(t)
    }
  }, [])

  useEffect(() => {
    const el = stage.current
    if (el === null) return
    const ro = new ResizeObserver(() => {
      setSize({ w: el.clientWidth, h: el.clientHeight })
    })
    ro.observe(el)
    return () => {
      ro.disconnect()
    }
  }, [board?.damage])

  // a board opens fitted to its cards
  useEffect(() => {
    if (board === null || fitted.current === board.info.id) return
    fitted.current = board.info.id
    const all = [...rects.values()]
    st.setCamera(
      all.length === 0 ? { x: size.w / 2 - 120, y: size.h / 3, zoom: 1 } : fit(all, size.w, size.h),
    )
  }, [board, rects, size, st])

  // a fill preview opens at its first phase, readable (critic 8A C3, C5)
  const shownFill = useRef<string | null>(null)
  useEffect(() => {
    if (preview === null) {
      shownFill.current = null
      return
    }
    if (shownFill.current === preview.fill_id || size.w === 0) return
    shownFill.current = preview.fill_id
    st.setCamera(
      previewCamera(
        [...preview.groups, ...preview.cards].map((r) => ({
          id: r.key,
          x: r.x,
          y: r.y,
          width: r.width,
          height: r.height,
        })),
        size.w,
        size.h,
      ),
    )
  }, [preview, size, st])

  useEffect(() => {
    if (toast === null) return
    const t = window.setTimeout(() => {
      useBoard.getState().say(null)
    }, 3200)
    return () => {
      window.clearTimeout(t)
    }
  }, [toast])

  // ---- what is drawn: a grid index over the cards, queried with the camera's area
  const all = useMemo(() => [...rects.values()], [rects])
  const grid = useMemo(() => new Grid(all), [all])
  const area = viewArea(cam, size.w, size.h)
  const inView = grid.query(...area)
  const detail = cam.zoom >= DETAIL_ZOOM
  const byId = useMemo(() => new Map((board?.cards ?? []).map((c) => [c.id, c])), [board])
  const groups = inView.filter((r) => byId.get(r.id)?.kind === 'group')
  const cards = inView.filter((r) => byId.get(r.id)?.kind !== 'group')

  // ---- keys: ⌫ removes from the board, ⌘G groups, ⌘+ / ⌘- zoom, Space pans, V C G A T tools
  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      const inField =
        e.target instanceof HTMLInputElement ||
        e.target instanceof HTMLTextAreaElement ||
        e.target instanceof HTMLSelectElement
      if (inField) return
      if (e.key === ' ') {
        e.preventDefault()
        setSpace(e.type === 'keydown')
        return
      }
      if (e.type !== 'keydown') return
      const s0 = useBoard.getState()
      if ((e.key === 'Backspace' || e.key === 'Delete') && s0.selected.length > 0) {
        e.preventDefault()
        void s0.remove(s0.selected)
      } else if ((e.key === 'Backspace' || e.key === 'Delete') && s0.arrow !== null) {
        e.preventDefault()
        const r = stage.current?.getBoundingClientRect()
        setRelMenu({ edge: s0.arrow, x: (r?.width ?? 400) / 2, y: (r?.height ?? 300) / 2 })
      } else if (e.metaKey && e.key.toLowerCase() === 'g') {
        e.preventDefault()
        void s0.group(s0.selected, 'Group')
      } else if (e.metaKey && (e.key === '=' || e.key === '+' || e.key === '-')) {
        e.preventDefault()
        s0.setCamera(zoomAt(s0.camera, e.key === '-' ? 1 / 1.25 : 1.25, size.w / 2, size.h / 2))
      } else if (!e.metaKey && !e.ctrlKey && !e.altKey) {
        const t = TOOLS.find((x) => x.key === e.key.toLowerCase())
        if (t !== undefined) setTool(t.tool)
        if (e.key === 'Escape') {
          s0.select([])
          setRelMenu(null)
          setArrangeOpen(false)
        }
      }
    }
    window.addEventListener('keydown', onKey)
    window.addEventListener('keyup', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('keyup', onKey)
    }
  }, [size])

  const local = (e: {
    clientX: number
    clientY: number
  }): { sx: number; sy: number; x: number; y: number } => {
    const r = stage.current?.getBoundingClientRect()
    const sx = e.clientX - (r?.left ?? 0)
    const sy = e.clientY - (r?.top ?? 0)
    const p = toBoard(cam, sx, sy)
    return { sx, sy, x: p.x, y: p.y }
  }
  const hit = (x: number, y: number): Rect | null => {
    const hits = grid.query(x, y, x, y)
    // cards above frames
    return hits.find((r) => byId.get(r.id)?.kind !== 'group') ?? hits[0] ?? null
  }

  const onDown = (e: RPointerEvent<HTMLDivElement>): void => {
    if (e.target instanceof HTMLElement && e.target.closest('[data-ui]') !== null) return
    setRelMenu(null)
    setArrangeOpen(false)
    const p = local(e)
    stage.current?.setPointerCapture(e.pointerId)
    const r = hit(p.x, p.y)
    if (space || e.button === 1 || r === null) {
      if (r === null && !space && tool === 'text') {
        setEditor({ key: null, x: p.x, y: p.y, text: '' })
        setTool('select')
        return
      }
      if (r === null) st.select([])
      setDrag({ kind: 'pan', sx: p.sx, sy: p.sy, cx: cam.x, cy: cam.y })
      return
    }
    // from the edge of a card (or with the Arrow tool) an arrow starts
    const side = nearSide(r, p.x, p.y, 10 / cam.zoom)
    if (tool === 'arrow' || (side !== null && byId.get(r.id)?.kind !== 'group' && !e.shiftKey && !e.altKey)) {
      setDrag({ kind: 'arrow', from: r.id, side: side ?? 'right', x: p.x, y: p.y })
      return
    }
    if (p.x > r.x + r.width - 12 / cam.zoom && p.y > r.y + r.height - 12 / cam.zoom) {
      setDrag({ kind: 'resize', id: r.id, bx: p.x, by: p.y, w: r.width, h: r.height })
      return
    }
    const sel = e.shiftKey
      ? selected.includes(r.id)
        ? selected.filter((x) => x !== r.id)
        : [...selected, r.id]
      : selected.includes(r.id)
        ? selected
        : [r.id]
    st.select(sel)
    // a frame moves with what is inside it
    const inside =
      byId.get(r.id)?.kind === 'group'
        ? grid
            .query(r.x, r.y, r.x + r.width, r.y + r.height)
            .filter(
              (c) =>
                c.x >= r.x &&
                c.y >= r.y &&
                c.x + c.width <= r.x + r.width &&
                c.y + c.height <= r.y + r.height,
            )
            .map((c) => c.id)
        : []
    setDrag({ kind: 'move', ids: [...new Set([...sel, ...inside])], bx: p.x, by: p.y, moved: false })
  }

  const onMove = (e: RPointerEvent<HTMLDivElement>): void => {
    if (drag === null) return
    const p = local(e)
    if (drag.kind === 'pan')
      st.setCamera({ ...cam, x: drag.cx + p.sx - drag.sx, y: drag.cy + p.sy - drag.sy })
    else if (drag.kind === 'move') {
      st.move(drag.ids, p.x - drag.bx, p.y - drag.by)
      setDrag({ ...drag, bx: p.x, by: p.y, moved: true })
    } else if (drag.kind === 'resize') st.resize(drag.id, drag.w + p.x - drag.bx, drag.h + p.y - drag.by)
    else setDrag({ ...drag, x: p.x, y: p.y })
  }

  const onUp = (e: RPointerEvent<HTMLDivElement>): void => {
    if (drag === null) return
    const d = drag
    setDrag(null)
    if ((d.kind === 'move' && d.moved) || d.kind === 'resize') void st.saveLayout()
    if (d.kind === 'arrow') {
      const p = local(e)
      const to = hit(p.x, p.y)
      if (to !== null && to.id !== d.from) {
        const from = rects.get(d.from)
        const [fs, ts] = from === undefined ? ['right', 'left'] : sides(from, to)
        void st.connect(d.from, to.id, fs, ts)
      }
      setTool('select')
    }
  }

  const onWheel = (e: React.WheelEvent<HTMLDivElement>): void => {
    const p = local(e)
    if (e.ctrlKey || e.metaKey) st.setCamera(zoomAt(cam, Math.exp(-e.deltaY * 0.01), p.sx, p.sy))
    else st.setCamera({ ...cam, x: cam.x - e.deltaX, y: cam.y - e.deltaY })
  }

  const onDouble = (e: React.MouseEvent<HTMLDivElement>): void => {
    const p = local(e)
    const r = hit(p.x, p.y)
    if (r === null) {
      setEditor({ key: null, x: p.x, y: p.y, text: '' })
      return
    }
    const c = byId.get(r.id)
    if (c === undefined) return
    if (c.kind === 'group') {
      setEditor({ key: c.id, x: r.x, y: r.y, text: c.label })
      return
    }
    if (c.ref?.type === 'note') {
      void getJson(
        z.object({ body: z.string() }).loose(),
        `/api/write/notes/${encodeURIComponent(c.ref.id)}`,
      ).then((n) => {
        setEditor({ key: c.id, x: r.x, y: r.y, text: n.body })
      })
      return
    }
    if (c.kind === 'text' && (c.ref === null || c.ref.type === 'record')) {
      setEditor({ key: c.id, x: r.x, y: r.y, text: c.label })
      return
    }
    st.say('This card shows an object; change it where it lives.')
  }

  const onDrop = (e: React.DragEvent<HTMLDivElement>): void => {
    e.preventDefault()
    const p = local(e)
    const text = e.dataTransfer.getData('text/plain')
    const refs = refsInDrop(text)
    if (refs.length > 0) void st.addRefs(refs, p.x, p.y)
    else if (/^https?:\/\/\S+$/.test(text.trim())) void st.addLink(text.trim(), p.x, p.y)
  }

  const findCards = (q: string): void => {
    setSearch({ q, items: search?.items ?? [] })
    void getJson(
      z.object({ notes: z.array(z.object({ id: z.string(), title: z.string() })).optional() }).loose(),
      `/api/write/suggest?kind=note&q=${encodeURIComponent(q)}`,
    )
      .then((r) => {
        setSearch({ q, items: r.notes ?? [] })
      })
      .catch(() => undefined)
  }

  // ---------------------------------------------------------------- render
  const title = board?.info.name ?? 'Canvases'
  const head = (
    <header className={page.head}>
      <div className={page.headText}>
        <div className="label">Navigator / Canvases</div>
        <h1 className={page.title} title={title}>
          {title}
        </h1>
      </div>
      <div className={page.actions}>
        {boards.length > 1 ? (
          <select
            className={s.select}
            aria-label="Board"
            value={board?.info.id ?? ''}
            onChange={(e) => {
              fitted.current = null
              void st.open(e.target.value)
            }}
          >
            {boards.map((b) => (
              <option key={b.id} value={b.id}>
                {b.name} · {b.cards}
              </option>
            ))}
          </select>
        ) : null}
        {naming !== null ? (
          <input
            className={s.ask}
            ref={focusOnce}
            aria-label="Name of the new board"
            placeholder="Name the board"
            value={naming}
            onChange={(e) => {
              setNaming(e.target.value)
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && naming.trim() !== '') {
                fitted.current = null
                void st.create(naming)
                setNaming(null)
              }
              if (e.key === 'Escape') setNaming(null)
            }}
            onBlur={() => {
              setNaming(null)
            }}
          />
        ) : (
          <button
            type="button"
            className={page.button}
            onClick={() => {
              setNaming('')
            }}
          >
            New canvas board
          </button>
        )}
        <span style={{ position: 'relative' }}>
          <button
            type="button"
            className={page.button}
            disabled={board === null || board.damage !== null}
            aria-expanded={arrangeOpen}
            onClick={() => {
              setArrangeOpen(!arrangeOpen)
            }}
          >
            Arrange ▾
          </button>
          {arrangeOpen ? (
            <div className={s.menu} role="menu" style={{ right: 0, top: 30 }} data-ui>
              {(
                [
                  ['time', 'By time'],
                  ['phase', 'By phase'],
                  ['cluster', 'By cluster'],
                  ['grid', 'Grid'],
                ] as const
              ).map(([by, label]) => (
                <button
                  key={by}
                  type="button"
                  role="menuitem"
                  className={s.menuItem}
                  onClick={() => {
                    setArrangeOpen(false)
                    void st.arrange(by)
                  }}
                >
                  {label}
                </button>
              ))}
            </div>
          ) : null}
        </span>
        <button
          type="button"
          className={page.button}
          disabled={board === null || board.damage !== null}
          onClick={() => {
            setAsking(asking === null ? '' : null)
          }}
        >
          Fill from question…
        </button>
      </div>
    </header>
  )

  if (board === null) {
    return (
      <section
        className={page.page}
        aria-label="Navigator, Canvases"
        data-page="navigator"
        data-tab="canvases"
      >
        {head}
        <NavigatorTabs />
        <div className={s.stage}>
          <div className={s.empty}>
            {error ??
              (loading ? 'Reading your boards…' : 'No boards yet. Start one with “New canvas board”.')}
          </div>
        </div>
      </section>
    )
  }

  if (board.damage !== null) {
    const d = board.damage
    return (
      <section
        className={page.page}
        aria-label="Navigator, Canvases"
        data-page="navigator"
        data-tab="canvases"
      >
        {head}
        <NavigatorTabs />
        <div className={s.damage} role="alert">
          <div className={s.damageLine}>
            This board file is damaged at line {d.line}, column {d.column}. Nothing was changed.
          </div>
          <div className={s.mono}>
            {board.info.file} · {d.message}
          </div>
          <p>
            <button
              type="button"
              className={page.button}
              onClick={() => {
                setRawOpen(!rawOpen)
              }}
            >
              Open as text
            </button>{' '}
            <button
              type="button"
              className={page.button}
              onClick={() => {
                void st.reload()
              }}
            >
              Read again
            </button>
          </p>
          {rawOpen ? (
            <pre className={s.raw}>
              {d.text
                .split('\n')
                .map((l, i) => `${String(i + 1).padStart(4, ' ')}  ${l}`)
                .join('\n')}
            </pre>
          ) : null}
        </div>
      </section>
    )
  }

  const arrows = board.arrows.flatMap((a) => {
    const f = rects.get(a.from)
    const t = rects.get(a.to)
    if (f === undefined || t === undefined) return []
    const [fs0, ts0] = sides(f, t)
    const p = anchor(f, (a.from_side as Side | null) ?? fs0)
    const q = anchor(t, (a.to_side as Side | null) ?? ts0)
    const name = a.rel !== null ? relName(a.rel) : (a.label ?? '')
    return [{ a, p, q, name, l: labelSpot(p, q, f, t, name) }]
  })
  const ghostKeys = new Set(keepSel)
  const empty = board.cards.length === 0 && preview === null

  return (
    <section className={page.page} aria-label="Navigator, Canvases" data-page="navigator" data-tab="canvases">
      {head}
      <NavigatorTabs />
      {asking !== null ? (
        <div className={s.bar} data-ui>
          <input
            className={s.ask}
            ref={focusOnce}
            aria-label="Fill from question"
            placeholder="Lay out everything about … by phase"
            value={asking}
            onChange={(e) => {
              setAsking(e.target.value)
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                void st.fill(asking)
                setAsking(null)
              }
              if (e.key === 'Escape') setAsking(null)
            }}
          />
          <span className={s.mono}>
            Up to 60 cards, in phases where nothing happened for more than 14 days. Nothing leaves this Mac.
          </span>
        </div>
      ) : null}
      {preview !== null ? (
        <div className={s.bar} role="status" data-ui>
          <span className={s.barText}>
            Preview: {preview.text} from {preview.found} found
            {preview.model.held_back > 0
              ? ` · ${String(preview.model.held_back)} held back from any AI (sealed or private space)`
              : ''}
            {preview.model.made !== undefined ? (
              <span className={s.made} data-by={preview.model.made.by}>
                {preview.model.made.note}
              </span>
            ) : null}
          </span>
          <button
            type="button"
            className={page.button}
            onClick={() => {
              void st.keep(true)
            }}
          >
            Keep all
          </button>
          <button
            type="button"
            className={page.button}
            disabled={keepSel.length === 0}
            onClick={() => {
              void st.keep(false)
            }}
          >
            Keep selected ({keepSel.length})
          </button>
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              void st.discard()
            }}
          >
            Discard
          </button>
        </div>
      ) : board.banner !== null ? (
        <div className={s.bar} role="status" data-ui>
          <span className={s.barText}>{board.banner.text}</span>
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              void st.undo()
            }}
          >
            Undo
          </button>
        </div>
      ) : null}
      {/* the board owns pointer, wheel and keys (02 §3.2); the toolbar and menus are buttons */}
      {/* eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions */}
      <div
        ref={stage}
        className={s.stage}
        role="application"
        aria-label={`Board ${board.info.name}, ${countLine(board.cards.filter((c) => c.kind !== 'group').length, null)}. Drag to move, double-click to write.`}
        // the board takes the keys of its tools (⌫, ⌘G, ⌘+ / ⌘-, Space)
        // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
        tabIndex={0}
        data-pan={space || drag?.kind === 'pan'}
        style={
          // the 16 px dot grid; below 0.4× the dots would be finer than a pixel and are left out
          detail
            ? {
                backgroundSize: `${String(16 * cam.zoom)}px ${String(16 * cam.zoom)}px`,
                backgroundPosition: `${String(cam.x)}px ${String(cam.y)}px`,
              }
            : { backgroundImage: 'none' }
        }
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onWheel={onWheel}
        onDoubleClick={onDouble}
        onDragOver={(e) => {
          e.preventDefault()
        }}
        onDrop={onDrop}
      >
        <Lod rects={detail ? [] : inView} cam={cam} w={size.w} h={size.h} show={!detail} />
        <div
          className={s.world}
          style={{
            transform: `translate(${String(cam.x)}px, ${String(cam.y)}px) scale(${String(cam.zoom)})`,
          }}
        >
          {groups.map((r) => {
            const c = byId.get(r.id)
            return (
              <div
                key={r.id}
                className={s.group}
                data-selected={selected.includes(r.id)}
                style={{ left: r.x, top: r.y, width: r.width, height: r.height }}
              >
                {detail ? <span className={s.groupLabel}>{c?.label}</span> : null}
              </div>
            )
          })}
          {preview?.groups.map((g) => (
            <div
              key={g.key}
              className={s.ghostFrame}
              style={{ left: g.x, top: g.y, width: g.width, height: g.height }}
            >
              <span className={s.groupLabel}>{g.label}</span>
            </div>
          ))}
          <svg className={s.arrows} width={1} height={1} aria-hidden>
            <defs>
              <marker
                id="cx-head"
                viewBox="0 0 6 6"
                refX="6"
                refY="3"
                markerWidth="6"
                markerHeight="6"
                markerUnits="userSpaceOnUse"
                orient="auto"
              >
                <path d="M0,0 L6,3 L0,6 z" className={s.arrowHead} />
              </marker>
            </defs>
            {arrows.map(({ a, p, q, name, l }) => (
              <g key={a.id}>
                {detail && l.leader && name !== '' ? (
                  <line
                    className={s.arrowLeader}
                    x1={(p.x + q.x) / 2}
                    y1={(p.y + q.y) / 2}
                    x2={l.x}
                    y2={l.y}
                  />
                ) : null}
                <line
                  className={s.arrowLine}
                  data-selected={arrowSel === a.id}
                  data-ai={a.created_by === 'ai'}
                  x1={p.x}
                  y1={p.y}
                  x2={q.x}
                  y2={q.y}
                  markerEnd="url(#cx-head)"
                />
                <line
                  className={s.arrowHit}
                  x1={p.x}
                  y1={p.y}
                  x2={q.x}
                  y2={q.y}
                  onPointerDown={(e) => {
                    e.stopPropagation()
                    st.selectArrow(a.id)
                  }}
                />
              </g>
            ))}
            {drag?.kind === 'arrow' && rects.get(drag.from) !== undefined ? (
              <line
                className={s.arrowLine}
                x1={anchor(rects.get(drag.from) as Rect, drag.side).x}
                y1={anchor(rects.get(drag.from) as Rect, drag.side).y}
                x2={drag.x}
                y2={drag.y}
                markerEnd="url(#cx-head)"
              />
            ) : null}
          </svg>
          {detail
            ? cards.map((r) => {
                const c = byId.get(r.id)
                if (c === undefined) return null
                const t = cardText(c)
                return (
                  <div
                    key={r.id}
                    className={s.card}
                    data-selected={selected.includes(r.id)}
                    data-ai={c.created_by === 'ai'}
                    data-tomb={c.live?.tombstone != null}
                    style={{ left: r.x, top: r.y, width: r.width, height: r.height }}
                    draggable={false}
                  >
                    <span className={s.kind}>
                      {t.kind}
                      {c.live?.author === 'machine' ? ' · AI' : ''}
                    </span>
                    <span className={s.cardTitle} title={t.title}>
                      {t.title}
                    </span>
                    {t.body !== '' && t.body !== t.title ? <span className={s.excerpt}>{t.body}</span> : null}
                    <span className={s.handle} />
                  </div>
                )
              })
            : null}
          {detail
            ? arrows
                .filter(({ name }) => name !== '')
                .map(({ a, name, l }) => (
                  <button
                    key={`l${a.id}`}
                    type="button"
                    className={s.arrowLabel}
                    data-ui
                    style={{ left: l.x, top: l.y }}
                    title={
                      a.link_id === null ? 'An arrow of this board' : 'A link in your record: choose its type'
                    }
                    onClick={(e) => {
                      const r = stage.current?.getBoundingClientRect()
                      st.selectArrow(a.id)
                      setRelMenu({ edge: a.id, x: e.clientX - (r?.left ?? 0), y: e.clientY - (r?.top ?? 0) })
                    }}
                  >
                    {name}
                  </button>
                ))
            : null}
          {preview?.cards.map((g) => (
            <div
              key={g.key}
              className={s.ghost}
              data-keep={ghostKeys.has(g.key)}
              data-ui
              style={{ left: g.x, top: g.y, width: g.width, height: g.height }}
              role="checkbox"
              tabIndex={0}
              aria-checked={ghostKeys.has(g.key)}
              onClick={() => {
                st.toggleKeep(g.key)
              }}
              onKeyDown={(e) => {
                if (e.key === ' ' || e.key === 'Enter') {
                  e.preventDefault()
                  st.toggleKeep(g.key)
                }
              }}
            >
              <span className={s.kind}>{KIND[g.ref.type] ?? g.ref.type}</span>
              <div className={s.cardTitle}>{g.live.title}</div>
              <div className={s.excerpt}>{g.live.excerpt}</div>
            </div>
          ))}
        </div>
        {empty ? (
          <div className={s.empty}>
            Drag notes, entries or links here. Or ask: “Lay out everything about …”
          </div>
        ) : null}
        {editor !== null ? (
          <textarea
            className={s.editor}
            data-ui
            ref={focusOnce}
            aria-label={editor.key === null ? 'New text card' : 'Edit card'}
            style={{ left: editor.x * cam.zoom + cam.x, top: editor.y * cam.zoom + cam.y }}
            value={editor.text}
            placeholder="Write; ⌘↩ keeps it, Esc leaves it"
            onChange={(e) => {
              setEditor({ ...editor, text: e.target.value })
            }}
            onKeyDown={(e) => {
              if (e.key === 'Escape') setEditor(null)
              if (e.key === 'Enter' && e.metaKey) {
                if (editor.key === null) void st.addText(editor.text, editor.x, editor.y)
                else void st.edit(editor.key, editor.text)
                setEditor(null)
              }
            }}
            onBlur={() => {
              if (editor.text.trim() !== '') {
                if (editor.key === null) void st.addText(editor.text, editor.x, editor.y)
                else void st.edit(editor.key, editor.text)
              }
              setEditor(null)
            }}
          />
        ) : null}
        {relMenu !== null ? (
          <div className={s.menu} role="menu" data-ui style={{ left: relMenu.x, top: relMenu.y }}>
            {board.arrows.find((a) => a.id === relMenu.edge)?.link_id != null
              ? ARROW_RELS.map((r) => (
                  <button
                    key={r}
                    type="button"
                    role="menuitemradio"
                    aria-checked={board.arrows.find((a) => a.id === relMenu.edge)?.rel === r}
                    className={s.menuItem}
                    onClick={() => {
                      setRelMenu(null)
                      void st.setRel(relMenu.edge, r)
                    }}
                  >
                    {relName(r)}
                  </button>
                ))
              : null}
            <button
              type="button"
              role="menuitem"
              className={s.menuItem}
              onClick={() => {
                setRelMenu(null)
                void st.unarrow(relMenu.edge, false)
              }}
            >
              Remove arrow only
            </button>
            {board.arrows.find((a) => a.id === relMenu.edge)?.link_id != null ? (
              <button
                type="button"
                role="menuitem"
                className={s.menuItem}
                onClick={() => {
                  setRelMenu(null)
                  void st.unarrow(relMenu.edge, true)
                }}
              >
                Remove link everywhere
              </button>
            ) : null}
          </div>
        ) : null}
        {search !== null ? (
          <div className={s.search} data-ui role="dialog" aria-label="Add a card">
            <input
              ref={focusOnce}
              aria-label="Find a note"
              placeholder="Find a note, or paste an id"
              value={search.q}
              onChange={(e) => {
                findCards(e.target.value)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Escape') setSearch(null)
                if (e.key === 'Enter') {
                  const ids = refsInDrop(search.q)
                  const first = search.items[0]
                  const p = toBoard(cam, size.w / 2, size.h / 2)
                  if (ids.length > 0) void st.addRefs(ids, p.x, p.y)
                  else if (first !== undefined) void st.addRefs([{ type: 'note', id: first.id }], p.x, p.y)
                  setSearch(null)
                }
              }}
            />
            {search.items.slice(0, 8).map((n) => (
              <button
                key={n.id}
                type="button"
                className={s.menuItem}
                onClick={() => {
                  const p = toBoard(cam, size.w / 2, size.h / 2)
                  void st.addRefs([{ type: 'note', id: n.id }], p.x, p.y)
                  setSearch(null)
                }}
              >
                {n.title}
              </button>
            ))}
          </div>
        ) : null}
        <div className={s.toolbar} role="toolbar" aria-label="Tools" data-ui>
          {TOOLS.map((t) => (
            <button
              key={t.tool}
              type="button"
              className={s.tool}
              aria-pressed={tool === t.tool}
              title={`${t.label} (${t.key.toUpperCase()})`}
              onClick={() => {
                if (t.tool === 'group') {
                  void st.group(selected, 'Group')
                  return
                }
                if (t.tool === 'card') {
                  findCards('')
                  return
                }
                if (t.tool === 'text') {
                  const p = toBoard(cam, size.w / 2 - 140, size.h / 2 - 60)
                  setEditor({ key: null, x: p.x, y: p.y, text: '' })
                  return
                }
                setTool(t.tool)
              }}
            >
              {t.label}
            </button>
          ))}
        </div>
        <div className={s.zoom} aria-live="off">
          {Math.round(cam.zoom * 100)} % ·{' '}
          {countLine(board.cards.filter((c) => c.kind !== 'group').length, preview?.cards.length ?? null)}
          {detail ? '' : ' · outline view'}
        </div>
        {toast !== null ? (
          <div className={s.toast} role="status">
            {toast}
          </div>
        ) : null}
      </div>
    </section>
  )
}

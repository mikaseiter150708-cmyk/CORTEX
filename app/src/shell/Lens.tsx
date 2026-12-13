// Zone B, the lens (08 §4.4, §5.1): ARRANGEMENT, FORM, the plain-text answer, toggles, then the
// folding sections ANSWERS, AXES, WHAT SHOWS, MERGE AND FOLD, SAVED TABLES, export, and SPACES at
// the bottom. Controls that need later phases say so instead of pretending to work.
import { useState, type ReactElement, type ReactNode } from 'react'
import { Icon } from '../design/icons'
import { Scramble } from '../design/Scramble'
import { compactCount, sentenceCount } from '../lib/format'
import { answer, QUESTIONS, windowGroupsAnswer } from '../canvas/plaintext'
import { vizIndex } from '../canvas/vizIndex'
import { isAnswerA } from '../canvas/answers'
import { useViz } from '../canvas/vizStore'
import type { GroupBy } from '../canvas/layouts/forms'
import type { ColorBy, FormName } from '../canvas/workers/viz.worker'
import { SplitFlap } from '../design/SplitFlap'
import { isRange, RANGE_FORMS, RANGE_LABELS } from '../canvas/range/names'
import { LAB_FORMS, LAB_LABELS } from '../canvas/lab/names'
import { isAnswerB } from '../canvas/answers/names'
import { AnswerOptions } from '../canvas/answers/Options'
import { LensExports, LensSavedTables } from '../tables/LensParts'
import { cssColour, slot } from '../canvas/answers/colour'
import { KNOWLEDGE_LEVELS } from '../learn/cards'
import s from './shell.module.css'

export type Who = 'all' | 'human' | 'machine'

const FORM_ROWS: FormName[][] = [
  ['anatomy', 'grid', 'ribbon'],
  ['wheel', 'spheres', 'shells'],
  ['clusters', 'folders'],
]
const ANSWER_ROWS = [
  ['Stream', 'Flow', 'Chord'],
  ['Clock', 'Calendar', 'Returns'],
  ['Lifelines', 'Balance', 'Waves'],
  ['Columns', 'Bars', 'Ranks'],
  ['Quiet', 'Strata', 'Seals'],
  ['Origins', 'Directions'],
]
const cap = (x: string): string => x.charAt(0).toUpperCase() + x.slice(1)

/** Folding section head (08 §3.7): label left, chevron right. */
function Fold({
  title,
  sub,
  children,
  force = false,
}: {
  title: string
  sub?: string
  children: ReactNode
  /** opens the fold when it turns true (WHAT SHOWS opens itself for the forgetting map's legend) */
  force?: boolean
}): ReactElement {
  const [open, setOpen] = useState(force)
  const [wasForced, setWasForced] = useState(force)
  if (force !== wasForced) {
    // opened when `force` turns true (React's "adjust state while rendering")
    setWasForced(force)
    if (force) setOpen(true)
  }
  return (
    <div className={s.lensFold}>
      <button
        className={`${s.foldHead} label`}
        aria-expanded={open}
        onClick={() => {
          setOpen(!open)
        }}
      >
        <span className={s.sectionTitle}>{title}</span>
        <span className={open ? undefined : s.chevClosed}>
          <Icon name={open ? 'chevronDown' : 'chevronRight'} size={12} />
        </span>
      </button>
      {sub !== undefined && open ? <div className={s.foldSub}>{sub}</div> : null}
      {open ? <div className={s.foldBody}>{children}</div> : null}
    </div>
  )
}

/** The forgetting map's legend (15 A6, critic 8A L2): what each colour means, in recall now. */
function KnowledgeLegend(): ReactElement {
  return (
    <div className={s.knowLegend} aria-label="Knowledge colours">
      {KNOWLEDGE_LEVELS.map(([c, name, range]) => (
        <div key={c} className={s.knowRow}>
          <span className={s.knowDot} style={{ background: cssColour(c) }} />
          <span>{name}</span>
          <em>{range}</em>
        </div>
      ))}
      <div className={s.knowNote}>Recall now, from the cards made from each entry.</div>
    </div>
  )
}

function Seg<T extends string | number>({
  label,
  value,
  options,
  onChange,
  names,
}: {
  label: string
  value: T
  options: readonly T[]
  onChange: (v: T) => void
  names?: (v: T) => string
}): ReactElement {
  return (
    <div className={s.seg} role="group" aria-label={label}>
      {options.map((o) => (
        <button
          key={String(o)}
          aria-pressed={value === o}
          onClick={() => {
            onChange(o)
          }}
        >
          {names?.(o) ?? String(o)}
        </button>
      ))}
    </div>
  )
}

function Pick<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string
  value: T
  options: readonly (readonly [T, string])[]
  onChange: (v: T) => void
}): ReactElement {
  return (
    <label className={s.pickRow}>
      <span className={s.pickLabel}>{label}</span>
      <select
        className={s.pick}
        value={value}
        onChange={(e) => {
          onChange(e.target.value as T)
        }}
      >
        {options.map(([v, n]) => (
          <option key={v} value={v}>
            {n}
          </option>
        ))}
      </select>
    </label>
  )
}

/** The plain-text answer (09 §5, §9.21). Question and answer switch together when the new form's
 *  numbers exist; inside a time window the Anatomy answer counts only what the window holds (the other
 *  forms' answers name groups, which the layout computes for the whole record). Its own component, so
 *  the 500-ms window updates do not re-render the lens. */
function Answer(): ReactElement {
  const sentence = useViz((st) => st.sentence)
  const sentenceForm = useViz((st) => st.sentenceForm)
  const meta = useViz((st) => st.meta)
  const motion = useViz((st) => st.motion)
  const windowCount = useViz((st) => st.windowCount)
  const windowSources = useViz((st) => st.windowSources)
  const inWindow =
    windowCount !== null && sentenceForm === 'anatomy'
      ? { ...sentence, records: windowCount, sources: windowSources ?? sentence['sources'] ?? 0 }
      : sentence
  const anchors = useViz((st) => st.anchors)
  const range = useViz((st) => st.demoRange)
  const grouped =
    windowCount !== null && range !== null
      ? windowGroupsAnswer(sentenceForm, sentence, groupsIn(anchors, range))
      : null
  const text = grouped ?? answer(sentenceForm, inWindow, meta)
  // while the window moves the text changes every 500 ms: no scramble then, the numbers just follow
  return windowCount !== null ? <>{text}</> : <Scramble text={text} motion={motion} trigger={sentenceForm} />
}

/** The groups of the form on screen (anchors with a group id) and their entries inside a time
 *  window (days), counted as the labels count them. */
function groupsIn(
  anchors: readonly { label: string; g?: number }[],
  [lo, hi]: [number, number],
): { label: string; n: number }[] {
  const group = vizIndex.layout?.group
  if (group === undefined) return []
  const m = new Map<number, number>()
  const t = vizIndex.t
  for (let i = 0; i < vizIndex.layers.length; i++) {
    const v = t[i] ?? 0
    if (v >= lo && v <= hi) m.set(group[i] ?? 0, (m.get(group[i] ?? 0) ?? 0) + 1)
  }
  return anchors.flatMap((a) => (a.g === undefined ? [] : [{ label: a.label, n: m.get(a.g) ?? 0 }]))
}

/** The Range views' reference palette (19 §5: Sunset, red to cream on black); they work with every
 *  palette, this only offers the one of the reference. */
function RangePalette(): ReactElement {
  const palette = useViz((st) => st.view.palette)
  const setView = useViz((st) => st.setView)
  return (
    <div className={s.toggles}>
      <button
        aria-pressed={palette === 'sunset'}
        title="The palette these views were drawn for"
        onClick={() => {
          setView({ palette: palette === 'sunset' ? 'violet-nebula' : 'sunset' })
        }}
      >
        Sunset palette
      </button>
    </div>
  )
}

function SpacesCount({ inView }: { inView: string }): ReactElement {
  const windowCount = useViz((st) => st.windowCount)
  const motion = useViz((st) => st.motion)
  return <SplitFlap value={windowCount !== null ? sentenceCount(windowCount) : inView} motion={motion} />
}

/** SPACES (08 §4.4): every space with its entries, counted from the same snapshot columns as the
 *  views (D-061), largest first, in its fixed colour; "Not in a space" last, hollow and grey. Before
 *  the snapshot has arrived the one row counts what is in view. */
function SpacesList({ inView }: { inView: string }): ReactElement {
  const meta = useViz((st) => st.meta)
  const counts = useViz((st) => st.spaceCounts)
  const spaces = meta?.spaces ?? []
  if (counts.length !== spaces.length + 1)
    return (
      <div className={s.spaceRow} title="Entries not yet sorted into a space">
        <span className={s.dotHollow} />
        <span className={s.spaceName}>Not in a space</span>
        <span className={s.spaceNums}>
          <SpacesCount inView={inView} />
        </span>
      </div>
    )
  const rows = spaces
    .map((sp, k) => ({ k, name: sp.name, n: counts[k] ?? 0 }))
    .filter((r) => r.n > 0)
    .sort((a, b) => b.n - a.n || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))
  const shown = rows.slice(0, 6)
  const more = rows.slice(6).reduce((a, r) => a + r.n, 0)
  const unsorted = counts[spaces.length] ?? 0
  return (
    <>
      {shown.map((r) => (
        <div key={r.k} className={s.spaceRow}>
          <span className={s.dotFull} style={{ background: cssColour(slot(r.k)) }} />
          <span className={s.spaceName}>{r.name}</span>
          <span className={s.spaceNums}>{sentenceCount(r.n)}</span>
        </div>
      ))}
      {more > 0 ? (
        <div className={s.spaceRow}>
          <span />
          <span className={`${s.spaceName} ${s.dim}`}>{`${String(rows.length - 6)} more`}</span>
          <span className={s.spaceNums}>{sentenceCount(more)}</span>
        </div>
      ) : null}
      {unsorted > 0 || shown.length === 0 ? (
        <div className={s.spaceRow} title="Entries not yet sorted into a space">
          <span className={s.dotHollow} />
          <span className={`${s.spaceName} ${s.dim}`}>Not in a space</span>
          <span className={s.spaceNums}>{sentenceCount(unsorted)}</span>
        </div>
      ) : null}
    </>
  )
}

export function Lens({
  who,
  setWho,
  inView,
}: {
  who: Who
  setWho: (w: Who) => void
  inView: string
}): ReactElement {
  // kept with the canvas state: a window opened again finds the lens the way it was left (20 §3.1)
  const { collapsed, closed } = useViz((st) => st.lens)
  const setLens = useViz((st) => st.setLens)
  const setCollapsed = (v: boolean): void => {
    setLens({ collapsed: v })
  }
  const setClosed = (v: boolean): void => {
    setLens({ closed: v })
  }
  const form = useViz((st) => st.form)
  const setForm = useViz((st) => st.setForm)
  const spec = useViz((st) => st.spec)
  const setSpec = useViz((st) => st.setSpec)
  const meta = useViz((st) => st.meta)
  const sentenceForm = useViz((st) => st.sentenceForm)
  const anchors = useViz((st) => st.anchors)
  const motion = useViz((st) => st.motion)
  const [exportMenu, setExportMenu] = useState(0)
  if (closed) {
    return (
      <button
        className={s.lensTab}
        aria-label="Open lens"
        onClick={() => {
          setClosed(false)
        }}
      >
        lens
      </button>
    )
  }
  const groupList = anchors.filter((a) => a.kind !== 'branch')
  // "Export counts": the groups this form shows, as the service writes them into exports/ (08 §5.1)
  const countRows = (): string[][] => [
    ['group', 'entries'],
    ...groupList.map((a) => [a.label, String(a.count)]),
  ]
  return (
    <section
      className={`${s.lens} ${collapsed ? s.lensCollapsed : ''}`}
      aria-label="lens"
      data-label-block=""
      data-boot-scramble="420"
    >
      <div className={s.lensHead}>
        <span>lens</span>
        <button
          aria-label={collapsed ? 'Expand' : 'Collapse'}
          aria-expanded={!collapsed}
          title={collapsed ? 'Expand' : 'Collapse'}
          onClick={() => {
            setCollapsed(!collapsed)
          }}
        >
          <Icon name={collapsed ? 'chevronDown' : 'collapse'} />
        </button>
        <button
          aria-label="Close lens"
          title="Close"
          onClick={() => {
            setClosed(true)
          }}
        >
          <Icon name="close" />
        </button>
      </div>
      <div className={s.lensBody}>
        <div className={s.lensSection}>
          <div className="label">Arrangement</div>
          {/* the slider waits for embeddings (none are made in this version); its title says so, the
              panel does not print "needs embeddings · 0 / n" at the person (D-119) */}
          <div
            className={s.slider}
            aria-disabled="true"
            title="From real structure to meaning. Turns on once CORTEX has read your entries for meaning."
          >
            <span>Anatomy</span>
            <i>
              <b />
            </i>
            <span>lens</span>
          </div>
          <Seg
            label="Order"
            value={spec.order}
            options={['oldest', 'newest', 'size'] as const}
            names={(o) => (o === 'oldest' ? 'Oldest first' : o === 'newest' ? 'Newest' : 'Size')}
            onChange={(o) => {
              setSpec({ order: o })
            }}
          />
        </div>
        <div className={s.lensSection}>
          <div className="label">Form</div>
          {FORM_ROWS.map((row) => (
            <Seg
              key={row.join()}
              label="Form"
              value={form}
              options={row}
              names={cap}
              onChange={(f) => {
                setForm(f)
              }}
            />
          ))}
          <Seg
            label="Dimensions"
            value={spec.dims}
            options={[2, 3] as const}
            names={(d) => `${String(d)}D`}
            onChange={(d) => {
              setSpec({ dims: d })
            }}
          />
        </div>
        <div className={s.lensSection}>
          <div className={s.question}>
            <Scramble text={QUESTIONS[sentenceForm]} motion={motion} />
          </div>
          <div className={s.answer}>
            <Answer />
          </div>
        </div>
        <div className={s.toggles}>
          <button
            aria-pressed={spec.counts}
            onClick={() => {
              setSpec({ counts: !spec.counts })
            }}
          >
            Counts
          </button>
          <button disabled title="Links appear when notes cite their sources">
            Links
          </button>
          <button disabled title="Scatter arrives with the answers">
            Scatter
          </button>
        </div>
        <Fold title="Answers" sub="Forms that answer a question">
          {ANSWER_ROWS.map((row) => (
            <div key={row.join()} className={s.seg} role="group" aria-label="Answers">
              {row.map((a) => {
                const f = a.toLowerCase()
                return isAnswerA(f) || isAnswerB(f) ? (
                  <button
                    key={a}
                    title={QUESTIONS[f]}
                    aria-pressed={form === f}
                    onClick={() => {
                      setForm(f)
                    }}
                  >
                    {a}
                  </button>
                ) : (
                  <button key={a} disabled title={`${a} arrives in the next phase`}>
                    {a}
                  </button>
                )
              })}
            </div>
          ))}
          {/* the Range views of spec 19 (fields of knowledge, bridges, transfers, lineage) */}
          {[RANGE_FORMS.slice(0, 3), RANGE_FORMS.slice(3)].map((row) => (
            <Seg
              key={row.join()}
              label="Range answers"
              value={form}
              options={row}
              names={(f) => RANGE_LABELS[f as keyof typeof RANGE_LABELS]}
              onChange={(f) => {
                setForm(f)
              }}
            />
          ))}
          {isRange(form) ? <RangePalette /> : null}
          {/* the phase-8 views: the Lab's search, the model scoreboard, the session spectrum (D-065) */}
          {[LAB_FORMS.slice(0, 2), LAB_FORMS.slice(2)].map((row) => (
            <Seg
              key={row.join()}
              label="Lab answers"
              value={form}
              options={row}
              names={(f) => LAB_LABELS[f as keyof typeof LAB_LABELS]}
              onChange={(f) => {
                setForm(f)
              }}
            />
          ))}
          <AnswerOptions />
        </Fold>
        <Fold title="Axes">
          <Pick<GroupBy>
            label="Clusters by"
            value={spec.groupBy}
            options={[
              ['space', 'Space'],
              ['project', 'Project'],
              ['source', 'Source'],
              ['speaker', 'Speaker'],
              ['kind', 'Kind'],
              ['field', 'Field'],
            ]}
            onChange={(g) => {
              setSpec({ groupBy: g })
            }}
          />
          {meta !== null && meta.spaces.length === 0 ? (
            <div className={s.lensHint}>No spaces yet: Space groups by project.</div>
          ) : null}
          {form === 'clock' ? (
            <Pick<'hour' | 'weekday' | 'month'>
              label="Around"
              value={spec.around ?? 'hour'}
              options={[
                ['hour', 'Hour of the day'],
                ['weekday', 'Weekday'],
                ['month', 'Month'],
              ]}
              onChange={(a) => {
                setSpec({ around: a })
              }}
            />
          ) : null}
        </Fold>
        <Fold title="What shows" force={spec.colorBy === 'knowledge'}>
          <Pick<ColorBy>
            label="Colour"
            value={spec.colorBy}
            options={[
              ['default', 'Form'],
              ['none', 'None'],
              ['space', 'Space'],
              ['folder', 'Folder'],
              ['kind', 'Kind'],
              ['speaker', 'Speaker'],
              ['age', 'Age'],
              ['field', 'Field'],
              ['knowledge', 'Knowledge'],
            ]}
            onChange={(c) => {
              setSpec({ colorBy: c })
            }}
          />
          {spec.colorBy === 'knowledge' ? <KnowledgeLegend /> : null}
          {/* the label above, the three choices on the full width: "Machine" is never cut (L2) */}
          <div className={s.pickStack}>
            <span className={s.pickLabel}>Words</span>
            <Seg
              label="Whose words"
              value={who}
              options={['all', 'human', 'machine'] as const}
              names={(w) => (w === 'all' ? 'All' : w === 'human' ? 'Yours' : 'Machine')}
              onChange={setWho}
            />
          </div>
        </Fold>
        <Fold title="Merge and fold">
          <div className={s.foldList}>
            {groupList.slice(0, 12).map((a) => (
              <div key={a.key} className={s.foldRow}>
                <span>{a.label}</span>
                <em>{compactCount(a.count)}</em>
              </div>
            ))}
            {groupList.length === 0 ? <div className={s.lensHint}>This form has no groups.</div> : null}
          </div>
          <div className={s.lensHint}>Merging groups arrives with folders.</div>
          <Pick
            label="Largest"
            value={String(spec.largest)}
            options={[
              ['0', 'all'],
              ['5', '5'],
              ['10', '10'],
              ['20', '20'],
            ]}
            onChange={(v) => {
              setSpec({ largest: Number(v) })
            }}
          />
        </Fold>
        <Fold title="Saved tables">
          <LensSavedTables
            onExport={() => {
              setExportMenu((n) => n + 1)
            }}
          />
        </Fold>
        <LensExports name={`${form} counts`} rows={countRows} menuSignal={exportMenu} />
      </div>
      <div className={s.spaces} data-boot-scramble="600">
        <div className={s.spacesHead}>
          <span className="label">Spaces</span>
          <span className={`label ${s.dim}`}>Entries</span>
        </div>
        <SpacesList inView={inView} />
      </div>
    </section>
  )
}

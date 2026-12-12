// The table builder panel (08 §5.15): it replaces the lens in Numbers (same size, head "table builder").
// START FROM, AXES, SHOW OR HIDE, WHAT SHOWS (the third property as a filter), FORM, then MERGE AND FOLD,
// SAVED TABLES and Export as in the lens (§5.1).
import { useEffect, useState, type ReactElement, type ReactNode } from 'react'
import { Icon } from '../design/icons'
import { compactCount, sentenceCount } from '../lib/format'
import { Exports } from './Exports'
import {
  DIM_LABEL,
  DIMS,
  FORM_LABEL,
  setDim,
  swap,
  TEMPLATES,
  tableTitle,
  TIME_DIMS,
  type Axis,
  type Dim,
  type Form,
  type Order,
  type Value1,
} from './model'
import { onScreen, pngOf, svgOf, type PictureKind } from './picture'
import { SavedTables } from './SavedTables'
import { exportPicture, useTables } from './store'
import shell from '../shell/shell.module.css'
import s from './tables.module.css'

/** A count in the panel's lists: with thousands separators ("21,491", critic 5A item 11); past
 *  100,000 the short form, so a row never outgrows the panel. */
export function listCount(n: number): string {
  return Number.isFinite(n) && n < 100_000 ? sentenceCount(Math.round(n)) : compactCount(n)
}

function Fold({
  title,
  open: initial = true,
  children,
}: {
  title: string
  open?: boolean
  children: ReactNode
}): ReactElement {
  const [open, setOpen] = useState(initial)
  return (
    <div className={shell.lensFold}>
      <button
        className={`${shell.foldHead} label`}
        aria-expanded={open}
        onClick={() => {
          setOpen(!open)
        }}
      >
        <span className={shell.sectionTitle}>{title}</span>
        <span className={open ? undefined : shell.chevClosed}>
          <Icon name={open ? 'chevronDown' : 'chevronRight'} size={12} />
        </span>
      </button>
      {open ? <div className={shell.foldBody}>{children}</div> : null}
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
    <label className={shell.pickRow}>
      <span className={shell.pickLabel}>{label}</span>
      <select
        className={shell.pick}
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

function Seg<T extends string>({
  label,
  value,
  options,
  names,
  onChange,
}: {
  label: string
  value: T | null
  options: readonly T[]
  names: (v: T) => string
  onChange: (v: T) => void
}): ReactElement {
  return (
    <div className={shell.seg} role="group" aria-label={label}>
      {options.map((o) => (
        <button
          key={o}
          aria-pressed={value === o}
          onClick={() => {
            onChange(o)
          }}
        >
          {names(o)}
        </button>
      ))}
    </div>
  )
}

/** A checkbox row (08 §3.29): the whole row is the control, `Space` switches it. */
function Check({
  checked,
  label,
  count,
  onToggle,
}: {
  checked: boolean
  label: string
  count?: number
  onToggle: () => void
}): ReactElement {
  return (
    <button className={s.check} role="checkbox" aria-checked={checked} onClick={onToggle} title={label}>
      <span className={s.box} />
      <span>{label}</span>
      {count !== undefined ? <em>{listCount(count)}</em> : null}
    </button>
  )
}

const ORDERS: readonly (readonly [Order, string])[] = [
  ['date', 'Date'],
  ['count', 'Count'],
  ['name', 'Name'],
]
const DIM_OPTIONS = DIMS.map((d) => [d, DIM_LABEL[d]] as const)

/** "months", "groups", … for the hint of MERGE AND FOLD (08 §5.1 item 8). */
function plural(d: Dim | null): string {
  if (d === null) return 'groups'
  if (TIME_DIMS.has(d)) return `${d}s`
  return 'groups'
}

function orderOf(a: Axis): Order {
  return a.order ?? (TIME_DIMS.has(a.dim) ? 'date' : 'count')
}

export function Panel(): ReactElement {
  const config = useTables((st) => st.config)
  const setConfig = useTables((st) => st.setConfig)
  const form = useTables((st) => st.form)
  const setForm = useTables((st) => st.setForm)
  const scale = useTables((st) => st.scale)
  const setScale = useTables((st) => st.setScale)
  const smoothing = useTables((st) => st.smoothing)
  const setSmoothing = useTables((st) => st.setSmoothing)
  const side = useTables((st) => st.side)
  const setSide = useTables((st) => st.setSide)
  const chosen = useTables((st) => st.chosen)
  const toggleChosen = useTables((st) => st.toggleChosen)
  const table = useTables((st) => st.table)
  const filterValues = useTables((st) => st.filterValues)
  const loadFilterValues = useTables((st) => st.loadFilterValues)
  const openSaved = useTables((st) => st.open)
  const exportCsv = useTables((st) => st.exportCsv)
  const [exportsOpen, setExportsOpen] = useState(0)

  const filterDim = config.filter?.dim ?? null
  useEffect(() => {
    if (filterDim !== null) void loadFilterValues(filterDim)
  }, [filterDim, loadFilterValues])

  const axis: Axis | null = side === 'across' ? config.across : (config.down ?? null)
  const out = table === null ? null : side === 'across' ? table.across : table.down
  const setAxis = (a: Axis): void => {
    setConfig(side === 'across' ? { ...config, across: a } : { ...config, down: a })
  }
  const shownAndHidden: Value1[] = out === null ? [] : [...out.values, ...out.hidden]
  const hidden = new Set(axis?.hide ?? [])

  const picture = async (kind: PictureKind) => {
    const now = onScreen.current
    if (now === null) throw new Error('Nothing to export yet.')
    const name = tableTitle(config)
    if (kind === 'svg') return exportPicture(name, 'svg', new Blob([svgOf(now)], { type: 'image/svg+xml' }))
    return exportPicture(name, 'png', await pngOf(now, 2, kind === 'png-transparent'))
  }

  const pickDown = (v: string): void => {
    if (v === 'none') setConfig({ ...config, down: null })
    else setConfig(setDim(config, 'down', v as Dim))
  }

  return (
    <section className={shell.lens} aria-label="table builder" data-label-block="">
      <div className={shell.lensHead}>
        <span>table builder</span>
      </div>
      <div className={shell.lensBody}>
        <Fold title="Start from">
          {TEMPLATES.map((t) => (
            <button
              key={t.name}
              className={s.template}
              onClick={() => {
                setConfig(t.config)
                setForm(t.form)
              }}
            >
              {t.name}
            </button>
          ))}
        </Fold>
        <Fold title="Axes">
          <Pick<Dim>
            label="Across"
            value={config.across.dim}
            options={DIM_OPTIONS}
            onChange={(d) => {
              setConfig(setDim(config, 'across', d))
            }}
          />
          <Pick<Order>
            label="Order"
            value={orderOf(config.across)}
            options={ORDERS}
            onChange={(o) => {
              setConfig({ ...config, across: { ...config.across, order: o } })
            }}
          />
          <Pick<string>
            label="Down"
            value={config.down?.dim ?? 'none'}
            options={[['none', 'Nothing'], ...DIM_OPTIONS]}
            onChange={pickDown}
          />
          {config.down !== null && config.down !== undefined ? (
            <Pick<Order>
              label="Order"
              value={orderOf(config.down)}
              options={ORDERS}
              onChange={(o) => {
                const d = config.down
                if (d !== null && d !== undefined) setConfig({ ...config, down: { ...d, order: o } })
              }}
            />
          ) : null}
          <button
            className={shell.ghost}
            disabled={config.down === null || config.down === undefined}
            onClick={() => {
              setConfig(swap(config))
            }}
          >
            Swap across and down
          </button>
        </Fold>
        <Fold title="Show or hide">
          <Seg<'across' | 'down'>
            label="Show or hide"
            value={side}
            options={['across', 'down']}
            names={(v) => (v === 'across' ? 'Columns' : 'Rows')}
            onChange={setSide}
          />
          <div className={s.list}>
            {axis === null ? <div className={shell.lensHint}>No rows: choose what goes down.</div> : null}
            {axis !== null
              ? shownAndHidden.map((v) => (
                  <Check
                    key={v.key}
                    checked={!hidden.has(v.key)}
                    label={v.label}
                    count={v.count}
                    onToggle={() => {
                      const h = hidden.has(v.key)
                        ? [...hidden].filter((k) => k !== v.key)
                        : [...hidden, v.key]
                      setAxis({ ...axis, hide: h })
                    }}
                  />
                ))
              : null}
          </div>
          {axis !== null && hidden.size > 0 ? (
            <button
              className={shell.ghost}
              onClick={() => {
                setAxis({ ...axis, hide: [] })
              }}
            >
              Show all
            </button>
          ) : null}
        </Fold>
        <Fold title="What shows">
          <Pick<string>
            label="Filter"
            value={filterDim ?? 'none'}
            options={[['none', 'Nothing'], ...DIM_OPTIONS]}
            onChange={(v) => {
              setConfig({ ...config, filter: v === 'none' ? null : { dim: v as Dim, keys: [] } })
            }}
          />
          {config.filter !== null && config.filter !== undefined ? (
            <>
              <div className={s.list}>
                {filterValues.map((v) => {
                  const f = config.filter
                  const on = f?.keys.includes(v.key) ?? false
                  return (
                    <Check
                      key={v.key}
                      checked={on}
                      label={v.label}
                      count={v.count}
                      onToggle={() => {
                        if (f === null || f === undefined) return
                        const keys = on ? f.keys.filter((k) => k !== v.key) : [...f.keys, v.key]
                        setConfig({ ...config, filter: { ...f, keys } })
                      }}
                    />
                  )
                })}
              </div>
              {config.filter.keys.length === 0 ? (
                <div className={shell.lensHint}>Choose the values to count; until then all count.</div>
              ) : null}
            </>
          ) : null}
        </Fold>
        <Fold title="Form">
          {(
            [
              ['table', 'columns', 'bars'],
              ['heatmap', 'waves', 'dots'],
            ] as const
          ).map((row) => (
            <Seg<Form>
              key={row.join()}
              label="Form"
              value={form}
              options={row}
              names={(f) => FORM_LABEL[f]}
              onChange={setForm}
            />
          ))}
          {form === 'waves' ? (
            <>
              <Seg<'linear' | 'log'>
                label="Scale"
                value={scale}
                options={['linear', 'log']}
                names={(v) => (v === 'linear' ? 'Linear' : 'Log')}
                onChange={setScale}
              />
              <label className={shell.pickRow}>
                <span className={shell.pickLabel}>Smoothing</span>
                <input
                  className={s.range}
                  type="range"
                  min={0}
                  max={100}
                  value={Math.round(smoothing * 100)}
                  aria-label="Smoothing"
                  onChange={(e) => {
                    setSmoothing(Number(e.target.value) / 100)
                  }}
                />
              </label>
            </>
          ) : null}
        </Fold>
        <Fold title="Merge and fold" open={false}>
          <div className={s.list}>
            {axis !== null && out !== null
              ? out.values.map((v) =>
                  v.key.startsWith('~') ? (
                    <div key={v.key} className={shell.foldRow}>
                      <span>{v.label}</span>
                      {v.key.startsWith('~m') ? (
                        <button
                          className={shell.ghost}
                          onClick={() => {
                            const i = Number(v.key.slice(2))
                            setAxis({ ...axis, merge: (axis.merge ?? []).filter((_, j) => j !== i) })
                          }}
                        >
                          Split
                        </button>
                      ) : (
                        <em>{listCount(v.count)}</em>
                      )}
                    </div>
                  ) : (
                    <Check
                      key={v.key}
                      checked={chosen.includes(v.key)}
                      label={v.label}
                      count={v.count}
                      onToggle={() => {
                        toggleChosen(v.key)
                      }}
                    />
                  ),
                )
              : null}
          </div>
          <div className={shell.lensHint}>
            Choose two or more of the {plural(axis?.dim ?? null)} above to merge them into one.
          </div>
          {axis !== null && chosen.length >= 2 ? (
            <button
              className={s.primary}
              onClick={() => {
                setAxis({ ...axis, merge: [...(axis.merge ?? []), { keys: chosen }] })
              }}
            >
              Merge {chosen.length}
            </button>
          ) : null}
          {axis !== null ? (
            <Pick<string>
              label="Largest"
              value={String(axis.largest ?? 0)}
              options={[
                ['0', 'all'],
                ['5', '5'],
                ['10', '10'],
                ['20', '20'],
                ['50', '50'],
              ]}
              onChange={(v) => {
                setAxis({ ...axis, largest: Number(v) })
              }}
            />
          ) : null}
        </Fold>
        <Fold title="Saved tables">
          <SavedTables
            open={(t) => {
              openSaved(t)
            }}
            onExport={() => {
              setExportsOpen((n) => n + 1)
            }}
          />
        </Fold>
        <Exports
          menuSignal={exportsOpen}
          where="builder"
          counts={exportCsv}
          picture={picture}
          kinds={['png', 'svg', 'png-transparent']}
        />
      </div>
    </section>
  )
}

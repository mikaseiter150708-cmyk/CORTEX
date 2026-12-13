// VIEW drawer (08 §5.16), opened from the settings icon at the top right of the canvas. Changes act
// live and are saved in `settings.ui.view`; Settings → Appearance holds the same theme and palette.
import { useEffect, type ReactElement } from 'react'
import { Icon } from '../design/icons'
import { Toggle } from '../design/Toggle'
import { useViz } from '../canvas/vizStore'
import { useAnat } from '../canvas/anatomy/anatStore'
import { isTheme, PALETTES, THEMES } from '../design/themes'
import { SavedViews } from './SavedViews'
import s from './shell.module.css'

/** The cut plane of the anatomy (16 §2.5): sagittal, coronal or axial, and where it stands. */
function SectionControls(): ReactElement {
  const section = useAnat((st) => st.section)
  const pos = useAnat((st) => st.sectionPos)
  return (
    <>
      <div className={s.rangeRow}>
        <span>Section</span>
        <Seg
          label="Section"
          value={section}
          options={[
            ['off', 'Off'],
            ['sagittal', 'Sagittal'],
            ['coronal', 'Coronal'],
            ['axial', 'Axial'],
          ]}
          onChange={(a) => {
            useAnat.getState().setSection(a)
          }}
        />
      </div>
      {section !== 'off' ? (
        <Range
          label="Cut at"
          value={pos}
          min={-1}
          max={1}
          step={0.01}
          fmt={(v) => `${v >= 0 ? '+' : ''}${String(Math.round(v * 100))}`}
          onChange={(v) => {
            useAnat.getState().setSectionPos(v)
          }}
        />
      ) : null}
    </>
  )
}

function Strip({ palette }: { palette: string }): ReactElement {
  // colour strip of the palette (08 §3.27): the 12 data colours read from the tokens of that palette
  return (
    <span className={s.strip} data-palette={palette} aria-hidden="true">
      {Array.from({ length: 12 }, (_, i) => (
        <i key={i} style={{ background: `var(--data-${String(i)})` }} />
      ))}
    </span>
  )
}

function Seg<T extends string>({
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
    <div className={s.seg} role="group" aria-label={label}>
      {options.map(([v, n]) => (
        <button
          key={v}
          aria-pressed={value === v}
          onClick={() => {
            onChange(v)
          }}
        >
          {n}
        </button>
      ))}
    </div>
  )
}

function Range({
  label,
  value,
  min,
  max,
  step,
  onChange,
  fmt,
}: {
  label: string
  value: number
  min: number
  max: number
  step: number
  onChange: (v: number) => void
  fmt: (v: number) => string
}): ReactElement {
  return (
    <label className={s.rangeRow}>
      <span>{label}</span>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => {
          onChange(Number(e.target.value))
        }}
      />
      <em>{fmt(value)}</em>
    </label>
  )
}

export function ViewDrawer(): ReactElement | null {
  const open = useViz((st) => st.drawerOpen)
  const setDrawer = useViz((st) => st.setDrawer)
  const view = useViz((st) => st.view)
  const setView = useViz((st) => st.setView)
  const motion = useViz((st) => st.motion)
  const form = useViz((st) => st.form)
  const setForm = useViz((st) => st.setForm)
  const spec = useViz((st) => st.spec)
  const setSpec = useViz((st) => st.setSpec)
  const setMotion = useViz((st) => st.setMotion)

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === 'Escape' && useViz.getState().drawerOpen) setDrawer(false)
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [setDrawer])

  if (!open) return null
  const pct = (v: number): string => `${String(Math.round(v * 100))}%`
  return (
    <aside className={s.drawer} aria-label="View" data-label-block="">
      <div className={s.drawerHead}>
        <span className="label">View</span>
        <button
          aria-label="Close view settings"
          title="Close"
          onClick={() => {
            setDrawer(false)
          }}
        >
          <Icon name="close" />
        </button>
      </div>
      <div className={s.drawerBody}>
        <div className={s.drawerSection}>
          <div className="label">Appearance</div>
          <label className={s.rangeRow}>
            <span>Colour theme</span>
            <select
              className={s.pick}
              value={view.followSystem ? 'system' : view.theme}
              onChange={(ev) => {
                const t = ev.target.value
                if (t === 'system') setView({ followSystem: true })
                else if (isTheme(t)) setView({ theme: t, followSystem: false })
              }}
            >
              {THEMES.map((t) => (
                <option key={t.key} value={t.key}>
                  {t.name}
                </option>
              ))}
              <option value="system">Follow system</option>
            </select>
          </label>
        </div>
        <div className={s.drawerSection}>
          <div className="label">Data colours</div>
          <div role="listbox" aria-label="Data colours">
            {PALETTES.map((p) => (
              <button
                key={p.key}
                role="option"
                aria-selected={view.palette === p.key}
                className={s.paletteRow}
                onClick={() => {
                  setView({ palette: p.key })
                }}
              >
                <span>{p.name}</span>
                <Strip palette={p.key} />
              </button>
            ))}
          </div>
        </div>
        <div className={s.drawerSection}>
          <div className="label">Form</div>
          <Range
            label="Anatomy ↔ Layout"
            value={form === 'anatomy' ? 0 : view.layoutMix}
            min={0}
            max={1}
            step={0.01}
            fmt={(v) =>
              form === 'anatomy' ? 'Anatomy' : v < 0.02 ? 'Anatomy' : v > 0.98 ? 'Layout' : pct(v)
            }
            onChange={(v) => {
              setView({ layoutMix: v })
            }}
          />
          <label className={s.rangeRow}>
            <span>Order</span>
            <select
              className={s.pick}
              value={spec.order}
              onChange={(ev) => {
                const o = ev.target.value
                if (o === 'oldest' || o === 'newest' || o === 'size') setSpec({ order: o })
              }}
            >
              <option value="oldest">Oldest first</option>
              <option value="newest">Newest</option>
              <option value="size">Size</option>
            </select>
          </label>
          <Toggle
            label="Notes"
            checked={false}
            disabled
            hint="Notes arrive when CORTEX reads your record"
            onChange={() => undefined}
          />
          <Toggle
            label="Table builder"
            checked={false}
            disabled
            hint="The table builder arrives with the answers"
            onChange={() => undefined}
          />
        </div>
        <div className={s.drawerSection}>
          <div className="label">Groups</div>
          <label className={s.rangeRow}>
            <span>Group by</span>
            <select
              className={s.pick}
              value={spec.groupBy}
              onChange={(ev) => {
                const g = ev.target.value
                if (g === 'space' || g === 'project' || g === 'source' || g === 'kind' || g === 'speaker')
                  setSpec({ groupBy: g })
              }}
            >
              <option value="space">Space</option>
              <option value="project">Project</option>
              <option value="source">Source</option>
              <option value="kind">Kind</option>
              <option value="speaker">Speaker</option>
            </select>
          </label>
          <label className={s.rangeRow}>
            <span>Layout</span>
            <select
              className={s.pick}
              value={
                (['spheres', 'shells', 'clusters', 'grid'] as const).find((f) => f === form) ?? 'clusters'
              }
              onChange={(ev) => {
                const f = ev.target.value
                if (f === 'spheres' || f === 'shells' || f === 'clusters' || f === 'grid') setForm(f)
              }}
            >
              <option value="spheres">Spheres</option>
              <option value="shells">Shells</option>
              <option value="clusters">Clusters</option>
              <option value="grid">Grid</option>
            </select>
          </label>
          <Toggle
            label="Hide unsorted"
            checked={view.hideUnsorted}
            hint="Entries in no space and no project"
            onChange={(v) => {
              setView({ hideUnsorted: v })
            }}
          />
        </div>
        <div className={s.drawerSection}>
          <div className="label">Motion</div>
          <Seg
            label="Motion"
            value={motion}
            options={[
              ['full', 'Full'],
              ['calm', 'Calm'],
              ['off', 'Off'],
            ]}
            onChange={setMotion}
          />
          <div className={s.rangeRow}>
            <span title="The points keep travelling along their form">Flow</span>
            <Seg
              label="Flow"
              value={view.flow}
              options={[
                ['off', 'Off'],
                ['gentle', 'Gentle'],
                ['strong', 'Strong'],
              ]}
              onChange={(f) => {
                setView({ flow: f })
              }}
            />
          </div>
          <Toggle
            label="Trails"
            checked={view.trails}
            disabled={view.flow !== 'strong' || motion !== 'full'}
            hint="With Flow Strong, the travelling points leave fading trails"
            onChange={(v) => {
              setView({ trails: v })
            }}
          />
          <Toggle
            label="Turning"
            checked={view.turning}
            onChange={(v) => {
              setView({ turning: v })
            }}
          />
          <Range
            label="Speed"
            value={view.speed}
            min={0}
            max={2}
            step={0.05}
            fmt={pct}
            onChange={(v) => {
              setView({ speed: v })
            }}
          />
          <div className={s.rangeRow}>
            <span>Magnetism</span>
            <Seg
              label="Magnetism"
              value={view.magnet}
              options={[
                ['repel', 'Repel'],
                ['attract', 'Attract'],
                ['off', 'Off'],
              ]}
              onChange={(m) => {
                setView({ magnet: m })
              }}
            />
          </div>
        </div>
        <SavedViews />
        <div className={s.drawerSection}>
          <div className="label">Drawn</div>
          <Range
            label="Structure ↔ Data"
            value={view.tissueMind}
            min={0}
            max={1}
            step={0.01}
            fmt={(v) => (v < 0.02 ? 'Structure' : v > 0.98 ? 'Data' : pct(v))}
            onChange={(v) => {
              setView({ tissueMind: v })
            }}
          />
          <Range
            label="Brain outline"
            value={view.outline}
            min={0}
            max={1}
            step={0.01}
            fmt={pct}
            onChange={(v) => {
              setView({ outline: v })
            }}
          />
          <SectionControls />
          <Range
            label="Point size"
            value={view.pointSize}
            min={0.25}
            max={3}
            step={0.05}
            fmt={pct}
            onChange={(v) => {
              setView({ pointSize: v })
            }}
          />
          <Range
            label="Glow"
            value={view.glow}
            min={0}
            max={2}
            step={0.05}
            fmt={pct}
            onChange={(v) => {
              setView({ glow: v })
            }}
          />
          <Toggle
            label="Links"
            checked={false}
            disabled
            hint="Links arrive when CORTEX connects your entries"
            onChange={() => undefined}
          />
          <div className={s.rangeRow}>
            <span>Labels</span>
            <Seg
              label="Labels"
              value={view.labels}
              options={[
                ['many', 'Many'],
                ['few', 'Few'],
                ['none', 'None'],
              ]}
              onChange={(l) => {
                setView({ labels: l })
              }}
            />
          </div>
          <Toggle
            label="Film grain"
            checked={view.grain}
            onChange={(v) => {
              setView({ grain: v })
            }}
          />
          <Toggle
            label="Performance mode"
            checked={view.performance}
            hint="Less glow and depth of field, the same frame rate"
            onChange={(v) => {
              setView({ performance: v })
            }}
          />
          <Toggle
            label="Sound"
            checked={false}
            disabled
            hint="Sound arrives in a later phase"
            onChange={() => undefined}
          />
        </div>
        {/* About (spec 16 §2.2, test 8): where the brain's form comes from, and its licence */}
        <div className={s.drawerSection}>
          <div className="label">About</div>
          <p className={`${s.aboutText} selectable`}>
            The brain's form is derived from the Z-Anatomy models, licensed CC BY-SA 4.0
            (creativecommons.org/licenses/by-sa/4.0). Source: github.com/LluisV/Z-Anatomy. The models were
            selected, reduced and sampled into points; the derived files carry the same licence
            (assets/anatomy/LICENSE). CORTEX shows the form only; it makes no statement about health.
          </p>
        </div>
      </div>
    </aside>
  )
}

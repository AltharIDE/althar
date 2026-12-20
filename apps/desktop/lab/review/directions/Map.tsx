import { Segmented } from '@althar/ui/primitives'
import { useEffect, useRef, useState } from 'react'

import type { DirectionProps } from '../LabReview.tsx'
import { Hunk, inlineCode } from '../parts/Hunk.tsx'
import { startAt } from '../state.ts'
import { CHAPTERS, EDGES, type Edge, hunksOfFiles, LAYERS, MODULES, type Module, type Moved } from '../story.ts'
import s from './Map.module.css'

/*
 * B · The map. The change drawn over the project's architecture: the
 * modules it touches in their layers (window, contract, runtime, code
 * hosts, database), each marked new, changed or as it was, and the ties
 * between them, those it adds and those it takes out. Before and After draw
 * each side alone. The reading order is numbered on the map; J and K go
 * along it. A module picked opens under the map: where it sits, what ties
 * it gained and lost, and its hunks.
 */

type Side = 'before' | 'change' | 'after'

const WIDTH = 1160
const HEIGHT = 462
const H = 40

const widthOf = (one: Module) => one.w ?? 150
const byId = new Map(MODULES.map((one) => [one.id, one]))
const chapterOf = (one: Module) => (one.chapter === undefined ? -1 : CHAPTERS.findIndex((chapter) => chapter.id === one.chapter))

/** The modules in the order they are read: by chapter, then left to right. */
const ORDER = MODULES.filter((one) => one.chapter !== undefined).toSorted((a, b) => chapterOf(a) - chapterOf(b) || a.y - b.y || a.x - b.x)

/** Where a line from a module's centre toward a point leaves its box. */
const edgeOf = (one: Module, toward: readonly [number, number]): readonly [number, number] => {
  const dx = toward[0] - one.x
  const dy = toward[1] - one.y
  const t = Math.min(dx === 0 ? Infinity : widthOf(one) / 2 / Math.abs(dx), dy === 0 ? Infinity : H / 2 / Math.abs(dy))
  return [one.x + dx * t, one.y + dy * t]
}

const shows = (moved: Moved, side: Side) => side === 'change' || (side === 'before' ? moved !== 'added' : moved !== 'removed')

export function MapView({ keys }: DirectionProps) {
  const [side, setSide] = useState<Side>('change')
  const [on, setOn] = useState(startAt('watcher'))
  const [hover, setHover] = useState<string | null>(null)
  const detail = useRef<HTMLDivElement>(null)
  const pick = (id: string) => {
    setOn(id)
    detail.current?.scrollTo({ top: 0 })
  }
  keys.current = (event) => {
    const at = ORDER.findIndex((one) => one.id === on)
    const by = event.key === 'j' ? 1 : event.key === 'k' ? -1 : 0
    if (by === 0) return false
    const next = ORDER[at + by] ?? (at === -1 ? ORDER[0] : undefined)
    if (next !== undefined) pick(next.id)
    return true
  }
  useEffect(() => {
    detail.current?.scrollTo({ top: 0 })
  }, [on])
  const focus = hover
  const touches = (edge: Edge) => edge.from === focus || edge.to === focus
  const module = byId.get(on)

  return (
    <div className={s.view}>
      <div className={s.mapArea}>
        <div className={s.tools}>
          <Segmented<Side>
            label="Show"
            value={side}
            onChange={setSide}
            options={[
              { value: 'before', label: 'Before' },
              { value: 'change', label: 'The change' },
              { value: 'after', label: 'After' },
            ]}
          />
          {side === 'change' && (
            <span className={s.legend}>
              <span className={s.key} data-moved="added">
                New
              </span>
              <span className={s.key} data-moved="changed">
                Changed
              </span>
              <span className={s.line} data-moved="added">
                Tie added
              </span>
              <span className={s.line} data-moved="removed">
                Tie taken out
              </span>
            </span>
          )}
          <span className={s.order}>Numbers are the order to read it in</span>
        </div>
        <svg
          className={s.map}
          viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
          preserveAspectRatio="xMidYMid meet"
          role="img"
          aria-label="The modules the change touches, and their ties"
        >
          <defs>
            {(['added', 'removed', 'same'] as const).map((moved) => (
              <marker
                key={moved}
                id={`arrow-${moved}`}
                viewBox="0 0 10 10"
                refX="9"
                refY="5"
                markerWidth="7"
                markerHeight="7"
                orient="auto-start-reverse"
              >
                <path d="M 0 1 L 9 5 L 0 9 z" className={s.head} data-moved={moved} />
              </marker>
            ))}
          </defs>
          {LAYERS.map((layer, index) => (
            <g key={layer.id}>
              {index > 0 && <line x1={0} x2={WIDTH} y1={layer.y} y2={layer.y} className={s.band} />}
              <text x={10} y={layer.y + 18} className={s.layer}>
                {layer.name}
              </text>
            </g>
          ))}
          {EDGES.map((edge) => {
            const from = byId.get(edge.from)
            const to = byId.get(edge.to)
            if (from === undefined || to === undefined) return null
            const visible = shows(edge.moved, side) && shows(from.moved, side) && shows(to.moved, side)
            const first = edge.via?.[0] ?? ([to.x, to.y] as const)
            const last = edge.via?.at(-1) ?? ([from.x, from.y] as const)
            const start = edgeOf(from, first)
            const end = edgeOf(to, last)
            const points = [start, ...(edge.via ?? []), end]
            const label = edge.label ?? ([(start[0] + end[0]) / 2, (start[1] + end[1]) / 2] as const)
            const moved = side === 'change' ? edge.moved : 'same'
            return (
              <g
                key={`${edge.from}-${edge.to}`}
                className={s.edge}
                data-moved={moved}
                data-hidden={!visible || undefined}
                data-dim={(focus !== null && !touches(edge)) || undefined}
              >
                <polyline
                  points={points.map((point) => point.join(',')).join(' ')}
                  markerEnd={`url(#arrow-${moved === 'changed' ? 'same' : moved})`}
                />
                {edge.says !== '' && side === 'change' && edge.moved !== 'same' && (
                  <text x={label[0]} y={label[1] + 3.5} textAnchor="middle" className={s.says}>
                    {edge.says}
                  </text>
                )}
              </g>
            )
          })}
          {MODULES.map((one) => {
            const w = widthOf(one)
            const n = chapterOf(one)
            const visible = shows(one.moved === 'added' ? 'added' : 'same', side)
            return (
              <g
                key={one.id}
                className={s.node}
                data-moved={side === 'change' ? one.moved : 'same'}
                data-on={one.id === on || undefined}
                data-hidden={!visible || undefined}
                data-dim={
                  (hover !== null &&
                    hover !== one.id &&
                    !EDGES.some((edge) => (edge.from === hover && edge.to === one.id) || (edge.to === hover && edge.from === one.id))) ||
                  undefined
                }
                tabIndex={visible ? 0 : -1}
                role="button"
                aria-label={one.name}
                onClick={() => pick(one.id)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' || event.key === ' ') {
                    event.preventDefault()
                    pick(one.id)
                  }
                }}
                onMouseEnter={() => setHover(one.id)}
                onMouseLeave={() => setHover(null)}
              >
                <rect x={one.x - w / 2} y={one.y - H / 2} width={w} height={H} rx={8} />
                <text x={one.x} y={one.y - 2} textAnchor="middle" className={s.name}>
                  {one.name}
                </text>
                <text x={one.x} y={one.y + 12} textAnchor="middle" className={s.where}>
                  {one.where}
                </text>
                {n >= 0 && CHAPTERS[n]?.generated !== true && side === 'change' && (
                  <g className={s.badge}>
                    <circle cx={one.x - w / 2 + 2} cy={one.y - H / 2 + 2} r={9} />
                    <text x={one.x - w / 2 + 2} y={one.y - H / 2 + 5.5} textAnchor="middle">
                      {n + 1}
                    </text>
                  </g>
                )}
              </g>
            )
          })}
        </svg>
      </div>
      <div className={s.detail} ref={detail}>
        {module !== undefined && <Detail module={module} onPick={pick} />}
      </div>
    </div>
  )
}

const MOVED_WORD: Record<Moved, string> = { added: 'New', changed: 'Changed', same: 'As it was', removed: 'Taken out' }

function Detail({ module, onPick }: { module: Module; onPick: (id: string) => void }) {
  const n = chapterOf(module)
  const chapter = CHAPTERS[n]
  const ties = EDGES.filter((edge) => (edge.from === module.id || edge.to === module.id) && edge.moved !== 'same')
  const hunks = hunksOfFiles(module.files)
  return (
    <article className={s.column}>
      <header className={s.detailHead}>
        <div className={s.nameRow}>
          {n >= 0 && <span className={s.n}>{n + 1}</span>}
          <h2 className={s.title}>{module.name}</h2>
          <span className={s.whereBig}>{module.where}</span>
          <span className={s.moved} data-moved={module.moved}>
            {MOVED_WORD[module.moved]}
          </span>
        </div>
        {module.note !== undefined && <p className={s.why}>{module.note}</p>}
        {chapter !== undefined && module.note === undefined && <p className={s.why}>{inlineCode(chapter.why)}</p>}
        {ties.length > 0 && (
          <ul className={s.ties}>
            {ties.map((edge) => {
              const other = byId.get(edge.from === module.id ? edge.to : edge.from)
              return (
                <li key={`${edge.from}-${edge.to}`} data-moved={edge.moved}>
                  <span className={s.tieMark}>{edge.moved === 'added' ? '+' : '−'}</span>
                  <span>{edge.from === module.id ? 'To' : 'From'}</span>
                  <button type="button" className={s.tieTo} onClick={() => other !== undefined && onPick(other.id)}>
                    {other?.name}
                  </button>
                  <span className={s.tieSays}>{edge.says}</span>
                </li>
              )
            })}
          </ul>
        )}
      </header>
      <div className={s.hunks}>
        {hunks.map((id, index) => {
          const previous = hunks[index - 1]
          const same = previous !== undefined && previous.split('#')[0] === id.split('#')[0]
          return <Hunk key={id} excerpt={{ hunk: id }} showPath={!same} folded={id.includes('schema') || id.includes('measures')} />
        })}
      </div>
    </article>
  )
}

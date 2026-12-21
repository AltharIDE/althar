import { useNavigate } from '@tanstack/react-router'
import { type RefObject, useLayoutEffect, useRef, useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import { Popover } from '@althar/ui/primitives'
import { cx } from '../../../../packages/ui/src/lib/dom/cx'

import { useRun } from './acts.ts'
import { agoText, LandingLine, LeadOf, leadNow, Mark, Peek, shareText, UsageFacts, WhileOut, WORD } from './Peek.tsx'
import { type Child, USAGE } from './run.ts'
import { type Moment, OPEN_AT_LOAD } from './state.ts'
import s from './PlanFace.module.css'

/*
 * C: the run as its plan, a face of the lead's task (key R). Three waves, as
 * the lead split the work, each task a node with its lead, where it stands
 * and what it took; a line from what it waits for. The engine's helpers sit
 * together in the lead's worktree. The last column is rust-rewrite: what
 * landed on it in order, what lands next, and its build. Claude's week runs
 * over the top, with where the pace runs it out; out of usage, what stopped
 * and the choice sit there. A node opens its peek.
 */

const WAVES = [
  { wave: 1 as const, name: 'Wave 1', what: 'The base' },
  { wave: 2 as const, name: 'Wave 2', what: 'Once its base lands' },
  { wave: 3 as const, name: 'Wave 3', what: 'The rest' },
]

const isYours = (one: Child) => one.standing === 'asks' || one.standing === 'failed' || one.standing === 'conflict'

function Node({
  one,
  run,
  onHover,
  lit,
  dim,
}: {
  one: Child
  run: ReadonlyArray<Child>
  onHover: (slug: string | null) => void
  lit: boolean
  dim: boolean
}) {
  const navigate = useNavigate()
  const [open, setOpen] = useState(OPEN_AT_LOAD === one.slug)
  return (
    <Popover
      label={one.title}
      placement="right"
      align="start"
      width={440}
      open={open}
      onOpenChange={setOpen}
      trigger={
        <button
          type="button"
          data-node={one.slug}
          className={cx(
            s.node,
            s[`node${one.standing[0]!.toUpperCase()}${one.standing.slice(1)}`],
            isYours(one) && s.nodeYou,
            lit && s.nodeLit,
            dim && s.nodeDim,
          )}
          onMouseEnter={() => onHover(one.slug)}
          onMouseLeave={() => onHover(null)}
          onFocus={() => onHover(one.slug)}
          onBlur={() => onHover(null)}
        >
          <span className={s.nodeHead}>
            <Mark standing={one.standing} />
            <span className={s.nodeName}>{one.short}</span>
            <span className={s.nodeShare}>{shareText(one)}</span>
          </span>
          <span className={s.nodeLead}>
            <LeadOf lead={leadNow(one)} />
          </span>
          <span className={cx(s.nodeLine, isYours(one) && s.nodeLineYou)}>
            {one.standing === 'waiting'
              ? `After ${one.waitsFor.map((slug) => run.find((each) => each.slug === slug)?.short ?? slug).join(' and ')}`
              : one.standing === 'working'
                ? `${one.where} · ${agoText(one.report.ago)} ago`
                : one.standing === 'held'
                  ? 'Held until Thursday, work pushed'
                  : WORD[one.standing]}
          </span>
        </button>
      }
    >
      <Peek one={one} onOpen={() => void navigate({ to: '/threads/$threadId', params: { threadId: `th_${one.slug}` } })} />
    </Popover>
  )
}

/** The engine's helpers, in the lead's own worktree, together: they change the same files and land as one. */
function Helpers({ helpers, onHover }: { helpers: ReadonlyArray<Child>; onHover: (slug: string | null) => void }) {
  if (helpers.length === 0) return null
  return (
    <div className={s.helpers} data-node="engine" onMouseEnter={() => onHover('engine')} onMouseLeave={() => onHover(null)}>
      <span className={s.helpersHead}>
        <Icon name="agents" size={12} />
        Engine, in the lead’s worktree
      </span>
      {helpers.map((one) => (
        <Popover
          key={one.slug}
          label={one.title}
          placement="right"
          align="start"
          width={440}
          trigger={
            <button type="button" className={s.helper}>
              <Mark standing={one.standing} />
              <span className={s.nodeName}>{one.short}</span>
              <span className={s.nodeShare}>{shareText(one)}</span>
            </button>
          }
        >
          <Peek one={one} />
        </Popover>
      ))}
    </div>
  )
}

interface Wire {
  readonly from: string
  readonly to: string
  readonly d: string
  readonly done: boolean
}

/** The lines from what each waits for, drawn from where the nodes are now. */
const useWires = (map: RefObject<HTMLDivElement | null>, run: ReadonlyArray<Child>): ReadonlyArray<Wire> => {
  const [wires, setWires] = useState<ReadonlyArray<Wire>>([])
  useLayoutEffect(() => {
    const root = map.current
    if (root === null) return
    const draw = () => {
      const box = root.getBoundingClientRect()
      const at = (slug: string) => root.querySelector<HTMLElement>(`[data-node="${slug}"]`)?.getBoundingClientRect() ?? null
      const next: Wire[] = []
      for (const one of run)
        for (const from of one.waitsFor) {
          const a = at(from)
          const b = at(one.slug)
          if (a === null || b === null) continue
          const x1 = a.right - box.left
          const y1 = a.top + a.height / 2 - box.top
          const x2 = b.left - box.left
          const y2 = b.top + b.height / 2 - box.top
          const bend = Math.max(24, (x2 - x1) / 2)
          next.push({
            from,
            to: one.slug,
            d: `M ${x1} ${y1} C ${x1 + bend} ${y1}, ${x2 - bend} ${y2}, ${x2} ${y2}`,
            done: run.find((each) => each.slug === from)?.standing === 'landed',
          })
        }
      setWires(next)
    }
    draw()
    const watch = new ResizeObserver(draw)
    watch.observe(root)
    return () => watch.disconnect()
  }, [map, run])
  return wires
}

export function PlanFace({ moment }: { moment: Moment }) {
  const run = useRun(moment)
  const map = useRef<HTMLDivElement>(null)
  const wires = useWires(map, run)
  const [hover, setHover] = useState<string | null>(null)
  const near = (slug: string) =>
    hover !== null &&
    (slug === hover || wires.some((wire) => (wire.from === hover && wire.to === slug) || (wire.to === hover && wire.from === slug)))
  const usage = USAGE[moment]
  const landed = run.filter((one) => one.standing === 'landed').sort((a, b) => b.report.ago - a.report.ago)
  return (
    <div className={s.face} data-direction="c">
      <div className={s.page}>
        <header className={s.head}>
          <UsageFacts moment={moment} />
          <span className={s.runFigure}>
            This run: {usage.run.claude}% of Claude’s week, {usage.run.codex}% of Codex’s · {(usage.run.tokens / 1000).toFixed(1)}B tokens
          </span>
        </header>
        <WhileOut run={run} moment={moment} />
        <div className={s.map} ref={map}>
          <svg className={s.wires} aria-hidden="true">
            {wires.map((wire) => (
              <path
                key={`${wire.from}-${wire.to}`}
                d={wire.d}
                className={cx(
                  s.wire,
                  wire.done && s.wireDone,
                  hover !== null && (wire.from === hover || wire.to === hover) && s.wireLit,
                  hover !== null && wire.from !== hover && wire.to !== hover && s.wireDim,
                )}
              />
            ))}
          </svg>
          {WAVES.map((column) => {
            const these = run.filter((one) => one.wave === column.wave && !one.helper)
            const helpers = run.filter((one) => one.wave === column.wave && one.helper)
            return (
              <section key={column.wave} className={s.column} aria-label={column.name}>
                <h3 className={s.columnHead}>
                  {column.name}
                  <span className={s.columnWhat}>{column.what}</span>
                </h3>
                <Helpers helpers={helpers} onHover={setHover} />
                {these.map((one) => (
                  <Node
                    key={one.slug}
                    one={one}
                    run={run}
                    onHover={setHover}
                    lit={near(one.slug)}
                    dim={hover !== null && !near(one.slug)}
                  />
                ))}
              </section>
            )
          })}
          <section className={cx(s.column, s.trunk)} aria-label="rust-rewrite">
            <h3 className={s.columnHead}>
              Lands on
              <span className={s.columnWhat}>Then main, as one pull request</span>
            </h3>
            <LandingLine run={run} moment={moment} compact className={s.landing}>
              <div className={s.landed}>
                <span className={s.landedHead}>Landed, latest last</span>
                {landed.slice(-6).map((one) => (
                  <span key={one.slug} className={s.landedItem}>
                    <Mark standing="landed" />
                    {one.title}
                  </span>
                ))}
                {landed.length > 6 && <span className={s.landedMore}>and {landed.length - 6} before them</span>}
              </div>
            </LandingLine>
          </section>
        </div>
      </div>
    </div>
  )
}

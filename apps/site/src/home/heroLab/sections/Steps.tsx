import { type CSSProperties, type RefObject, useEffect, useRef, useState } from 'react'

import { useMedia } from '../../../lib/browser'
import { cx } from '../../../lib/cx'
import { Iso, type IsoKind } from './Iso'
import x from './Steps.module.css'

/*
 * PROTOTYPE (heroLab): what the review's graph shows, said in three steps
 * under it or beside its words, four ways, the lab's bar picking one (1 to
 * 4). 1, Words: as it was, three columns of a name and two lines. 2, Drawn:
 * each step an isometric drawing as tiles (Iso), in a short frame as the
 * features' drawings are, its name and one short line under it. 3, In step: the
 * names on a rail under the graph, each lit while the graph is at it, its
 * part of the rail filling as it goes. 4, Beside: the drawings stacked down
 * beside the heading, a name and a line by each, and nothing under the
 * graph. Where the graph keeps time (its beat), the step it's at is lit.
 *
 * Drawn's three linked, seven ways (the lab's Link): apart, as they were;
 * Wire, the drawings' own dashed wire carried on from one to the next across
 * the gaps, out of the reviewer's slab, round the loop, onto your desk, lit
 * as the graph hands the change on and a dot going along it as it does; One
 * ground, the three frames one surface and a light under the step at work
 * moving along it; Joins, a round node in each gap, lighting as the change
 * is handed through it; Carried, the change itself, a small tile, lifted
 * over from one drawing into the next as it's handed on, the arc it took
 * left faint behind it; Track, one ground with a groove along it under the
 * drawings, filling as far as the graph has got; Stepper, the three numbered
 * on a rail along the frames' tops, filling as it goes. On a phone, a step a
 * row, each joined to the last by a short wire down between them, lit as
 * it's reached.
 */

export type StepsLook = '1' | '2' | '3' | '4'
export type StepsLink = 'apart' | 'wire' | 'ground' | 'joins' | 'carried' | 'track' | 'stepper'

const STEPS: { kind: IsoKind; title: string; line: string; body: string; from: number; to: number }[] = [
  {
    kind: 'review',
    title: 'Another lab reviews it',
    line: 'GPT or Gemini reads Claude’s work, and Claude reads theirs.',
    body: 'Claude’s work is read by GPT or Gemini, theirs by Claude, or any of it by an open model.',
    from: 4,
    to: 7,
  },
  {
    kind: 'loop',
    title: 'Fixed until it’s clean',
    line: 'Every finding settled, then reviewed again.',
    body: 'The lead settles every finding, then the review goes round again, your criteria in hand.',
    from: 7,
    to: 12,
  },
  {
    kind: 'yours',
    title: 'Then it reaches you',
    line: 'A pull request, its checks passed.',
    body: 'A pull request with its checks passed, each finding kept at its line with what was done.',
    from: 12,
    to: 14,
  },
]

/** How long a beat is on the graph's clock, so a step's part of the rail fills in the time the graph spends on it. */
const BEAT = 780

const stateOf = (step: (typeof STEPS)[number], at: number) => (at >= step.to ? 'done' : at >= step.from ? 'now' : 'next')

/** The beats the change is handed on, from one step to the next. */
const HANDS = [STEPS[1]!.from, STEPS[2]!.from] as const
/** How far along the three the graph has got: the step at work, the last once done, none before it starts. */
const reachOf = (at: number) => {
  const now = STEPS.findIndex((s) => stateOf(s, at) === 'now')
  return now !== -1 ? now : at >= STEPS[2]!.to ? 2 : -1
}
/** A small tile, the change, as the drawings draw a slab: its top and its two near sides, in the drawing's units `u`, its foot's middle at the origin. */
function Tile({ u }: { u: number }) {
  type Pt = readonly [number, number]
  const [c, s, w, h] = [0.866 * u, 0.5 * u, 2.3, 0.8 * u]
  const p = (pts: Pt[]) => pts.map(([a, b]) => `${a.toFixed(2)},${b.toFixed(2)}`).join(' ')
  const r: Pt = [w * c, -h]
  const b: Pt = [0, w * s - h]
  const l: Pt = [-w * c, -h]
  const t: Pt = [0, -w * s - h]
  return (
    <g className={x.tile}>
      <polygon className={x.tileLeft} points={p([l, b, [0, w * s], [-w * c, 0]])} />
      <polygon className={x.tileRight} points={p([b, r, [w * c, 0], [0, w * s]])} />
      <polygon className={x.tileTop} points={p([t, r, b, l])} />
    </g>
  )
}

/** Starts a dot going along its wire once, as it's drawn; one function, so it starts once a hand-off and not each beat. */
const go = (m: SVGAnimateMotionElement | null) => {
  m?.beginElement()
}

/** The wires between the drawings, measured from where each drawing says a wire leaves it and comes in, again as the page reflows. */
function Wires({ box, at, carried = false }: { box: RefObject<HTMLDivElement | null>; at: number; carried?: boolean }) {
  const [wires, setWires] = useState<{ d: string; u: number }[]>([])
  const still = useMedia('(prefers-reduced-motion: reduce)')
  useEffect(() => {
    const el = box.current
    if (!el) return
    const measure = () => {
      const o = el.getBoundingClientRect()
      const svgs = [...el.querySelectorAll<SVGSVGElement>('svg[data-in], svg[data-out]')]
      const point = (svg: SVGSVGElement | undefined, end: 'in' | 'out') => {
        const v = svg?.dataset[end]
        const m = svg?.getScreenCTM()
        if (!v || !m) return null
        const [px = 0, py = 0] = v.split(',').map(Number)
        const p = new DOMPoint(px, py).matrixTransform(m)
        return { x: p.x - o.left, y: p.y - o.top, u: m.a }
      }
      const next: { d: string; u: number }[] = []
      for (let n = 0; n + 1 < svgs.length; n++) {
        const a = point(svgs[n], 'out')
        const b = point(svgs[n + 1], 'in')
        if (!a || !b) continue
        const half = (b.x - a.x) / 2
        // Carried: lifted over, high, as the reviewer's drawing hands it; a wire: along, low, from one into the next.
        const lift = Math.min(a.y, b.y) - a.u * 5.5
        next.push({
          d: carried
            ? `M${a.x} ${a.y} C${a.x + half * 0.5} ${lift} ${b.x - half * 0.5} ${lift} ${b.x} ${b.y}`
            : `M${a.x} ${a.y} C${a.x + half} ${a.y} ${b.x - half} ${b.y} ${b.x} ${b.y}`,
          u: a.u,
        })
      }
      setWires(next)
    }
    measure()
    const watch = new ResizeObserver(measure)
    watch.observe(el)
    return () => watch.disconnect()
  }, [box, carried])
  return (
    <svg className={x.wires} data-carried={carried || undefined} aria-hidden="true">
      {wires.map((w, n) => {
        const hand = HANDS[n] ?? Infinity
        return (
          <g key={n} style={{ '--u': `${w.u}px` } as CSSProperties} data-on={at >= hand || undefined}>
            <path className={x.wireTrack} d={w.d} />
            <path className={x.wireLit} d={w.d} />
            {!still &&
              at >= hand &&
              at < hand + 2 &&
              (carried ? (
                <g className={x.carry}>
                  <Tile u={w.u} />
                  <animateMotion
                    ref={go}
                    dur="1.4s"
                    begin="indefinite"
                    fill="freeze"
                    path={w.d}
                    calcMode="spline"
                    keyTimes="0;1"
                    keySplines="0.45 0 0.25 1"
                  />
                </g>
              ) : (
                <circle className={x.packet} r={w.u * 0.42}>
                  <animateMotion ref={go} dur="1.3s" begin="indefinite" fill="freeze" path={w.d} />
                </circle>
              ))}
          </g>
        )
      })}
    </svg>
  )
}

/** 2, Drawn: each step a drawing in a short frame, the three linked one of seven ways. */
function Drawn({ at, link, className }: { at: number; link: StepsLink; className?: string }) {
  const box = useRef<HTMLDivElement>(null)
  const reach = reachOf(at)
  return (
    <div ref={box} className={cx(x.linked, className)} data-link={link} style={{ '--reach': reach } as CSSProperties}>
      {(link === 'ground' || link === 'track') && (
        <span className={x.ground} aria-hidden="true">
          {link === 'track' && (
            <span className={x.groove}>
              <i data-on={reach >= 0 || undefined} />
            </span>
          )}
          <i className={x.pool} data-on={reach >= 0 || undefined} />
        </span>
      )}
      {link === 'stepper' && (
        <span className={x.stepper} aria-hidden="true">
          {HANDS.map((hand, n) => (
            <i key={hand} className={x.stretch} style={{ '--n': n } as CSSProperties} data-on={at >= hand || undefined} />
          ))}
          {STEPS.map((s, n) => (
            <b key={s.kind} className={x.node} style={{ '--n': n } as CSSProperties} data-state={stateOf(s, at)}>
              {n + 1}
            </b>
          ))}
        </span>
      )}
      <ul className={x.drawn}>
        {STEPS.map((s, n) => (
          <li key={s.title} data-reached={(n > 0 && at >= s.from) || undefined}>
            <div className={x.frame} data-on={stateOf(s, at) === 'now' || undefined}>
              <Iso kind={s.kind} on={stateOf(s, at) === 'now'} className={x.iso} />
            </div>
            <b>{s.title}</b>
            <span>{s.line}</span>
          </li>
        ))}
      </ul>
      {(link === 'wire' || link === 'carried') && <Wires box={box} at={at} carried={link === 'carried'} />}
      {link === 'joins' &&
        HANDS.map((hand, n) => (
          <span
            key={hand}
            className={x.join}
            style={{ '--n': n } as CSSProperties}
            data-on={at >= hand || undefined}
            data-now={(at >= hand && at < hand + 2) || undefined}
            aria-hidden="true"
          >
            <svg viewBox="0 0 12 12">
              <path d="M4.5 2.5 8 6l-3.5 3.5" />
            </svg>
          </span>
        ))}
    </div>
  )
}

/** `at`: the beat the graph is on; `link`: how Drawn's three are joined. */
export function Steps({ look, at, link = 'apart', className }: { look: StepsLook; at: number; link?: StepsLink; className?: string }) {
  if (look === '1')
    return (
      <ul className={cx(x.words, className)}>
        {STEPS.map((s) => (
          <li key={s.title}>
            <b>{s.title}</b>
            <span>{s.body}</span>
          </li>
        ))}
      </ul>
    )
  if (look === '2') return <Drawn at={at} link={link} className={className} />
  if (look === '3')
    return (
      <ol className={cx(x.rail, className)}>
        {STEPS.map((s, i) => {
          const state = stateOf(s, at)
          return (
            <li key={s.title} data-state={state} style={{ '--d': `${(s.to - s.from) * BEAT}ms` } as CSSProperties}>
              <span className={x.track}>
                <i />
              </span>
              <span className={x.no}>{String(i + 1).padStart(2, '0')}</span>
              <b>{s.title}</b>
              <span className={x.line}>{s.line}</span>
            </li>
          )
        })}
      </ol>
    )
  return (
    <ol className={cx(x.beside, className)}>
      {STEPS.map((s) => (
        <li key={s.title} data-on={stateOf(s, at) === 'now' || undefined}>
          <Iso kind={s.kind} on={stateOf(s, at) === 'now'} className={x.small} />
          <span className={x.words2}>
            <b>{s.title}</b>
            <span>{s.line}</span>
          </span>
        </li>
      ))}
    </ol>
  )
}

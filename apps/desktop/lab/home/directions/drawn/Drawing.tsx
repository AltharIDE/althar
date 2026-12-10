import { type ReactNode, useLayoutEffect, useRef, useState } from 'react'

import s from './Drawing.module.css'

/*
 * K–N draw the home the way the site draws Althar (apps/site's feature drawings): warm paper with a dot grid, cards
 * lifted off it with a fine edge, a node with rings for whoever leads, and fine wires between them, cobalt where an
 * agent is at work now, with a point of light travelling along it, violet where a call waits on you. The wires are
 * measured from the page as it lays out, so the cards stay the kit's and the window may be any width.
 */

export type Tone = 'idle' | 'live' | 'call' | 'ok' | 'dim'

export interface Wire {
  /** The `data-anchor` of where it starts and where it ends. */
  readonly from: string
  readonly to: string
  readonly tone?: Tone
  /** Out of its start's bottom (the default) or its right; into its end's top (the default) or its left. */
  readonly out?: 'bottom' | 'right'
  readonly into?: 'top' | 'left'
}

interface Drawn {
  readonly key: string
  readonly d: string
  readonly tone: Tone
  readonly end: readonly [number, number]
  readonly start: readonly [number, number]
  /** Where the point of light stands when nothing moves (a screenshot, reduced motion). */
  readonly bead: readonly [number, number]
}

const point = (a: number, b: number, c: number, d: number, t: number) =>
  (1 - t) ** 3 * a + 3 * (1 - t) ** 2 * t * b + 3 * (1 - t) * t ** 2 * c + t ** 3 * d

/** Each wire's curve, from where its two ends stand now inside the drawing. */
function measure(box: HTMLElement, wires: ReadonlyArray<Wire>): ReadonlyArray<Drawn> {
  const frame = box.getBoundingClientRect()
  const drawn: Drawn[] = []
  for (const wire of wires) {
    const from = box.querySelector(`[data-anchor="${wire.from}"]`)
    const to = box.querySelector(`[data-anchor="${wire.to}"]`)
    if (from === null || to === null) continue
    const a = from.getBoundingClientRect()
    const b = to.getBoundingClientRect()
    const x1 = wire.out === 'right' ? a.right - frame.left : a.left + a.width / 2 - frame.left
    const y1 = wire.out === 'right' ? a.top + a.height / 2 - frame.top : a.bottom - frame.top
    const x2 = wire.into === 'left' ? b.left - frame.left : b.left + b.width / 2 - frame.left
    const y2 = wire.into === 'left' ? b.top + b.height / 2 - frame.top : b.top - frame.top
    const sideways = wire.out === 'right'
    const k = sideways ? Math.max(28, (x2 - x1) * 0.5) : Math.max(24, (y2 - y1) * 0.62)
    const c1 = sideways ? [x1 + k, y1] : [x1, y1 + k]
    const c2 = sideways ? [x2 - k, y2] : [x2, y2 - k]
    const t = 0.58
    drawn.push({
      key: `${wire.from}>${wire.to}`,
      d: `M ${x1} ${y1} C ${c1[0]} ${c1[1]}, ${c2[0]} ${c2[1]}, ${x2} ${y2}`,
      tone: wire.tone ?? 'idle',
      start: [x1, y1],
      end: [x2, y2],
      bead: [point(x1, c1[0]!, c2[0]!, x2, t), point(y1, c1[1]!, c2[1]!, y2, t)],
    })
  }
  return drawn
}

const same = (a: ReadonlyArray<Drawn>, b: ReadonlyArray<Drawn>) =>
  a.length === b.length && a.every((one, i) => one.d === b[i]!.d && one.tone === b[i]!.tone)

const still = () => document.documentElement.dataset.shot !== undefined || window.matchMedia('(prefers-reduced-motion: reduce)').matches

/** The ground, the wires and what they join: children mark their ends with `data-anchor`. */
export function Drawing({ wires, children, className }: { wires: ReadonlyArray<Wire>; children: ReactNode; className?: string }) {
  const box = useRef<HTMLDivElement>(null)
  const [paths, setPaths] = useState<ReadonlyArray<Drawn>>([])
  useLayoutEffect(() => {
    const el = box.current
    if (el === null) return
    const draw = () => {
      const next = measure(el, wires)
      setPaths((was) => (same(was, next) ? was : next))
    }
    draw()
    const watch = new ResizeObserver(draw)
    watch.observe(el)
    for (const one of el.querySelectorAll('[data-anchor]')) watch.observe(one)
    void document.fonts.ready.then(draw)
    return () => watch.disconnect()
  }, [wires])
  const moving = !still()
  return (
    <div ref={box} className={`${s.drawing} ${className ?? ''}`}>
      <svg className={s.wires} aria-hidden="true">
        {paths.map((path) => (
          <g key={path.key} className={s.wire} data-tone={path.tone}>
            {(path.tone === 'live' || path.tone === 'call') && <path className={s.halo} d={path.d} />}
            <path className={s.line} d={path.d} />
            <circle className={s.end} cx={path.start[0]} cy={path.start[1]} r={2} />
            <circle className={s.end} cx={path.end[0]} cy={path.end[1]} r={2.4} />
            {path.tone === 'live' &&
              (moving ? (
                <g className={s.bead}>
                  <circle r={6} className={s.beadHalo} />
                  <circle r={2.4} className={s.beadCore} />
                  <circle r={0.9} className={s.beadHeart} />
                  <animateMotion
                    dur="3.4s"
                    repeatCount="indefinite"
                    path={path.d}
                    keyPoints="0;1"
                    keyTimes="0;1"
                    calcMode="spline"
                    keySplines="0.4 0 0.2 1"
                  />
                </g>
              ) : (
                <g className={s.bead} transform={`translate(${path.bead[0]} ${path.bead[1]})`}>
                  <circle r={6} className={s.beadHalo} />
                  <circle r={2.4} className={s.beadCore} />
                  <circle r={0.9} className={s.beadHeart} />
                </g>
              ))}
          </g>
        ))}
      </svg>
      {children}
    </div>
  )
}

/** Whoever leads, as a round node with two rings about it. */
export function Node({ anchor, children, size = 60, tone = 'idle' }: { anchor: string; children: ReactNode; size?: number; tone?: Tone }) {
  return (
    <span className={s.nodeAt} style={{ width: size, height: size }} data-tone={tone}>
      <span className={s.ringA} />
      <span className={s.ringB} />
      <span className={s.node} data-anchor={anchor}>
        {children}
      </span>
    </span>
  )
}

export interface StepMark {
  readonly name: string
  /** done; now (an agent at it); waits (on you); ahead. */
  readonly state: 'done' | 'now' | 'waits' | 'ahead'
}

/** A task's steps as a track of segments: what's done, the one at work with its point of light, what's ahead. */
export function Steps({ steps, ready = false, className }: { steps: ReadonlyArray<StepMark>; ready?: boolean; className?: string }) {
  return (
    <span
      className={`${s.steps} ${className ?? ''}`}
      data-ready={ready || undefined}
      aria-label={steps.map((one) => `${one.name}: ${one.state}`).join(', ')}
    >
      {steps.map((one, i) => (
        <span key={`${one.name}${i}`} className={s.seg} data-state={one.state} title={one.name} />
      ))}
    </span>
  )
}

/** The paper the drawing stands on: warm, lit a little from the top, with a dot grid that fades to the edges. */
export function Ground({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <div className={s.ground}>
      <div className={`${s.groundIn} ${className ?? ''}`}>{children}</div>
    </div>
  )
}

/** A card lifted off the paper, its edge lit in the colour of what it's at. */
export function Card({
  anchor,
  tone = 'idle',
  children,
  className,
  as: As = 'article',
}: {
  anchor?: string
  tone?: Tone
  children: ReactNode
  className?: string
  as?: 'article' | 'div' | 'li' | 'section'
}) {
  return (
    <As className={`${s.card} ${className ?? ''}`} data-tone={tone} {...(anchor === undefined ? {} : { 'data-anchor': anchor })}>
      <span className={s.lit} aria-hidden="true" />
      {children}
    </As>
  )
}

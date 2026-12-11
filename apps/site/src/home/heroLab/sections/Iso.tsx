import { BrandMark, Icon } from '@althar/ui/foundations'
import { type ReactNode, useId } from 'react'

import { cx } from '../../../lib/cx'
import { CODEX, OPUS } from '../../bodies/kit/world'
import i from './Iso.module.css'

/*
 * PROTOTYPE (heroLab): the review's three steps as small isometric drawings,
 * in the footer's print: ink lines on the paper, the faces away from the
 * light hatched as an engraving shades them, cobalt only where something
 * moves. Review: two slabs, Claude's and GPT's, the work going over from one
 * to the other and back. Loop: one slab, two findings standing on it, the
 * review going round it until they settle. Yours: the pull request coming
 * down onto your desk, ready. Each moves a little, on its own, as the
 * features' drawings do, and holds still where motion is reduced.
 */

export type IsoKind = 'review' | 'loop' | 'yours'

const C = Math.cos(Math.PI / 6)
const S = 0.5

/** A point of the drawing's space on the page: x down to the right, y down to the left, z up. */
const at = (x: number, y: number, z: number) => [(x - y) * C, (x + y) * S - z] as const
const poly = (pts: (readonly [number, number])[]) => pts.map(([x, y]) => `${x.toFixed(2)},${y.toFixed(2)}`).join(' ')
/** The plane z, seen from above: a mark or an icon drawn in it lies on the slab's top. */
const onTop = (u: number, v: number, z: number) => {
  const [e, f] = at(u, v, z)
  return `matrix(${C} ${S} ${-C} ${S} ${e.toFixed(2)} ${f.toFixed(2)})`
}

interface Slab {
  /** Its middle, its side, its height and where its foot is. */
  x: number
  y: number
  w: number
  h: number
  z?: number
}

/** A square slab: its top in the paper, its two near faces hatched, the right one denser, as the light comes from the left. */
function SlabOf({
  s,
  ids,
  className,
  children,
}: {
  s: Slab
  ids: { soft: string; dense: string }
  className?: string
  children?: ReactNode
}) {
  const z = s.z ?? 0
  const [x0, x1, y0, y1] = [s.x - s.w / 2, s.x + s.w / 2, s.y - s.w / 2, s.y + s.w / 2]
  const top = poly([at(x0, y0, z + s.h), at(x1, y0, z + s.h), at(x1, y1, z + s.h), at(x0, y1, z + s.h)])
  const left = poly([at(x0, y1, z), at(x1, y1, z), at(x1, y1, z + s.h), at(x0, y1, z + s.h)])
  const right = poly([at(x1, y0, z), at(x1, y1, z), at(x1, y1, z + s.h), at(x1, y0, z + s.h)])
  return (
    <g className={className}>
      <polygon className={i.face} points={left} />
      <polygon points={left} fill={`url(#${ids.soft})`} />
      <polygon className={i.face} points={right} />
      <polygon points={right} fill={`url(#${ids.dense})`} />
      <polygon className={i.top} points={top} />
      {children}
      <g className={i.edges}>
        <polygon points={top} />
        <polygon points={left} />
        <polygon points={right} />
      </g>
    </g>
  )
}

/** A mark lying on a slab's top, `size` across, at its middle. */
function Lying({ s, size, children }: { s: Slab; size: number; children: ReactNode }) {
  return (
    <g transform={onTop(s.x - size / 2, s.y - size / 2, (s.z ?? 0) + s.h)} className={i.mark}>
      {children}
    </g>
  )
}

/** A pin standing on a slab's top at (u, v), its head `tone`d. */
function Pin({ u, v, z, className }: { u: number; v: number; z: number; className?: string }) {
  const [fx, fy] = at(u, v, z)
  const [hx, hy] = at(u, v, z + 2.4)
  return (
    <g className={cx(i.pin, className)}>
      <ellipse cx={fx} cy={fy} rx={0.42} ry={0.24} className={i.pinFoot} />
      <line x1={fx} y1={fy} x2={hx} y2={hy} />
      <circle cx={hx} cy={hy} r={0.62} />
    </g>
  )
}

function Review({ ids }: { ids: { soft: string; dense: string } }) {
  const a: Slab = { x: 1, y: 10.5, w: 6.6, h: 1.3 }
  const b: Slab = { x: 10.5, y: 1, w: 6.6, h: 1.3 }
  const [ax, ay] = at(a.x, a.y, a.h + 0.4)
  const [bx, by] = at(b.x, b.y, b.h + 0.4)
  const mid = (ax + bx) / 2
  return (
    <>
      <SlabOf s={a} ids={ids}>
        <Lying s={a} size={3.6}>
          <BrandMark brand={OPUS.mark!} size={3.6} />
        </Lying>
      </SlabOf>
      <SlabOf s={b} ids={ids} className={i.lit}>
        <Lying s={b} size={3.6}>
          <BrandMark brand={CODEX.mark!} size={3.6} />
        </Lying>
      </SlabOf>
      {/* Over, high, and back, lower: the two hand it between them. */}
      <path className={i.wire} d={`M${ax} ${ay} Q${mid} ${ay - 9.5} ${bx} ${by}`} />
      <path className={cx(i.wire, i.back)} d={`M${bx} ${by + 0.2} Q${mid} ${by - 4.2} ${ax} ${ay + 0.2}`} />
      <circle className={i.head} cx={bx} cy={by} r={0.4} />
      <circle className={cx(i.head, i.backHead)} cx={ax} cy={ay + 0.2} r={0.4} />
    </>
  )
}

function Loop({ ids }: { ids: { soft: string; dense: string } }) {
  const s: Slab = { x: 5, y: 5, w: 7.4, h: 1.4 }
  const [cx0, cy0] = at(s.x, s.y, 0.7)
  // A circle round it in its own plane, seen from above: its far half behind it, its near half in front.
  const r = 7
  const rx = r * Math.SQRT2 * C
  const ry = r * Math.SQRT2 * S
  return (
    <>
      <path className={cx(i.orbit, i.far)} d={`M${cx0 - rx} ${cy0} A${rx} ${ry} 0 0 1 ${cx0 + rx} ${cy0}`} />
      <SlabOf s={s} ids={ids}>
        <Pin u={s.x - 1.6} v={s.y + 0.8} z={s.h} className={i.f1} />
        <Pin u={s.x + 1.2} v={s.y - 1.4} z={s.h} className={i.f2} />
      </SlabOf>
      <path className={i.orbit} d={`M${cx0 + rx} ${cy0} A${rx} ${ry} 0 0 1 ${cx0 - rx} ${cy0}`} />
      <path
        className={i.arrow}
        d={`M${cx0 - 0.9} ${cy0 + ry - 0.62} L${cx0 - 0.1} ${cy0 + ry} L${cx0 - 0.9} ${cy0 + ry + 0.62}`}
        transform={`rotate(180 ${cx0} ${cy0 + ry})`}
      />
    </>
  )
}

function Yours({ ids }: { ids: { soft: string; dense: string } }) {
  const desk: Slab = { x: 5, y: 5, w: 12.5, h: 0.55 }
  const pr: Slab = { x: 5, y: 5, w: 6.2, h: 1.2, z: 0.55 }
  const [px, py] = at(pr.x + 1.9, pr.y - 1.9, (pr.z ?? 0) + pr.h)
  return (
    <>
      <SlabOf s={desk} ids={ids} className={i.desk} />
      {/* Where it lands, lit under it as the step at work is. */}
      <polygon className={i.landing} points={poly([at(1.4, 1.4, 0.56), at(8.6, 1.4, 0.56), at(8.6, 8.6, 0.56), at(1.4, 8.6, 0.56)])} />
      <g className={i.drop}>
        <SlabOf s={pr} ids={ids} className={i.lit}>
          <Lying s={pr} size={3.4}>
            <Icon name="pr" size={3.4} />
          </Lying>
        </SlabOf>
        <g className={i.flag}>
          <line x1={px} y1={py} x2={px} y2={py - 4.2} />
          <path d={`M${px} ${py - 4.2} L${px + 3.1} ${py - 3.4} L${px} ${py - 2.6} Z`} />
        </g>
      </g>
    </>
  )
}

const VIEW: Record<IsoKind, string> = {
  review: '-15 -9.5 30 20',
  loop: '-13.5 -6 27 19',
  yours: '-13 -6.5 26 18',
}

/** One of the steps, drawn; `on`: it's the step the graph beside it is at, lit as the graph lights its card. */
export function Iso({ kind, on = false, className }: { kind: IsoKind; on?: boolean; className?: string }) {
  const id = useId().replace(/:/g, '')
  const ids = { soft: `${id}-soft`, dense: `${id}-dense` }
  return (
    <svg className={cx(i.iso, className)} viewBox={VIEW[kind]} data-on={on || undefined} aria-hidden="true">
      <defs>
        <pattern id={ids.soft} width={0.7} height={0.7} patternUnits="userSpaceOnUse" patternTransform="rotate(60)">
          <line x1={0} y1={0} x2={0} y2={0.7} className={i.hatch} />
        </pattern>
        <pattern id={ids.dense} width={0.42} height={0.42} patternUnits="userSpaceOnUse" patternTransform="rotate(-30)">
          <line x1={0} y1={0} x2={0} y2={0.42} className={i.hatch} />
        </pattern>
      </defs>
      {kind === 'review' ? <Review ids={ids} /> : kind === 'loop' ? <Loop ids={ids} /> : <Yours ids={ids} />}
    </svg>
  )
}

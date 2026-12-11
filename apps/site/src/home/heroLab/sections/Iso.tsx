import { BrandMark, Icon } from '@althar/ui/foundations'
import { type ReactNode, useId } from 'react'

import { cx } from '../../../lib/cx'
import { CODEX, OPUS } from '../../bodies/kit/world'
import i from './Iso.module.css'

/*
 * PROTOTYPE (heroLab): the review's three steps as small isometric drawings,
 * cobalt only where something moves. Review: two slabs, Claude's and GPT's,
 * the work going over from one to the other and back. Loop: one slab, two
 * findings standing on it, the review going round it until they settle.
 * Yours: the pull request coming down onto your desk, ready. Each moves a
 * little, on its own, as the features' drawings do, and holds still where
 * motion is reduced.
 *
 * Drawn as tiles, rounded as the rest of the page is: white, as the app's
 * cards are, their sides shaded where they turn from the light, a hairline
 * round them and a soft shadow under them.
 */

export type IsoKind = 'review' | 'loop' | 'yours'

/** How round a slab's corners are, as a share of its side, and how much taller than drawn it stands. */
const ROUND = 0.2
const TALL = 1.1

const C = Math.cos(Math.PI / 6)
const S = 0.5

type Pt = readonly [number, number]
/** A point of the drawing's space on the page: x down to the right, y down to the left, z up. */
const at = (x: number, y: number, z: number): Pt => [(x - y) * C, (x + y) * S - z]
const poly = (pts: Pt[]) => pts.map(([x, y]) => `${x.toFixed(2)},${y.toFixed(2)}`).join(' ')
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
/** What a drawing is drawn with: the prefix its gradients and its shadow's blur are named by. */
interface Kit {
  id: string
}

/** A slab as it stands, a little taller than drawn. */
const sized = (s: Slab): Slab => ({ ...s, h: s.h * TALL })
const topOf = (s: Slab) => (s.z ?? 0) + s.h

/** A square of side w round (x, y) in its plane, its corners rounded by r, as points round it. */
function squareOf(x: number, y: number, w: number, r: number): Pt[] {
  const [x0, x1, y0, y1] = [x - w / 2, x + w / 2, y - w / 2, y + w / 2]
  const corners: [number, number, number][] = [
    [x1 - r, y0 + r, -90],
    [x1 - r, y1 - r, 0],
    [x0 + r, y1 - r, 90],
    [x0 + r, y0 + r, 180],
  ]
  return corners.flatMap(([cx0, cy0, a0]) =>
    Array.from({ length: 9 }, (_, n): Pt => {
      const a = ((a0 + n * 11.25) * Math.PI) / 180
      return [cx0 + r * Math.cos(a), cy0 + r * Math.sin(a)]
    }),
  )
}

/** A slab: its shadow, its top, its near sides shaded darker past where they turn, at its nearest corner, and its outline. */
function SlabOf({ s, k, name, className, children }: { s: Slab; k: Kit; name: string; className?: string; children?: ReactNode }) {
  const z = s.z ?? 0
  const r = Math.min(ROUND * s.w, 2.4)
  const square = squareOf(s.x, s.y, s.w, r)
  const n = square.length
  const pt = (j: number, zz: number) => at(square[j]![0], square[j]![1], zz)
  const flat = square.map((_, j) => pt(j, 0))
  const by = (f: (p: Pt) => number, most: boolean) =>
    flat.reduce((best, p, j) => ((most ? f(p) > f(flat[best]!) : f(p) < f(flat[best]!)) ? j : best), 0)
  const iL = by((p) => p[0], false)
  const iR = by((p) => p[0], true)
  const iN = by((p) => p[1], true)
  const walk = (dir: number) => {
    const out = [iL]
    for (let j = iL; j !== iR;) out.push((j = (j + dir + n) % n))
    return out
  }
  const front = walk(1).includes(iN) ? walk(1) : walk(-1)
  // A band of the side: along the foot, and back along the top.
  const band = (js: number[]) => poly([...js.map((j) => pt(j, z)), ...[...js].reverse().map((j) => pt(j, z + s.h))])
  const top = poly(square.map((_, j) => pt(j, z + s.h)))
  const [xL, xN, xR] = [flat[iL]![0], flat[iN]![0], flat[iR]![0]]
  const turn = Math.max(0.06, r * C * 0.8) / (xR - xL)
  const grad = `${k.id}-${name}`
  return (
    <g className={className}>
      {z === 0 && (
        <polygon className={i.shadow} points={poly(square.map(([u, v]) => at(u + 0.5, v - 0.1, 0)))} filter={`url(#${k.id}-blur)`} />
      )}
      <linearGradient id={grad} gradientUnits="userSpaceOnUse" x1={xL} x2={xR} y1={0} y2={0}>
        <stop offset={0} className={i.near} />
        <stop offset={Math.max(0, (xN - xL) / (xR - xL) - turn)} className={i.near} />
        <stop offset={Math.min(1, (xN - xL) / (xR - xL) + turn)} className={i.far} />
        <stop offset={1} className={i.far} />
      </linearGradient>
      <polygon points={band(front)} fill={`url(#${grad})`} />
      <polygon className={i.top} points={top} />
      {children}
      <g className={i.edges}>
        <polygon points={top} />
        <polygon points={band(front)} />
      </g>
    </g>
  )
}

/** The point of a slab's outline farthest toward the page's right (1) or left (-1), halfway up its side: where a wire from the next drawing or the last meets it. */
function sideOf(s: Slab, dir: 1 | -1): Pt {
  const r = Math.min(ROUND * s.w, 2.4)
  const k = s.w / 2 - r + r / Math.SQRT2
  return at(s.x + dir * k, s.y - dir * k, (s.z ?? 0) + s.h / 2)
}

/** A mark lying on a slab's top, `size` across, at its middle. */
function Lying({ s, size, children }: { s: Slab; size: number; children: ReactNode }) {
  return (
    <g transform={onTop(s.x - size / 2, s.y - size / 2, topOf(s))} className={i.mark}>
      {children}
    </g>
  )
}

/** A pin standing on a slab's top at (u, v). */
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

const REVIEW = { a: sized({ x: 1, y: 10.5, w: 6.6, h: 1.3 }), b: sized({ x: 10.5, y: 1, w: 6.6, h: 1.3 }) }
const LOOP = sized({ x: 5, y: 5, w: 7.4, h: 1.4 })
/** The loop's orbit: its middle, and its radii seen from above. */
const ORBIT = { mid: at(LOOP.x, LOOP.y, LOOP.h / 2), rx: 7 * Math.SQRT2 * C, ry: 7 * Math.SQRT2 * S }
const DESK = sized({ x: 5, y: 5, w: 12.5, h: 0.55 })

/** Where a wire from one drawing to the next may leave it (out) and come into the next (in): the reviewer's slab, the orbit's ends, your desk. */
const ENDS: Record<IsoKind, { in?: Pt; out?: Pt }> = {
  review: { out: sideOf(REVIEW.b, 1) },
  loop: { in: [ORBIT.mid[0] - ORBIT.rx, ORBIT.mid[1]], out: [ORBIT.mid[0] + ORBIT.rx, ORBIT.mid[1]] },
  yours: { in: sideOf(DESK, -1) },
}
const asAttr = (p?: Pt) => p && `${p[0].toFixed(3)},${p[1].toFixed(3)}`

function Review({ k }: { k: Kit }) {
  const { a, b } = REVIEW
  const [ax, ay] = at(a.x, a.y, topOf(a) + 0.4)
  const [bx, by] = at(b.x, b.y, topOf(b) + 0.4)
  const mid = (ax + bx) / 2
  return (
    <>
      <SlabOf s={a} k={k} name="a">
        <Lying s={a} size={3.6}>
          <BrandMark brand={OPUS.mark!} size={3.6} />
        </Lying>
      </SlabOf>
      <SlabOf s={b} k={k} name="b" className={i.lit}>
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

function Loop({ k }: { k: Kit }) {
  const s = LOOP
  // A circle round it in its own plane, seen from above: its far half behind it, its near half in front.
  const [cx0, cy0] = ORBIT.mid
  const { rx, ry } = ORBIT
  return (
    <>
      <path className={cx(i.orbit, i.behind)} d={`M${cx0 - rx} ${cy0} A${rx} ${ry} 0 0 1 ${cx0 + rx} ${cy0}`} />
      <SlabOf s={s} k={k} name="s">
        <Pin u={s.x - 1.6} v={s.y + 0.8} z={topOf(s)} className={i.f1} />
        <Pin u={s.x + 1.2} v={s.y - 1.4} z={topOf(s)} className={i.f2} />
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

function Yours({ k }: { k: Kit }) {
  const desk = DESK
  const pr = sized({ x: 5, y: 5, w: 6.2, h: 1.2, z: topOf(desk) })
  const [px, py] = at(pr.x + 1.9, pr.y - 1.9, topOf(pr))
  const landing = squareOf(5, 5, 7.2, ROUND * 7.2)
  return (
    <>
      <SlabOf s={desk} k={k} name="desk" className={i.desk} />
      {/* Where it lands, lit under it as the step at work is. */}
      <polygon className={i.landing} points={poly(landing.map(([u, v]) => at(u, v, topOf(desk) + 0.01)))} />
      <g className={i.drop}>
        <SlabOf s={pr} k={k} name="pr" className={i.lit}>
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

/** Each drawing's box: the same size for all three, so they're drawn at one scale, each centred on what it draws. */
const VIEW: Record<IsoKind, string> = {
  review: '-16.75 -3 34 14',
  loop: '-17 -2.45 34 14',
  yours: '-16.75 -2.2 34 14',
}

/** One of the steps; `on`: it's the step the graph beside it is at, lit as the graph lights its card. */
export function Iso({ kind, on = false, className }: { kind: IsoKind; on?: boolean; className?: string }) {
  const k: Kit = { id: useId().replace(/:/g, '') }
  return (
    <svg
      className={cx(i.iso, className)}
      viewBox={VIEW[kind]}
      data-on={on || undefined}
      data-in={asAttr(ENDS[kind].in)}
      data-out={asAttr(ENDS[kind].out)}
      aria-hidden="true"
    >
      <defs>
        <filter id={`${k.id}-blur`} x="-30%" y="-30%" width="160%" height="160%">
          <feGaussianBlur stdDeviation={0.45} />
        </filter>
      </defs>
      {kind === 'review' ? <Review k={k} /> : kind === 'loop' ? <Loop k={k} /> : <Yours k={k} />}
    </svg>
  )
}

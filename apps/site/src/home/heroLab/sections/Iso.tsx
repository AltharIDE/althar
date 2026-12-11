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
 * Drawn five ways, the lab's bar picking one (J to N), four of them rounded
 * as the rest of the page is. Print: sharp, in the footer's engraving, ink
 * lines, the near faces hatched. Soft: the print, its corners rounded. Tile:
 * rounded white tiles, as the app's cards are, their sides shaded, a soft
 * shadow under them. Clay: rounder and thicker, shaded with no lines, the
 * one at work in cobalt. Line: rounded outlines in the icons' weight and
 * nothing else.
 */

export type IsoKind = 'review' | 'loop' | 'yours'
export type IsoStyle = 'print' | 'soft' | 'tile' | 'clay' | 'line'

/** How round each style's corners are, as a share of a slab's side, and how much taller than drawn its slabs stand. */
const ROUND: Record<IsoStyle, number> = { print: 0, soft: 0.13, tile: 0.2, clay: 0.3, line: 0.18 }
const TALL: Record<IsoStyle, number> = { print: 1, soft: 1, tile: 1.1, clay: 1.55, line: 1 }
const SHADOWED: IsoStyle[] = ['tile', 'clay']
const HATCHED: IsoStyle[] = ['print', 'soft']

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
/** What a drawing is drawn with: its style, and the prefix its patterns and gradients are named by. */
interface Kit {
  style: IsoStyle
  id: string
}

/** A slab as the style stands it: taller for clay. */
const sized = (s: Slab, k: Kit): Slab => ({ ...s, h: s.h * TALL[k.style] })
const topOf = (s: Slab) => (s.z ?? 0) + s.h

/** A square of side w round (x, y) in its plane, its corners rounded by r, as points round it. */
function squareOf(x: number, y: number, w: number, r: number): Pt[] {
  const [x0, x1, y0, y1] = [x - w / 2, x + w / 2, y - w / 2, y + w / 2]
  if (r <= 0)
    return [
      [x1, y0],
      [x1, y1],
      [x0, y1],
      [x0, y0],
    ]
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

/** A slab: its top, its near sides (split where they turn, at its nearest corner), and its outline, in the kit's style. */
function SlabOf({ s, k, name, className, children }: { s: Slab; k: Kit; name: string; className?: string; children?: ReactNode }) {
  const z = s.z ?? 0
  const r = Math.min(ROUND[k.style] * s.w, 2.4)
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
  const cut = front.indexOf(iN)
  // A band of the side: along the foot, and back along the top.
  const band = (js: number[]) => poly([...js.map((j) => pt(j, z)), ...[...js].reverse().map((j) => pt(j, z + s.h))])
  const top = poly(square.map((_, j) => pt(j, z + s.h)))
  const [xL, xN, xR] = [flat[iL]![0], flat[iN]![0], flat[iR]![0]]
  const turn = Math.max(0.06, r * C * 0.8) / (xR - xL)
  const grad = `${k.id}-${name}`
  const hatched = HATCHED.includes(k.style)
  return (
    <g className={className}>
      {SHADOWED.includes(k.style) && z === 0 && (
        <polygon className={i.shadow} points={poly(square.map(([u, v]) => at(u + 0.5, v - 0.1, 0)))} filter={`url(#${k.id}-blur)`} />
      )}
      {hatched ? (
        <>
          <polygon className={i.face} points={band(front.slice(0, cut + 1))} />
          <polygon points={band(front.slice(0, cut + 1))} fill={`url(#${k.id}-soft)`} />
          <polygon className={i.face} points={band(front.slice(cut))} />
          <polygon points={band(front.slice(cut))} fill={`url(#${k.id}-dense)`} />
        </>
      ) : (
        <>
          <linearGradient id={grad} gradientUnits="userSpaceOnUse" x1={xL} x2={xR} y1={0} y2={0}>
            <stop offset={0} className={i.near} />
            <stop offset={Math.max(0, (xN - xL) / (xR - xL) - turn)} className={i.near} />
            <stop offset={Math.min(1, (xN - xL) / (xR - xL) + turn)} className={i.far} />
            <stop offset={1} className={i.far} />
          </linearGradient>
          <polygon className={i.side} points={band(front)} fill={`url(#${grad})`} />
        </>
      )}
      <polygon className={i.top} points={top} />
      {children}
      <g className={i.edges}>
        <polygon points={top} />
        <polygon points={band(front)} />
        {r === 0 && <line x1={pt(iN, z)[0]} y1={pt(iN, z)[1]} x2={pt(iN, z + s.h)[0]} y2={pt(iN, z + s.h)[1]} />}
      </g>
    </g>
  )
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
      <circle cx={hx - 0.2} cy={hy - 0.22} r={0.2} className={i.shine} />
    </g>
  )
}

function Review({ k }: { k: Kit }) {
  const a = sized({ x: 1, y: 10.5, w: 6.6, h: 1.3 }, k)
  const b = sized({ x: 10.5, y: 1, w: 6.6, h: 1.3 }, k)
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
  const s = sized({ x: 5, y: 5, w: 7.4, h: 1.4 }, k)
  const [cx0, cy0] = at(s.x, s.y, s.h / 2)
  // A circle round it in its own plane, seen from above: its far half behind it, its near half in front.
  const r = 7
  const rx = r * Math.SQRT2 * C
  const ry = r * Math.SQRT2 * S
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
  const desk = sized({ x: 5, y: 5, w: 12.5, h: 0.55 }, k)
  const pr = sized({ x: 5, y: 5, w: 6.2, h: 1.2, z: topOf(desk) }, k)
  const [px, py] = at(pr.x + 1.9, pr.y - 1.9, topOf(pr))
  const landing = squareOf(5, 5, 7.2, ROUND[k.style] * 7.2)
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

const VIEW: Record<IsoKind, string> = {
  review: '-15 -9.5 30 20',
  loop: '-13.5 -6 27 19',
  yours: '-13 -6.5 26 18',
}

/** One of the steps, drawn in `look`; `on`: it's the step the graph beside it is at, lit as the graph lights its card. */
export function Iso({ kind, look, on = false, className }: { kind: IsoKind; look: IsoStyle; on?: boolean; className?: string }) {
  const k: Kit = { style: look, id: useId().replace(/:/g, '') }
  return (
    <svg className={cx(i.iso, className)} viewBox={VIEW[kind]} data-style={look} data-on={on || undefined} aria-hidden="true">
      <defs>
        <pattern id={`${k.id}-soft`} width={0.7} height={0.7} patternUnits="userSpaceOnUse" patternTransform="rotate(60)">
          <line x1={0} y1={0} x2={0} y2={0.7} className={i.hatch} />
        </pattern>
        <pattern id={`${k.id}-dense`} width={0.42} height={0.42} patternUnits="userSpaceOnUse" patternTransform="rotate(-30)">
          <line x1={0} y1={0} x2={0} y2={0.42} className={i.hatch} />
        </pattern>
        <filter id={`${k.id}-blur`} x="-30%" y="-30%" width="160%" height="160%">
          <feGaussianBlur stdDeviation={look === 'clay' ? 0.7 : 0.45} />
        </filter>
      </defs>
      {kind === 'review' ? <Review k={k} /> : kind === 'loop' ? <Loop k={k} /> : <Yours k={k} />}
    </svg>
  )
}

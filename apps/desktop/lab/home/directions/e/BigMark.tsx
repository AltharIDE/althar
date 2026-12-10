import { Light, LOGO_BORE, LOGO_SECTION } from '@althar/ui/foundations'

import s from './BigMark.module.css'

/*
 * Althar's mark, large, taken six ways from what it is: the section through an architect's triangular scale ruler,
 * bored through, a point of cobalt in the bore.
 *
 * - Drafted: drawn as an architect would, the construction under it (the triangle it's cut from, its hollows' arcs,
 *   the medians, the bore's centre) and its dimensions, then inked.
 * - Prism: the ruler itself, its length going back from the section, a scale graduated along its face.
 * - Contours: the section's outline going out from it, as contours do.
 * - Pressed: pressed into a card of paper, the point an enamel inlay.
 * - Window: the section as a window onto Althar's light, rising inside it.
 * - Facets: the section seen as a pyramid from above, its three faces lit from the upper left as the light goes round.
 */

export type BigMarkKind = 'drafted' | 'prism' | 'contours' | 'pressed' | 'window' | 'facets'

interface Point {
  readonly x: number
  readonly y: number
}

/** The section's corners on the mark's 24 grid, as the kit's halftone has them: its faces run 0→1, 2→3, 4→5, hollowed. */
const C: ReadonlyArray<Point> = [
  { x: 12.42, y: 5.53 },
  { x: 19.89, y: 18.47 },
  { x: 19.47, y: 19.2 },
  { x: 4.53, y: 19.2 },
  { x: 4.11, y: 18.47 },
  { x: 11.58, y: 5.53 },
]
const BORE: Point = { x: 12, y: 14.4 }
const R = 15.36
/** The triangle the section is cut from: its faces' chords, met. */
const APEX: ReadonlyArray<Point> = [
  { x: 12, y: 4.8 },
  { x: 20.31, y: 19.2 },
  { x: 3.69, y: 19.2 },
]

const at = (p: Point) => `${p.x.toFixed(3)} ${p.y.toFixed(3)}`
const plus = (p: Point, d: Point): Point => ({ x: p.x + d.x, y: p.y + d.y })
const mid = (a: Point, b: Point): Point => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 })
/** A face, hollowed, as the mark draws it: the way round the section, or back against it. */
const arc = (to: Point, back = false) => `A${R} ${R} 0 0 ${back ? 1 : 0} ${at(to)}`

/** The middle of the circle that hollows the face from `from` to `to`: beyond it, away from the bore. */
const hollowOf = (from: Point, to: Point): Point => {
  const dx = to.x - from.x
  const dy = to.y - from.y
  const length = Math.hypot(dx, dy)
  const middle = mid(from, to)
  let normal = { x: -dy / length, y: dx / length }
  if (normal.x * (middle.x - BORE.x) + normal.y * (middle.y - BORE.y) < 0) normal = { x: -normal.x, y: -normal.y }
  const off = Math.sqrt(R * R - (length / 2) ** 2)
  return { x: middle.x + normal.x * off, y: middle.y + normal.y * off }
}

/** The point in the bore, as the mark draws it. */
const Dot = ({ r = 0.8 }: { r?: number }) => <circle className={s.point} cx={BORE.x} cy={BORE.y} r={r} />

export function BigMark({ kind }: { kind: BigMarkKind }) {
  switch (kind) {
    case 'drafted':
      return <Drafted />
    case 'prism':
      return <Prism />
    case 'contours':
      return <Contours />
    case 'pressed':
      return <Pressed />
    case 'window':
      return <Window />
    case 'facets':
      return <Facets />
  }
}

/** Drawn as an architect would: the construction, the dimensions, then the ink. */
function Drafted() {
  const hollows = [
    [C[0]!, C[1]!],
    [C[2]!, C[3]!],
    [C[4]!, C[5]!],
  ].map(([from, to]) => hollowOf(from!, to!))
  // Each hollow's circle, a little past the face on both sides.
  const reach = (centre: Point, from: Point, to: Point) => {
    const a = Math.atan2(from.y - centre.y, from.x - centre.x)
    const b = Math.atan2(to.y - centre.y, to.x - centre.x)
    const spread = 0.24
    const start = { x: centre.x + R * Math.cos(a + (b > a ? -spread : spread)), y: centre.y + R * Math.sin(a + (b > a ? -spread : spread)) }
    const end = { x: centre.x + R * Math.cos(b + (b > a ? spread : -spread)), y: centre.y + R * Math.sin(b + (b > a ? spread : -spread)) }
    return `M${at(start)}A${R} ${R} 0 0 ${b > a ? 1 : 0} ${at(end)}`
  }
  const faces: ReadonlyArray<[Point, Point]> = [
    [C[0]!, C[1]!],
    [C[2]!, C[3]!],
    [C[4]!, C[5]!],
  ]
  return (
    <svg className={s.drafted} viewBox="-7 0 38 24.5" aria-hidden="true">
      <g className={s.construction}>
        <path className={s.dashed} style={{ animationDelay: '0ms' }} d={`M${at(APEX[0]!)}L${at(APEX[1]!)}L${at(APEX[2]!)}Z`} />
        {faces.map(([from, to], i) => (
          <path key={i} className={s.dashed} style={{ animationDelay: `${120 + i * 90}ms` }} d={reach(hollows[i]!, from, to)} />
        ))}
        {APEX.map((tip, i) => (
          <path key={i} className={s.thin} style={{ animationDelay: `${380 + i * 60}ms` }} d={`M${at(BORE)}L${at(tip)}`} />
        ))}
        <circle className={s.thin} style={{ animationDelay: '560ms' }} cx={BORE.x} cy={BORE.y} r={1.8} />
        <path
          className={s.thin}
          style={{ animationDelay: '600ms' }}
          d={`M${BORE.x - 3} ${BORE.y}H${BORE.x + 3}M${BORE.x} ${BORE.y - 3}V${BORE.y + 3}`}
        />
        {/* The width, under it */}
        <g className={s.dimension} style={{ animationDelay: '680ms' }}>
          <path d={`M4.11 20.5V22.6M19.89 20.5V22.6M4.11 21.9H19.89`} />
          <text x={12} y={23.9} textAnchor="middle">
            15.78
          </text>
        </g>
        {/* The height, beside it */}
        <g className={s.dimension} style={{ animationDelay: '740ms' }}>
          <path d={`M21.4 5.53H24.1M21.4 19.2H24.1M23.4 5.53V19.2`} />
          <text x={24.4} y={12.8}>
            13.67
          </text>
        </g>
        {/* The hollow's radius, off the left face */}
        <g className={s.dimension} style={{ animationDelay: '800ms' }}>
          <path d={`M${at(mid(C[4]!, C[5]!))}L3.2 9.6H-1.2`} />
          <text x={-1.2} y={9.1}>
            R 15.36
          </text>
        </g>
        <text className={s.angle} style={{ animationDelay: '820ms' }} x={13.6} y={4.4}>
          60°
        </text>
      </g>
      <path className={s.ink} d={LOGO_SECTION + LOGO_BORE} fillRule="evenodd" />
      <circle className={s.inkPoint} cx={BORE.x} cy={BORE.y} r={0.8} />
    </svg>
  )
}

/** The ruler itself: the section in front, its length going back, a scale along its face. */
function Prism() {
  const d: Point = { x: 15, y: -7.6 }
  const back = C.map((corner) => plus(corner, d))
  // The face that shows, hollowed: front edge, along, back edge, along again.
  const face = `M${at(C[0]!)}${arc(C[1]!)}L${at(back[1]!)}${arc(back[0]!, true)}Z`
  const top = `M${at(C[5]!)}L${at(C[0]!)}L${at(back[0]!)}L${at(back[5]!)}Z`
  const tip = `M${at(C[1]!)}L${at(C[2]!)}L${at(back[2]!)}L${at(back[1]!)}Z`
  // Graduations along the face's upper edge, toward its lower one: every tenth long, every fifth longer than the rest.
  const across = { x: C[1]!.x - C[0]!.x, y: C[1]!.y - C[0]!.y }
  const span = Math.hypot(across.x, across.y)
  const unit = { x: across.x / span, y: across.y / span }
  const ticks = Array.from({ length: 41 }, (_, i) => {
    const from = plus(C[0]!, { x: (d.x * (i + 2)) / 44, y: (d.y * (i + 2)) / 44 })
    const long = i % 10 === 0 ? 2.3 : i % 5 === 0 ? 1.5 : 0.9
    return `M${at(from)}L${at(plus(from, { x: unit.x * long, y: unit.y * long }))}`
  }).join('')
  const angle = (Math.atan2(d.y, d.x) * 180) / Math.PI
  const label = plus(C[1]!, { x: d.x * 0.08 - unit.x * 1.4, y: d.y * 0.08 - unit.y * 1.4 })
  return (
    <svg className={s.prism} viewBox="2.5 -4 34 25" aria-hidden="true">
      <path className={s.prismTop} d={top} />
      <path className={s.prismTip} d={tip} />
      <path className={s.prismFace} d={face} />
      <path className={s.ticks} d={ticks} />
      <text className={s.scale} transform={`translate(${at(label)}) rotate(${angle.toFixed(2)})`}>
        1:100
      </text>
      <path className={s.ink} d={LOGO_SECTION + LOGO_BORE} fillRule="evenodd" />
      <Dot />
    </svg>
  )
}

/** The section's outline going out from it, as contours do. */
function Contours() {
  const rings = 7
  return (
    <svg className={s.contours} viewBox="-22 -4 68 34" aria-hidden="true">
      {Array.from({ length: rings }, (_, i) => (
        <g key={i} className={s.contour} style={{ animationDelay: `${(-i * 10) / rings}s` }}>
          <path d={LOGO_SECTION} />
        </g>
      ))}
      <path className={s.ink} d={LOGO_SECTION + LOGO_BORE} fillRule="evenodd" />
      <Dot />
    </svg>
  )
}

/** Pressed into a card of paper, the point an enamel inlay. */
function Pressed() {
  return (
    <div className={s.card}>
      <svg className={s.pressed} viewBox="0 0 24 24" aria-hidden="true">
        <defs>
          <filter id="lab-pressed" x="-20%" y="-20%" width="140%" height="140%">
            {/* Shadow on the inside of the upper and left edges */}
            <feFlood className={s.pressShade} />
            <feComposite operator="out" in2="SourceAlpha" />
            <feOffset dx="0.28" dy="0.42" />
            <feGaussianBlur stdDeviation="0.32" result="shade" />
            <feComposite in="shade" in2="SourceAlpha" operator="in" result="inner" />
            {/* Light on the inside of the lower and right edges */}
            <feFlood className={s.pressLight} />
            <feComposite operator="out" in2="SourceAlpha" />
            <feOffset dx="-0.22" dy="-0.3" />
            <feGaussianBlur stdDeviation="0.22" result="lit" />
            <feComposite in="lit" in2="SourceAlpha" operator="in" result="edge" />
            <feMerge>
              <feMergeNode in="SourceGraphic" />
              <feMergeNode in="inner" />
              <feMergeNode in="edge" />
            </feMerge>
          </filter>
          <radialGradient id="lab-enamel" cx="0.35" cy="0.3" r="0.8">
            <stop offset="0" className={s.enamelLit} />
            <stop offset="1" className={s.enamelDeep} />
          </radialGradient>
        </defs>
        <path className={s.pressedFace} d={LOGO_SECTION + LOGO_BORE} fillRule="evenodd" filter="url(#lab-pressed)" />
        <circle cx={BORE.x} cy={BORE.y} r={1.05} fill="url(#lab-enamel)" />
        <circle className={s.gleam} cx={BORE.x - 0.34} cy={BORE.y - 0.38} r={0.28} />
      </svg>
    </div>
  )
}

/** The section as a window onto Althar's light, rising inside it. */
function Window() {
  return (
    <div className={s.window}>
      <svg width="0" height="0" aria-hidden="true" className={s.defs}>
        <clipPath id="lab-window" clipPathUnits="objectBoundingBox">
          <path d={LOGO_SECTION + LOGO_BORE} clipRule="evenodd" transform="scale(0.0416667)" />
        </clipPath>
      </svg>
      <div className={s.pane}>
        <Light height={1} />
      </div>
      <span className={s.windowPoint} />
    </div>
  )
}

/** Seen as a pyramid from above: three faces, lit from the upper left as the light goes round. */
function Facets() {
  const top = mid(C[5]!, C[0]!)
  const right = mid(C[1]!, C[2]!)
  const left = mid(C[3]!, C[4]!)
  const faces = [
    `M${at(BORE)}L${at(top)}L${at(C[0]!)}${arc(C[1]!)}L${at(right)}Z`,
    `M${at(BORE)}L${at(right)}L${at(C[2]!)}${arc(C[3]!)}L${at(left)}Z`,
    `M${at(BORE)}L${at(left)}L${at(C[4]!)}${arc(C[5]!)}L${at(top)}Z`,
  ]
  return (
    <svg className={s.facets} viewBox="2 3 20 19" aria-hidden="true">
      {faces.map((face, i) => (
        <path key={i} className={s.facet} style={{ animationDelay: `${(-i * 12) / 3}s` }} d={face} />
      ))}
      <circle className={s.bore} cx={BORE.x} cy={BORE.y} r={1.8} />
      <Dot />
    </svg>
  )
}

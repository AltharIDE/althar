import { Light, LOGO_BORE, LOGO_SECTION } from '@althar/ui/foundations'

import s from './BigMark.module.css'

/*
 * Althar's mark, large, taken two ways from what it is (the section through an architect's triangular scale
 * ruler, bored through, a point of cobalt in the bore), each in four takes.
 *
 * Drawn, as an architect would: the construction under it (the triangle it's cut from, its hollows' arcs, the
 * medians, the bore's centre) and its dimensions, then the ink.
 * - Drafted: on the page, the construction dashed.
 * - Sheet: on a drawing sheet, its zones round the edge and a title block in the corner, dated today.
 * - Pencil: on squared paper, the construction in cobalt pencil, overshooting as a hand's does, then inked over.
 * - Blueprint: white lines on a cobalt card.
 *
 * A window onto Althar's light, rising inside the section.
 * - Window: the section in ink, the light at its foot.
 * - Paper: the section in the page's own paper, a hairline round it.
 * - Screen: the light seen through a screen of dots in the section's shape.
 * - Glow: larger, its light spilling out round it and its point blooming, with no light at the page's foot.
 */

export type BigMarkKind = 'drafted' | 'sheet' | 'pencil' | 'blueprint' | 'window' | 'paper' | 'screen' | 'glow'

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
const mid = (a: Point, b: Point): Point => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 })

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

const FACES: ReadonlyArray<readonly [Point, Point]> = [
  [C[0]!, C[1]!],
  [C[2]!, C[3]!],
  [C[4]!, C[5]!],
]

/** A hollow's circle, from `from` to `to` on it, carried a little past both. */
const reach = (from: Point, to: Point, spread: number) => {
  const centre = hollowOf(from, to)
  const a = Math.atan2(from.y - centre.y, from.x - centre.x)
  const b = Math.atan2(to.y - centre.y, to.x - centre.x)
  const out = b > a ? spread : -spread
  const start = { x: centre.x + R * Math.cos(a - out), y: centre.y + R * Math.sin(a - out) }
  const end = { x: centre.x + R * Math.cos(b + out), y: centre.y + R * Math.sin(b + out) }
  return `M${at(start)}A${R} ${R} 0 0 ${b > a ? 1 : 0} ${at(end)}`
}

/** A straight line from `a` to `b`, carried `before` past `a` and `after` past `b`, as a hand overshoots. */
const past = (a: Point, b: Point, before: number, after: number) => {
  const length = Math.hypot(b.x - a.x, b.y - a.y)
  const d = { x: (b.x - a.x) / length, y: (b.y - a.y) / length }
  return `M${at({ x: a.x - d.x * before, y: a.y - d.y * before })}L${at({ x: b.x + d.x * after, y: b.y + d.y * after })}`
}

export function BigMark({ kind }: { kind: BigMarkKind }) {
  switch (kind) {
    case 'drafted':
      return <Drawing look="drafted" />
    case 'sheet':
      return <Sheet />
    case 'pencil':
      return (
        <div className={s.squared}>
          <Drawing look="pencil" />
        </div>
      )
    case 'blueprint':
      return (
        <div className={s.blueprintCard}>
          <Drawing look="blueprint" />
          <span className={s.blueprintNote}>Section A–A · 1:1</span>
        </div>
      )
    default:
      return <Window look={kind} />
  }
}

type Look = 'drafted' | 'pencil' | 'blueprint'
const LOOK: Record<Look, string | undefined> = { drafted: s.drafted, pencil: s.pencil, blueprint: s.blueprint }

/** Drawn as an architect would: the construction, the dimensions, then the ink. */
function Drawing({ look, className }: { look: Look; className?: string }) {
  const pencil = look === 'pencil'
  // In pencil each line is drawn along its length; otherwise the construction is dashed, the medians and bore fine.
  const line = pencil ? s.pencilLine : s.dashed
  const fine = pencil ? s.pencilLine : s.thin
  const drawn = pencil ? { pathLength: 1 } : {}
  const triangle = pencil
    ? APEX.map((from, i) => past(from, APEX[(i + 1) % 3]!, 1.1, 1.4)).join('')
    : `M${at(APEX[0]!)}L${at(APEX[1]!)}L${at(APEX[2]!)}Z`
  return (
    <svg className={`${s.drawing} ${LOOK[look] ?? ''} ${className ?? ''}`} viewBox="-7 0 38 24.5" aria-hidden="true">
      <g className={s.construction}>
        <path className={line} style={{ animationDelay: '0ms' }} d={triangle} {...drawn} />
        {FACES.map(([from, to], i) => (
          <path
            key={i}
            className={line}
            style={{ animationDelay: `${120 + i * 90}ms` }}
            d={reach(from, to, pencil ? 0.3 : 0.24)}
            {...drawn}
          />
        ))}
        {APEX.map((tip, i) => (
          <path
            key={i}
            className={fine}
            style={{ animationDelay: `${380 + i * 60}ms` }}
            d={pencil ? past(BORE, tip, 0, 1.2) : `M${at(BORE)}L${at(tip)}`}
            {...drawn}
          />
        ))}
        <circle className={fine} style={{ animationDelay: '560ms' }} cx={BORE.x} cy={BORE.y} r={1.8} {...drawn} />
        <path
          className={fine}
          style={{ animationDelay: '600ms' }}
          d={`M${BORE.x - 3} ${BORE.y}H${BORE.x + 3}M${BORE.x} ${BORE.y - 3}V${BORE.y + 3}`}
          {...drawn}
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

const ZONES = { across: ['A', 'B', 'C', 'D'], down: ['1', '2'] } as const

/** Drafted on a drawing sheet: its zones round the edge, a title block in the corner, dated today. */
function Sheet() {
  const today = new Date().toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' })
  return (
    <div className={s.sheet} aria-hidden="true">
      {(['top', 'bottom'] as const).map((edge) => (
        <div key={edge} className={`${s.zonesAcross} ${s[edge] ?? ''}`}>
          {ZONES.across.map((zone) => (
            <span key={zone}>{zone}</span>
          ))}
        </div>
      ))}
      {(['left', 'right'] as const).map((edge) => (
        <div key={edge} className={`${s.zonesDown} ${s[edge] ?? ''}`}>
          {ZONES.down.map((zone) => (
            <span key={zone}>{zone}</span>
          ))}
        </div>
      ))}
      <div className={s.frame}>
        <Drawing look="drafted" className={s.sheetDrawing} />
        <div className={s.titleBlock}>
          <div className={s.titleName}>Althar</div>
          <div className={s.titleWide}>
            <span>Drawing</span>Section through the scale
          </div>
          <div>
            <span>Scale</span>1:1
          </div>
          <div>
            <span>Sheet</span>1 of 1
          </div>
          <div className={s.titleWide}>
            <span>Drawn</span>
            {today}
          </div>
        </div>
      </div>
    </div>
  )
}

type WindowLook = 'window' | 'paper' | 'screen' | 'glow'
const WINDOW: Record<WindowLook, string | undefined> = { window: s.inInk, paper: s.onPaper, screen: s.screen, glow: s.glow }

/** The section as a window onto Althar's light, rising inside it. */
function Window({ look }: { look: WindowLook }) {
  const id = `lab-window-${look}`
  const clip = { clipPath: `url(#${id})` }
  return (
    <div className={`${s.window} ${WINDOW[look] ?? ''}`}>
      <svg width="0" height="0" aria-hidden="true" className={s.defs}>
        <clipPath id={id} clipPathUnits="objectBoundingBox">
          <path d={LOGO_SECTION + LOGO_BORE} clipRule="evenodd" transform="scale(0.0416667)" />
        </clipPath>
      </svg>
      {look === 'glow' && (
        // The same light again, blurred behind, so it spills out round the section.
        <div className={s.bloom}>
          <div className={s.bloomPane} style={clip}>
            <div className={s.raised}>
              <Light height={1} />
            </div>
          </div>
        </div>
      )}
      {look === 'screen' && <div className={s.panel} style={clip} />}
      <div className={s.pane} style={clip}>
        {/* Y stands the light at the window's foot; its takes raise it to the arms', where its cobalt shows. */}
        {look === 'window' ? (
          <Light height={1} />
        ) : (
          <div className={s.raised}>
            <Light height={1} />
          </div>
        )}
      </div>
      {look === 'paper' && (
        <svg className={s.outline} viewBox="0 0 24 24" aria-hidden="true">
          <path d={LOGO_SECTION + LOGO_BORE} fillRule="evenodd" />
        </svg>
      )}
      <span className={s.windowPoint} />
    </div>
  )
}

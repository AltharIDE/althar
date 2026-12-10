import { f, GROUND, type Ground, icon, MARK, markAt, place, rng, scope, SECTION } from './tile'

/*
 * Cut paper: First snow and Silent night redone. Layers of paper stacked in a shallow box, each throwing a soft
 * shadow on the one behind: the sky, hills either side, the ground the mark stands on, a bank in front, and
 * snowflakes cut from paper. The mark stands whole in the valley, never buried; snow has settled on its tip as it
 * would on a peak. In the Dock: cobalt, the mark, and white below it.
 */

interface Night {
  readonly ground: Ground
  readonly sky: readonly [string, string]
  /** The hills, back to front. */
  readonly snow: readonly [string, string, string]
  readonly shade: string
  readonly mark: readonly [string, string]
  readonly lit: boolean
}

const DUSK: Night = {
  ground: GROUND.cobalt,
  sky: ['#4252ff', '#2232e4'],
  snow: ['#d7ddff', '#eef1ff', '#ffffff'],
  shade: '#0a1290',
  mark: ['#f6f0e2', '#e4dbc6'],
  lit: false,
}
const NIGHT: Night = {
  ground: GROUND.lapis,
  sky: ['#1b2596', '#0c1259'],
  snow: ['#bfc6ea', '#dde2f6', '#f2f4fc'],
  shade: '#020530',
  mark: ['#f3ecdc', '#d9cfb8'],
  lit: true,
}

const P = markAt(512, 462, 29.5)
const FOOT = P.ty + 19.2 * P.s

/** A curve across the tile through (x, y) points, smoothed, closed along the bottom. */
const hill = (pts: ReadonlyArray<readonly [number, number]>): string => {
  let d = `M${pts[0]![0]} ${pts[0]![1]}`
  for (let i = 1; i < pts.length; i++) {
    const [x0, y0] = pts[i - 1]!
    const [x1, y1] = pts[i]!
    const mx = (x0 + x1) / 2
    d += `C${f(mx)} ${f(y0)} ${f(mx)} ${f(y1)} ${f(x1)} ${f(y1)}`
  }
  return `${d}L940 940L84 940Z`
}

/** A snowflake cut from folded paper: six arms, each with two pairs of branches. */
const flake = (r: number): string => {
  const arm = (a: number) => {
    const c = Math.cos(a)
    const s = Math.sin(a)
    const at = (u: number, v: number) => `${f(u * c - v * s)} ${f(u * s + v * c)}`
    const w = r * 0.085
    const b = r * 0.36
    return (
      `M${at(0, -w)}L${at(r, -w * 0.6)}L${at(r, w * 0.6)}L${at(0, w)}Z` +
      `M${at(r * 0.42, -w * 0.5)}L${at(r * 0.42 + b * 0.7, -b * 0.7)}L${at(r * 0.42 + b * 0.7 + w, -b * 0.7 + w)}L${at(r * 0.5, 0)}Z` +
      `M${at(r * 0.42, w * 0.5)}L${at(r * 0.42 + b * 0.7, b * 0.7)}L${at(r * 0.42 + b * 0.7 + w, b * 0.7 - w)}L${at(r * 0.5, 0)}Z` +
      `M${at(r * 0.66, -w * 0.5)}L${at(r * 0.66 + b * 0.45, -b * 0.45)}L${at(r * 0.66 + b * 0.45 + w, -b * 0.45 + w)}L${at(r * 0.72, 0)}Z` +
      `M${at(r * 0.66, w * 0.5)}L${at(r * 0.66 + b * 0.45, b * 0.45)}L${at(r * 0.66 + b * 0.45 + w, b * 0.45 - w)}L${at(r * 0.72, 0)}Z`
    )
  }
  let d = ''
  for (let i = 0; i < 6; i++) d += arm((i * Math.PI) / 3 - Math.PI / 2)
  return (
    d + `M${f(-r * 0.16)} 0a${f(r * 0.16)} ${f(r * 0.16)} 0 1 0 ${f(r * 0.32)} 0a${f(r * 0.16)} ${f(r * 0.16)} 0 1 0 ${f(-r * 0.32)} 0Z`
  )
}

/** Where the big flakes hang, and how large each is. */
const FLAKES: ReadonlyArray<readonly [number, number, number, number]> = [
  [214, 236, 50, 12],
  [812, 318, 40, -8],
  [178, 488, 30, 20],
  [846, 548, 26, 4],
]

/** Whether a point is clear of the mark, with room round it. */
const clear = (x: number, y: number, room: number) => {
  const u = (x - P.tx) / P.s
  const v = (y - P.ty) / P.s
  const half = 1.1 + ((v - 5.53) / 13.67) * 7.9
  return v < 5.53 - room / P.s || v > 19.2 + room / P.s || Math.abs(u - 12) > half + room / P.s
}

function scene(night: Night): string {
  const q = scope()
  const rand = rng(night.lit ? 1224 : 1201)
  // Snow too small to cut: dots in three sizes, scattered evenly, clear of the mark, the big flakes and the hills.
  const dots: Array<readonly [number, number, number]> = []
  for (let tries = 0; dots.length < 40 && tries < 4000; tries++) {
    const x = 120 + rand() * 784
    const y = 120 + rand() * 560
    const r = [5, 7.5, 11][Math.floor(rand() * 3)]!
    if (!clear(x, y, 26)) continue
    if (y > 500 && (x < 300 || x > 724)) continue
    if (FLAKES.some(([fx, fy, fr]) => Math.hypot(x - fx, y - fy) < fr + 34)) continue
    if (dots.some(([dx, dy]) => Math.hypot(x - dx, y - dy) < 58)) continue
    dots.push([x, y, r])
  }
  const flakes = FLAKES.map(([x, y, r, a]) => `<path d="${flake(r)}" transform="translate(${x} ${y}) rotate(${a})" fill="#fff"/>`).join('')
  const dotted = dots.map(([x, y, r]) => `<circle cx="${f(x)}" cy="${f(y)}" r="${r}" fill="#fff" opacity="${r < 6 ? 0.75 : 1}"/>`).join('')

  // The hills behind keep below the mark's arms, so it stands against the sky all the way down.
  const back = hill([
    [84, 622],
    [164, 612],
    [262, 690],
    [380, 744],
    [640, 744],
    [772, 684],
    [862, 630],
    [940, 640],
  ])
  const ground = hill([
    [84, 744],
    [220, 712],
    [330, FOOT + 6],
    [512, FOOT + 1],
    [694, FOOT + 8],
    [806, 718],
    [940, 750],
  ])
  const front = hill([
    [84, 826],
    [250, 800],
    [420, 832],
    [604, 814],
    [780, 842],
    [940, 806],
  ])
  // Snow on the peak: the mark's tip down to a soft scalloped edge, the silhouette left as it is.
  const capEdge = (() => {
    let d = 'M3 0L21 0L'
    const pts: string[] = []
    for (let i = 0; i <= 40; i++) {
      const u = 21 - (18 * i) / 40
      const v = 7.7 + 0.32 * Math.cos((u - 12) * 3.1 + 0.4) + 0.1 * Math.sin(u * 6.3)
      pts.push(`${f(u)} ${f(v)}`)
    }
    d += pts.join('L') + 'Z'
    return d
  })()
  const lamp = night.lit
    ? `<circle cx="12" cy="14.4" r="3.4" fill="url(#${q}-halo)"/><circle cx="12" cy="14.4" r="1.8" fill="url(#${q}-lamp)"/>`
    : ''
  const stars = night.lit
    ? [
        [300, 196, 9],
        [700, 176, 7],
        [612, 260, 5],
        [404, 300, 6],
      ]
        .map(
          ([x, y, r]) =>
            `<path d="M${x} ${y! - r!}Q${x} ${y} ${x! + r!} ${y}Q${x} ${y} ${x} ${y! + r!}Q${x} ${y} ${x! - r!} ${y}Q${x} ${y} ${x} ${y! - r!}Z" fill="#ffe9a8"/>`,
        )
        .join('')
    : ''
  const defs = `<linearGradient id="${q}-sky" x1="0" y1="0" x2="0.2" y2="1"><stop offset="0" stop-color="${night.sky[0]}"/><stop offset="1" stop-color="${night.sky[1]}"/></linearGradient>
<linearGradient id="${q}-mk" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${night.mark[0]}"/><stop offset="1" stop-color="${night.mark[1]}"/></linearGradient>
<filter id="${q}-cast" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur in="SourceAlpha" stdDeviation="7" result="b"/><feOffset in="b" dy="7" result="o"/><feFlood flood-color="${night.shade}" flood-opacity="0.42"/><feComposite in2="o" operator="in"/><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>
<filter id="${q}-marksh" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur in="SourceAlpha" stdDeviation="0.16" result="b"/><feOffset in="b" dy="0.2" result="o"/><feFlood flood-color="${night.shade}" flood-opacity="0.45"/><feComposite in2="o" operator="in"/><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>
<filter id="${q}-castsm" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur in="SourceAlpha" stdDeviation="2.6" result="b"/><feOffset in="b" dy="3.5" result="o"/><feFlood flood-color="${night.shade}" flood-opacity="0.38"/><feComposite in2="o" operator="in"/><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>
<filter id="${q}-capsh" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur in="SourceAlpha" stdDeviation="0.09" result="b"/><feOffset in="b" dy="0.12" result="o"/><feFlood flood-color="#3a3020" flood-opacity="0.35"/><feComposite in2="o" operator="in"/><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>
<filter id="${q}-blur"><feGaussianBlur stdDeviation="9"/></filter>
<clipPath id="${q}-sec"><path d="${SECTION}"/></clipPath>
<radialGradient id="${q}-halo"><stop offset="0.45" stop-color="#ffcf6a" stop-opacity="0.55"/><stop offset="1" stop-color="#ffcf6a" stop-opacity="0"/></radialGradient>
<radialGradient id="${q}-lamp" cx="0.5" cy="0.45" r="0.6"><stop offset="0" stop-color="#fff6d8"/><stop offset="0.6" stop-color="#ffd677"/><stop offset="1" stop-color="#f0a83a"/></radialGradient>
<radialGradient id="${q}-low" cx="0.5" cy="0.62" r="0.55"><stop offset="0" stop-color="#fff" stop-opacity="${night.lit ? 0.06 : 0.14}"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>`
  const mark = `<g transform="${place(P)}">${lamp}<g filter="url(#${q}-marksh)"><path d="${MARK}" fill-rule="evenodd" fill="url(#${q}-mk)"/></g><g clip-path="url(#${q}-sec)" filter="url(#${q}-capsh)"><path d="${capEdge}" fill="#fff"/></g></g>`
  // Where the mark's feet press the snow.
  const prints = [P.tx + 4.6 * P.s, P.tx + 19.4 * P.s]
    .map((x) => `<ellipse cx="${f(x)}" cy="${f(FOOT + 2)}" rx="34" ry="7" fill="${night.shade}" opacity="0.32" filter="url(#${q}-blur)"/>`)
    .join('')
  // Pines on the hills either side, cut from the same paper as the hill they stand on, snow on their boughs.
  const pine = (x: number, y: number, h: number) => {
    const w = h * 0.5
    let d = ''
    for (let k = 0; k < 3; k++) {
      const top = y - h + k * h * 0.26
      const half = w * (0.5 + k * 0.25)
      d += `M${f(x)} ${f(top)}L${f(x + half)} ${f(top + h * 0.42)}L${f(x - half)} ${f(top + h * 0.42)}Z`
    }
    return `${d}M${f(x - h * 0.05)} ${f(y - h * 0.1)}h${f(h * 0.1)}v${f(h * 0.14)}h${f(-h * 0.1)}Z`
  }
  const pines = (fill: string) =>
    `<g filter="url(#${q}-castsm)"><path d="${pine(150, 640, 120)}${pine(222, 662, 86)}${pine(880, 662, 110)}${pine(816, 690, 76)}" fill="${fill}"/></g>`
  const body =
    `<rect x="100" y="100" width="824" height="824" fill="url(#${q}-sky)"/><rect x="100" y="100" width="824" height="824" fill="url(#${q}-low)"/>` +
    stars +
    `<g filter="url(#${q}-castsm)">${flakes}${dotted}</g>` +
    pines(night.snow[0]) +
    `<g filter="url(#${q}-cast)"><path d="${back}" fill="${night.snow[0]}"/></g>` +
    `<g filter="url(#${q}-cast)"><path d="${ground}" fill="${night.snow[1]}"/></g>` +
    prints +
    mark +
    `<g filter="url(#${q}-cast)"><path d="${front}" fill="${night.snow[2]}"/></g>`
  return icon(q, night.ground, { defs, body })
}

export const paperSnow = (): string => scene(DUSK)
export const paperNight = (): string => scene(NIGHT)

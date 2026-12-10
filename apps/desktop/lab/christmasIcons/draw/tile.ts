/*
 * What every icon of the lab stands on: Apple's 1024 grid, the tile the icons Settings offers are cut to, its light,
 * rim and shadow, and the mark from its own geometry (brand/src/drawing/geometry.ts). The same as the drawings the
 * Christmas six were made with (the project's christmas-icon canvas), so a new icon sits beside them in the Dock.
 */

export const TILE =
  'M624.00 100.00L682.87 100.08L705.87 100.31L723.26 100.69L737.77 101.22L750.43 101.91L761.76 102.76L772.09 103.76L781.61 104.91L790.47 106.22L798.75 107.69L806.53 109.32L813.88 111.10L820.83 113.05L827.43 115.15L833.70 117.42L839.66 119.86L845.34 122.47L850.76 125.24L855.93 128.19L860.85 131.31L865.55 134.62L870.03 138.10L874.30 141.77L878.36 145.64L882.23 149.70L885.90 153.97L889.38 158.45L892.69 163.15L895.81 168.07L898.76 173.24L901.53 178.66L904.14 184.34L906.58 190.30L908.85 196.57L910.95 203.17L912.90 210.12L914.68 217.47L916.31 225.25L917.78 233.53L919.09 242.39L920.24 251.91L921.24 262.24L922.09 273.57L922.78 286.23L923.31 300.74L923.69 318.13L923.92 341.13L924.00 400.00L924.00 624.00L923.92 682.87L923.69 705.87L923.31 723.26L922.78 737.77L922.09 750.43L921.24 761.76L920.24 772.09L919.09 781.61L917.78 790.47L916.31 798.75L914.68 806.53L912.90 813.88L910.95 820.83L908.85 827.43L906.58 833.70L904.14 839.66L901.53 845.34L898.76 850.76L895.81 855.93L892.69 860.85L889.38 865.55L885.90 870.03L882.23 874.30L878.36 878.36L874.30 882.23L870.03 885.90L865.55 889.38L860.85 892.69L855.93 895.81L850.76 898.76L845.34 901.53L839.66 904.14L833.70 906.58L827.43 908.85L820.83 910.95L813.88 912.90L806.53 914.68L798.75 916.31L790.47 917.78L781.61 919.09L772.09 920.24L761.76 921.24L750.43 922.09L737.77 922.78L723.26 923.31L705.87 923.69L682.87 923.92L624.00 924.00L400.00 924.00L341.13 923.92L318.13 923.69L300.74 923.31L286.23 922.78L273.57 922.09L262.24 921.24L251.91 920.24L242.39 919.09L233.53 917.78L225.25 916.31L217.47 914.68L210.12 912.90L203.17 910.95L196.57 908.85L190.30 906.58L184.34 904.14L178.66 901.53L173.24 898.76L168.07 895.81L163.15 892.69L158.45 889.38L153.97 885.90L149.70 882.23L145.64 878.36L141.77 874.30L138.10 870.03L134.62 865.55L131.31 860.85L128.19 855.93L125.24 850.76L122.47 845.34L119.86 839.66L117.42 833.70L115.15 827.43L113.05 820.83L111.10 813.88L109.32 806.53L107.69 798.75L106.22 790.47L104.91 781.61L103.76 772.09L102.76 761.76L101.91 750.43L101.22 737.77L100.69 723.26L100.31 705.87L100.08 682.87L100.00 624.00L100.00 400.00L100.08 341.13L100.31 318.13L100.69 300.74L101.22 286.23L101.91 273.57L102.76 262.24L103.76 251.91L104.91 242.39L106.22 233.53L107.69 225.25L109.32 217.47L111.10 210.12L113.05 203.17L115.15 196.57L117.42 190.30L119.86 184.34L122.47 178.66L125.24 173.24L128.19 168.07L131.31 163.15L134.62 158.45L138.10 153.97L141.77 149.70L145.64 145.64L149.70 141.77L153.97 138.10L158.45 134.62L163.15 131.31L168.07 128.19L173.24 125.24L178.66 122.47L184.34 119.86L190.30 117.42L196.57 115.15L203.17 113.05L210.12 111.10L217.47 109.32L225.25 107.69L233.53 106.22L242.39 104.91L251.91 103.76L262.24 102.76L273.57 101.91L286.23 101.22L300.74 100.69L318.13 100.31L341.13 100.08L400.00 100.00Z'

/** The ruler's section and its bore, on the mark's 24 grid; even-odd cuts the bore. */
export const SECTION =
  'M12.42 5.53A15.36 15.36 0 0 0 19.89 18.47L19.47 19.2A15.36 15.36 0 0 0 4.53 19.2L4.11 18.47A15.36 15.36 0 0 0 11.58 5.53Z'
export const BORE = 'M10.2 14.4a1.8 1.8 0 1 0 3.6 0a1.8 1.8 0 1 0 -3.6 0Z'
export const MARK = SECTION + BORE
export const POINT = { cx: 12, cy: 14.4, r: 0.8 } as const
const R_FACE = 15.36

/** Where the mark sits: its grid's origin on the tile and its scale. */
export interface Place {
  readonly tx: number
  readonly ty: number
  readonly s: number
}

/** Where the icons Settings offers put the mark on cobalt. */
export const ON_COBALT: Place = { tx: 140, ty: 134.69, s: 31 }

/** The mark at scale `s`, its middle (the centre of its height) at (cx, cy). */
export const markAt = (cx: number, cy: number, s: number): Place => ({ tx: cx - 12 * s, ty: cy - 12.365 * s, s })

export const f = (n: number): number => +n.toFixed(2)
export const place = (P: Place, dx = 0, dy = 0): string => `translate(${f(P.tx + dx)} ${f(P.ty + dy)}) scale(${P.s})`
/** A point on the mark's grid, on the tile. */
export const px =
  (P: Place) =>
  ([u, v]: readonly [number, number]): [number, number] => [P.tx + P.s * u, P.ty + P.s * v]

/** The same random numbers every time, for a seed. */
export function rng(seed: number): () => number {
  return () => {
    seed |= 0
    seed = (seed + 0x6d2b79f5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

export interface Ground {
  readonly a: string
  readonly b: string
  /** How far the ground's fall leans to the right. */
  readonly x2: number
  readonly rim: string
  readonly edge: string
}

export const GROUND = {
  cobalt: { a: '#3a49ff', b: '#2230e6', x2: 0.35, rim: 'rgba(255,255,255,0.22)', edge: 'rgba(0,0,0,0.18)' },
  lapis: { a: '#1f2bd0', b: '#121a8f', x2: 0.35, rim: 'rgba(255,255,255,0.22)', edge: 'rgba(0,0,0,0.18)' },
  paper: { a: '#fbfaf6', b: '#ebe7dc', x2: 0, rim: 'rgba(255,255,255,0.9)', edge: 'rgba(60,50,30,0.22)' },
  ink: { a: '#26262c', b: '#121215', x2: 0, rim: 'rgba(255,255,255,0.14)', edge: 'rgba(0,0,0,0.5)' },
  red: { a: '#d8303a', b: '#a8141e', x2: 0.35, rim: 'rgba(255,255,255,0.24)', edge: 'rgba(0,0,0,0.2)' },
  green: { a: '#23774a', b: '#11502f', x2: 0.35, rim: 'rgba(255,255,255,0.2)', edge: 'rgba(0,0,0,0.25)' },
} satisfies Record<string, Ground>

let ids = 0
/** A prefix for one icon's ids, so many icons can sit inline on one page without their gradients crossing. */
export const scope = (): string => `x${(ids++).toString(36)}`

/**
 * An icon: the tile in its ground, what is drawn on it clipped to it, and what stands over its edge. `q` scopes the
 * icon's ids; everything the icon defines names itself `${q}-…`.
 */
export function icon(
  q: string,
  ground: Ground,
  { body = '', over = '', defs = '', light = true }: { body?: string; over?: string; defs?: string; light?: boolean },
): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><defs>
<clipPath id="${q}-body"><path d="${TILE}"/></clipPath>
<filter id="${q}-drop" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur in="SourceAlpha" stdDeviation="14"/><feOffset dy="10"/><feComponentTransfer><feFuncA type="linear" slope="0.28"/></feComponentTransfer><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>
<linearGradient id="${q}-light" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="0.16"/><stop offset="0.45" stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity="0.10"/></linearGradient>
<linearGradient id="${q}-g" x1="0" y1="0" x2="${ground.x2}" y2="1"><stop offset="0" stop-color="${ground.a}"/><stop offset="1" stop-color="${ground.b}"/></linearGradient>
<linearGradient id="${q}-p" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fbf9f3"/><stop offset="1" stop-color="#e9e4d6"/></linearGradient>
<filter id="${q}-sh" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur in="SourceAlpha" stdDeviation="0.35"/><feOffset dy="0.35"/><feComponentTransfer><feFuncA type="linear" slope="0.35"/></feComponentTransfer><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>
${defs}</defs>
<g filter="url(#${q}-drop)">
<path d="${TILE}" fill="url(#${q}-g)"/>
<g clip-path="url(#${q}-body)">${body}${light ? `<rect x="100" y="100" width="824" height="824" fill="url(#${q}-light)"/>` : ''}</g>
<path d="${TILE}" fill="none" stroke="${ground.rim}" stroke-width="2.5" clip-path="url(#${q}-body)"/>
<path d="${TILE}" fill="none" stroke="${ground.edge}" stroke-width="1"/>
${over}
</g></svg>`
}

/* ---- the mark's faces, for drawing along them ------------------------------------- */

/** The three faces: arcs of radius 15.36 whose centres lie outside the mark. Upper right, base, upper left. */
export const FACES: ReadonlyArray<readonly [readonly [number, number], readonly [number, number]]> = [
  [
    [12.42, 5.53],
    [19.89, 18.47],
  ],
  [
    [19.47, 19.2],
    [4.53, 19.2],
  ],
  [
    [4.11, 18.47],
    [11.58, 5.53],
  ],
]

function arcCentre([x1, y1]: readonly [number, number], [x2, y2]: readonly [number, number], r: number): [number, number] {
  const xp = (x1 - x2) / 2
  const yp = (y1 - y2) / 2
  const d2 = xp * xp + yp * yp
  const k = -Math.sqrt(Math.max(0, (r * r - d2) / d2))
  return [k * yp + (x1 + x2) / 2, -k * xp + (y1 + y2) / 2]
}

/** A point on a face at t (0..1), moved off it by `out` grid units: out of the mark where positive. */
export function onFace(face: (typeof FACES)[number], t: number, out = 0): [number, number] {
  const [A, B] = face
  const [cx, cy] = arcCentre(A, B, R_FACE)
  const a1 = Math.atan2(A[1] - cy, A[0] - cx)
  const a2 = Math.atan2(B[1] - cy, B[0] - cx)
  let d = a2 - a1
  while (d > Math.PI) d -= 2 * Math.PI
  while (d < -Math.PI) d += 2 * Math.PI
  const a = a1 + d * t
  const r = R_FACE - out
  return [cx + r * Math.cos(a), cy + r * Math.sin(a)]
}

export const poly = (pts: ReadonlyArray<readonly [number, number]>): string => 'M' + pts.map(([x, y]) => `${f(x)} ${f(y)}`).join('L') + 'Z'

const CENTRES = FACES.map(([A, B]) => arcCentre(A, B, R_FACE))
/** How deep a point on the grid is in the section, by its faces: negative outside. */
export const depth = ([x, y]: readonly [number, number]): number =>
  Math.min(...CENTRES.map(([cx, cy]) => Math.hypot(x - cx, y - cy) - R_FACE))

/**
 * The section's outline moved `d` grid units in, as a stitch line runs inside a cut edge: each face moved in, cut
 * where it comes within `d` of another, and the three joined across the tips. On the grid.
 */
export const insetOutline = (d: number): ReadonlyArray<[number, number]> => {
  const pts: Array<[number, number]> = []
  for (const face of FACES)
    for (let i = 0; i <= 120; i++) {
      const p = onFace(face, i / 120, -d)
      if (depth(p) >= d - 0.01) pts.push(p)
    }
  return pts
}

/* ---- what is in the mark, for drawing it in stitches ------------------------------- */

let probe: { ctx: CanvasRenderingContext2D; mark: Path2D; section: Path2D; bore: Path2D } | null = null
const probed = () => {
  if (probe === null) {
    const ctx = document.createElement('canvas').getContext('2d')
    if (ctx === null) throw new Error('No 2D canvas to find the mark with')
    probe = { ctx, mark: new Path2D(MARK), section: new Path2D(SECTION), bore: new Path2D(BORE) }
  }
  return probe
}

/** Whether a point on the tile is in the mark (the bore is not). */
export const inMark = (P: Place, x: number, y: number): boolean => {
  const { ctx, mark } = probed()
  return ctx.isPointInPath(mark, (x - P.tx) / P.s, (y - P.ty) / P.s, 'evenodd')
}

/** How much of a cell is in the mark, 0 to 1, sampled n × n. */
export const cover = (P: Place, x: number, y: number, w: number, h: number, n = 4): number => {
  let hit = 0
  for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) if (inMark(P, x + ((i + 0.5) * w) / n, y + ((j + 0.5) * h) / n)) hit++
  return hit / (n * n)
}

/** The mark on paper, as the icons on cobalt draw it. */
export const markPaper = (q: string, P: Place): string =>
  `<g transform="${place(P)}" filter="url(#${q}-sh)"><path d="${MARK}" fill-rule="evenodd" fill="url(#${q}-p)"/></g>`

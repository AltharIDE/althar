import { band, COLS, KNIT_MARK, knitted, motif, ROWS } from './knit'
import { cover, GROUND, scope } from './tile'

/*
 * The knitted set's new jumpers. Each keeps Jumper's needles, its mark and where its bands sit, and changes its yarn
 * and its pattern: Cranberry and Spruce are Jumper in red and in green, and First snow and Silent night are a jumper
 * with snow falling over the mark and lying at its hem, in place of the bands.
 */

const W = 824 / COLS
const H = 824 / ROWS
const CREAM = ['#fbf8ef', '#ddd6c6'] as const

/** Which cells the mark covers, and which are within a stitch of it, so snow keeps clear of its edge. */
const nearMark = (() => {
  let grid: ReadonlyArray<ReadonlyArray<boolean>> | null = null
  return (r: number, c: number): boolean => {
    if (grid === null) {
      const covered = Array.from({ length: ROWS }, (_, rr) =>
        Array.from({ length: COLS }, (_, cc) => cover(KNIT_MARK, 100 + cc * W, 100 + rr * H, W, H) >= 5 / 16),
      )
      grid = covered.map((row, rr) =>
        row.map((_, cc) => {
          for (let i = -1; i <= 1; i++) for (let j = -1; j <= 1; j++) if (covered[rr + i]?.[cc + j] === true) return true
          return false
        }),
      )
    }
    return grid[r]?.[c] === true
  }
})()

/* ---- Cranberry: Jumper in red, with green rules and snowflakes for trees --------------------- */

const FLAKE3 = ['X.X', '.X.', 'X.X']
const DOT = ['...', '.X.', '...']

export const cranberry = (): string =>
  knitted(scope(), GROUND.red, {
    gap: '#3f040b',
    yarns: { g: ['#e0414a', '#b9222c'], m: CREAM, r: ['#2f9358', '#1c6c3d'], p: CREAM, d: ['#2f9358', '#1c6c3d'] },
    pattern: (r, c) =>
      band(2, FLAKE3, 6, 'r', 'p', { rows: DOT, kind: 'd' })(r, c) ?? band(ROWS - 9, FLAKE3, 6, 'r', 'p', { rows: DOT, kind: 'd' })(r, c),
  })

/* ---- Spruce: Jumper in green, with red rules and a row of trees -------------------------------- */

const TREE = ['..X..', '.XXX.', 'XXXXX']

export const spruce = (): string =>
  knitted(scope(), GROUND.green, {
    gap: '#041a0c',
    yarns: { g: ['#2c8a53', '#1b6339'], m: CREAM, r: ['#e0434c', '#b02a33'], p: CREAM, d: ['#e0434c', '#b02a33'] },
    pattern: (r, c) => band(2, TREE, 7, 'r', 'p')(r, c) ?? band(ROWS - 9, TREE, 7, 'r', 'p')(r, c),
  })

/* ---- First snow: snow falling on the jumper, lying along its hem -------------------------------- */

const FLAKE5 = motif(['..X..', 'X.X.X', '.XXX.', 'X.X.X', '..X..'])
/** Big flakes, where they fall: clear of the mark and of each other. */
const FLAKES: ReadonlyArray<readonly [number, number]> = [
  [5, 6],
  [8, 33],
  [17, 3],
  [21, 37],
  [30, 7],
]

/** The hem of snow: its top, in rows, along the jumper. */
const drift = (c: number): number => 42.6 + 1.1 * Math.sin(c * 0.42 + 0.6) + 0.6 * Math.sin(c * 0.9 + 2.1)

const snowfall = (r: number, c: number): string | null => {
  if (r >= drift(c)) return r <= drift(c) + 1 ? 'w' : 's'
  if (r >= 5 && r <= 11 && Math.abs(c - 20) <= 3) return null
  for (const [fr, fc] of FLAKES) if (FLAKE5(r - fr + 2, c - fc)) return 'w'
  // The fine snow: a stitch here and there on a loose lattice, every other row of it shifted by half.
  const lane = Math.floor(r / 4)
  if (r % 4 === 1 && (c + lane * 3) % 6 === 2 && !nearMark(r, c)) {
    if (FLAKES.some(([fr, fc]) => Math.abs(r - fr) <= 3 && Math.abs(c - fc) <= 3)) return null
    return 'w'
  }
  return null
}

export const snowKnit = (): string =>
  knitted(scope(), GROUND.cobalt, {
    gap: '#141ea8',
    yarns: { g: ['#4250ff', '#2a39f0'], m: CREAM, w: ['#ffffff', '#dfe4ff'], s: ['#f1f3ff', '#c9d0fb'] },
    pattern: snowfall,
  })

export const nightKnit = (): string =>
  knitted(scope(), GROUND.lapis, {
    gap: '#04072a',
    yarns: { g: ['#2431c4', '#17208f'], m: CREAM, w: ['#ffffff', '#d4d9f7'], s: ['#e9ecfb', '#b7bfe8'], a: ['#ffd36a', '#e8a93a'] },
    // A star over the tip, as on a tree, in gold.
    pattern: (r, c) => (STAR(r - 7, c - 20) ? 'a' : snowfall(r, c)),
  })

const STAR = motif(['..X..', '..X..', 'XXXXX', '.XXX.', '.X.X.'])

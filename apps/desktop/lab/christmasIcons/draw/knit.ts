import { cover, f, type Ground, icon, type Place } from './tile'

/*
 * Knitted: Jumper's stitches, whole. Each stitch is a V of two leaning loops on a 41 × 49 grid, in the yarn its cell
 * is; the mark is the cells it covers, so it is knitted rather than laid on. Jumper and Fireside are the icons as they
 * shipped; what this adds is other yarns and other patterns for the same needles.
 */

export const COLS = 41
export const ROWS = 49
const W = 824 / COLS
const H = 824 / ROWS

/** Where Jumper puts the mark: a little smaller than on Cobalt, so the bands have room. */
export const KNIT_MARK: Place = { tx: 512 - 12 * 29, ty: 508 - 12.365 * 29, s: 29 }

/** A yarn: its top and bottom colours, so each loop is lit from above. */
export type Yarn = readonly [string, string]

export interface Knit {
  /** Between the loops, where the light doesn't reach. */
  readonly gap: string
  /** The yarns, by the kind a cell is; `g` is the ground and `m` the mark. */
  readonly yarns: Readonly<Record<string, Yarn>>
  /** What a cell is before the mark: a band, a flake, a drift; null for the ground. */
  readonly pattern?: (row: number, col: number) => string | null
  /** What a cell the mark covers is, where not `m`; or what an empty one beside it is. */
  readonly finish?: (row: number, col: number, kind: string, inMark: boolean) => string
  readonly mark?: Place
}

export function knitted(q: string, ground: Ground, knit: Knit): string {
  const P = knit.mark ?? KNIT_MARK
  const grads = Object.entries(knit.yarns)
    .map(
      ([k, [a, b]]) =>
        `<linearGradient id="${q}-y${k}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>`,
    )
    .join('')
  let stitches = `<rect x="100" y="100" width="824" height="824" fill="${knit.gap}"/>`
  const lean = 26
  for (let r = 0; r < ROWS; r++) {
    for (let c = 0; c < COLS; c++) {
      const x = 100 + c * W
      const y = 100 + r * H
      let kind = knit.pattern?.(r, c) ?? 'g'
      const covered = cover(P, x, y, W, H) >= 5 / 16
      if (kind === 'g' && covered) kind = 'm'
      if (knit.finish !== undefined) kind = knit.finish(r, c, kind, covered)
      const cy = y + H * 0.52
      const rx = W * 0.25
      const ry = H * 0.66
      const lx = x + W * 0.3
      const rx2 = x + W * 0.7
      stitches += `<ellipse cx="${f(lx)}" cy="${f(cy)}" rx="${f(rx)}" ry="${f(ry)}" transform="rotate(${-lean} ${f(lx)} ${f(cy)})" fill="url(#${q}-y${kind})"/><ellipse cx="${f(rx2)}" cy="${f(cy)}" rx="${f(rx)}" ry="${f(ry)}" transform="rotate(${lean} ${f(rx2)} ${f(cy)})" fill="url(#${q}-y${kind})"/>`
    }
  }
  const fuzz = `<rect x="100" y="100" width="824" height="824" fill="url(#${q}-light)" opacity="0.6"/>`
  return icon(q, ground, { defs: grads, body: stitches + fuzz, light: false })
}

/** A motif drawn in rows of text, `X` where it is knitted, centred on its middle column. */
export const motif = (rows: ReadonlyArray<string>) => {
  const half = Math.floor((rows[0]?.length ?? 0) / 2)
  return (dr: number, dc: number): boolean => rows[dr]?.[dc + half] === 'X'
}

/**
 * A band of seven rows as Jumper has them: a rule, a row clear, three rows of a motif repeated every `every` columns
 * from the middle one, a row clear, a rule. `rule` and `pip` are the yarns of the rules and the motif.
 */
export const band =
  (
    top: number,
    rows: ReadonlyArray<string>,
    every: number,
    rule: string,
    pip: string,
    between?: { rows: ReadonlyArray<string>; kind: string },
  ) =>
  (r: number, c: number): string | null => {
    const k = r - top
    if (k < 0 || k > 6) return null
    if (k === 0 || k === 6) return rule
    const m = motif(rows)
    const centre = (COLS - 1) / 2
    const off = (((c - centre) % every) + every) % every
    const dc = off > every / 2 ? off - every : off
    if (m(k - 2, dc)) return pip
    if (between !== undefined) {
      const half = every / 2
      const off2 = (((c - centre - half) % every) + every) % every
      const dc2 = off2 > every / 2 ? off2 - every : off2
      if (motif(between.rows)(k - 2, dc2)) return between.kind
    }
    return null
  }

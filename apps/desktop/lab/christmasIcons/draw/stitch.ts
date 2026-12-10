import { cover, f, GROUND, icon, markAt, type Place, rng, scope, TILE } from './tile'

/*
 * Cross-stitched: a sampler. Aida cloth, the mark stitched on it cell by cell in red thread, a border in green
 * following the tile round, holly in its corners, and a French knot for the point. On linen the mark is red and the
 * holly green, the colours of every Christmas sampler; in the Dock it is a red mark on cream inside a green ring.
 */

const N = 45
const C = 824 / N
/** The mark, its axis down the middle column, so each row of it is stitched the same on both sides. */
const MARK: Place = markAt(512, 512 + C * 0.5, 27.4)

/** A cross stitch's thread: its shadowed edge, its body and its sheen. */
interface Thread {
  readonly edge: string
  readonly body: string
  readonly sheen: string
}
const RED: Thread = { edge: '#7d0d16', body: '#c8202c', sheen: '#f0646b' }
const GREEN: Thread = { edge: '#0d3d20', body: '#22784a', sheen: '#62b585' }
const GOLD: Thread = { edge: '#7a5410', body: '#d9a636', sheen: '#ffe7a0' }

const symbol = (id: string, t: Thread): string => {
  const i = 0.17
  const arm = (a: string) =>
    `<path d="${a}" stroke="${t.edge}" stroke-width="0.34" stroke-linecap="round"/><path d="${a}" stroke="${t.body}" stroke-width="0.25" stroke-linecap="round"/><path d="${a}" stroke="${t.sheen}" stroke-width="0.07" stroke-linecap="round" opacity="0.7" transform="translate(-0.035 -0.035)"/>`
  return `<symbol id="${id}" viewBox="0 0 1 1" overflow="visible">${arm(`M${i} ${i}L${1 - i} ${1 - i}`)}${arm(`M${1 - i} ${i}L${i} ${1 - i}`)}</symbol>`
}

/** Whether a cell's middle is in the tile shrunk to `k` of itself about its centre. */
let probe: { ctx: CanvasRenderingContext2D; tile: Path2D } | null = null
const inTile = (x: number, y: number, k: number): boolean => {
  if (probe === null) {
    const ctx = document.createElement('canvas').getContext('2d')
    if (ctx === null) throw new Error('No 2D canvas to find the tile with')
    probe = { ctx, tile: new Path2D(TILE) }
  }
  return probe.ctx.isPointInPath(probe.tile, 512 + (x - 512) / k, 512 + (y - 512) / k)
}

/** A small tree, as it is charted: G green, R red. */
const TREE = ['...R...', '..RRR..', '...G...', '..GGG..', '.GGGGG.', '..GGG..', '.GGGGG.', 'GGGGGGG', '...G...']

export function sampler(): string {
  const q = scope()
  const rand = rng(2412)
  const stitches: Array<{ x: number; y: number; t: string }> = []
  const at = (col: number, row: number, t: string) => stitches.push({ x: 100 + col * C, y: 100 + row * C, t })
  const taken = new Set<string>()
  const put = (col: number, row: number, t: string) => {
    if (taken.has(`${col},${row}`)) return
    taken.add(`${col},${row}`)
    at(col, row, t)
  }

  // The mark, where a cell is half in it.
  for (let row = 0; row < N; row++)
    for (let col = 0; col < N; col++) if (cover(MARK, 100 + col * C, 100 + row * C, C, C, 5) >= 0.5) put(col, row, 'r')

  // The border: a ring of stitches following the tile in, two cells from its edge, with a dotted ring inside it.
  for (let row = 0; row < N; row++)
    for (let col = 0; col < N; col++) {
      const x = 100 + (col + 0.5) * C
      const y = 100 + (row + 0.5) * C
      if (inTile(x, y, 0.91) && !inTile(x, y, 0.868)) put(col, row, 'g')
      else if (inTile(x, y, 0.835) && !inTile(x, y, 0.795) && (col + row) % 2 === 0) put(col, row, 'r')
    }

  // A tree in each top corner, a red star on its tip: the sampler's motif, and the mark's shape repeated small.
  const motifAt = (col0: number, row0: number) =>
    TREE.forEach((line, dr) =>
      line.split('').forEach((ch, dc) => {
        if (ch !== '.') put(col0 + dc - 3, row0 + dr, ch === 'G' ? 'g' : 'r')
      }),
    )
  motifAt(9, 6)
  motifAt(N - 10, 6)

  // Each stitch a hair off the grid, as a hand makes it.
  const uses = stitches
    .map(({ x, y, t }) => {
      const j = () => (rand() - 0.5) * 0.9
      return `<use href="#${q}-x${t}" x="${f(x + j())}" y="${f(y + j())}" width="${f(C)}" height="${f(C)}"/>`
    })
    .join('')

  // The point: a French knot in gold, in the bore's middle.
  const bx = MARK.tx + 12 * MARK.s
  const by = MARK.ty + 14.4 * MARK.s
  const knot = `<circle cx="${f(bx)}" cy="${f(by + 2)}" r="${f(C * 0.62)}" fill="#000" opacity="0.18" filter="url(#${q}-soft)"/><circle cx="${f(bx)}" cy="${f(by)}" r="${f(C * 0.6)}" fill="url(#${q}-knot)"/>${[0, 72, 144, 216, 288].map((a) => `<path d="M${f(bx)} ${f(by)}m${f(Math.cos((a * Math.PI) / 180) * C * 0.38)} ${f(Math.sin((a * Math.PI) / 180) * C * 0.38)}a${f(C * 0.22)} ${f(C * 0.22)} 0 0 1 ${f(Math.cos(((a + 90) * Math.PI) / 180) * C * 0.3)} ${f(Math.sin(((a + 90) * Math.PI) / 180) * C * 0.3)}" fill="none" stroke="${GOLD.edge}" stroke-width="1.4" opacity="0.5"/>`).join('')}`

  const defs = `${symbol(`${q}-xr`, RED)}${symbol(`${q}-xg`, GREEN)}
<pattern id="${q}-aida" patternUnits="userSpaceOnUse" x="100" y="100" width="${f(C)}" height="${f(C)}"><rect width="${f(C)}" height="${f(C)}" fill="#e9dfca"/><rect x="${f(C * 0.12)}" y="${f(C * 0.12)}" width="${f(C * 0.76)}" height="${f(C * 0.76)}" rx="${f(C * 0.22)}" fill="#f5eedf"/><rect x="${f(C * 0.2)}" y="${f(C * 0.16)}" width="${f(C * 0.5)}" height="${f(C * 0.14)}" rx="${f(C * 0.07)}" fill="#fbf7ee" opacity="0.8"/><circle r="${f(C * 0.1)}" fill="#c9b994"/><circle cx="${f(C)}" r="${f(C * 0.1)}" fill="#c9b994"/><circle cy="${f(C)}" r="${f(C * 0.1)}" fill="#c9b994"/><circle cx="${f(C)}" cy="${f(C)}" r="${f(C * 0.1)}" fill="#c9b994"/></pattern>
<filter id="${q}-grain" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="0.035 0.6" numOctaves="2" seed="7"/><feColorMatrix values="0 0 0 0 0.45  0 0 0 0 0.38  0 0 0 0 0.25  0 0 0 0.5 0"/></filter>
<filter id="${q}-lift" x="-5%" y="-5%" width="110%" height="110%"><feGaussianBlur in="SourceAlpha" stdDeviation="1.6"/><feOffset dy="2"/><feComponentTransfer><feFuncA type="linear" slope="0.45"/></feComponentTransfer><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>
<filter id="${q}-soft"><feGaussianBlur stdDeviation="2.5"/></filter>
<radialGradient id="${q}-knot" cx="0.38" cy="0.34" r="0.72"><stop offset="0" stop-color="${GOLD.sheen}"/><stop offset="0.5" stop-color="${GOLD.body}"/><stop offset="1" stop-color="${GOLD.edge}"/></radialGradient>
<radialGradient id="${q}-vignette" cx="0.5" cy="0.45" r="0.72"><stop offset="0.6" stop-color="#5a4220" stop-opacity="0"/><stop offset="1" stop-color="#5a4220" stop-opacity="0.18"/></radialGradient>`
  const body =
    `<rect x="100" y="100" width="824" height="824" fill="url(#${q}-aida)"/>` +
    `<rect x="100" y="100" width="824" height="824" filter="url(#${q}-grain)" opacity="0.16"/>` +
    `<rect x="100" y="100" width="824" height="824" fill="url(#${q}-vignette)"/>` +
    `<g filter="url(#${q}-lift)">${uses}</g>` +
    knot
  return icon(q, GROUND.paper, { defs, body })
}

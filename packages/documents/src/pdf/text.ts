import { spanOver, type TextMeasure } from '../pages/measure'
import type { LinkArea, PageLink, TextSpan } from '../pages/pages'
import { externalUrl } from '../office/links'

/** A run of text as PDF.js reads it off a page. */
export interface PdfRun {
  readonly str: string
  readonly dir: string
  /** Its own pixels to the page's, in the page's units. */
  readonly transform: ReadonlyArray<number>
  readonly width: number
  readonly hasEOL: boolean
}

type Matrix = readonly [number, number, number, number, number, number]

const at = (matrix: ReadonlyArray<number>, index: number) => matrix[index] ?? 0

const times = (a: ReadonlyArray<number>, b: ReadonlyArray<number>): Matrix => [
  at(a, 0) * at(b, 0) + at(a, 2) * at(b, 1),
  at(a, 1) * at(b, 0) + at(a, 3) * at(b, 1),
  at(a, 0) * at(b, 2) + at(a, 2) * at(b, 3),
  at(a, 1) * at(b, 2) + at(a, 3) * at(b, 3),
  at(a, 0) * at(b, 4) + at(a, 2) * at(b, 5) + at(a, 4),
  at(a, 1) * at(b, 4) + at(a, 3) * at(b, 5) + at(a, 5),
]

/** The page as it is shown: its size at 100% and how its own units come to it. */
export interface PdfPageView {
  readonly width: number
  readonly height: number
  readonly transform: ReadonlyArray<number>
  /** CSS pixels to one of the page's own units. */
  readonly scale: number
}

/** A page's text layer, from its runs in the order the file says them. */
export const pdfSpans = (runs: ReadonlyArray<PdfRun>, view: PdfPageView, measure: TextMeasure): ReadonlyArray<TextSpan> => {
  const spans: Array<TextSpan> = []
  for (const run of runs) {
    if (run.str !== '') {
      const [a, b, c, d, x, baseline] = times(view.transform, run.transform)
      const size = Math.hypot(c, d)
      if (size > 0) {
        const angle = Math.atan2(b, a)
        spans.push(
          spanOver(
            {
              text: run.str,
              x,
              baseline,
              width: run.width * view.scale,
              size,
              angle: Math.abs(angle) < 1e-4 ? 0 : angle,
              dir: run.dir === 'rtl' ? 'rtl' : 'ltr',
            },
            view,
            measure,
          ),
        )
      }
    }
    const last = spans.at(-1)
    // Its line ends with it, or with an empty run after it.
    if (run.hasEOL && last !== undefined) spans[spans.length - 1] = { ...last, after: 'br' }
  }
  return spans
}

/** What PDF.js says of a link on a page. */
export interface PdfAnnotation {
  readonly subtype?: string
  readonly rect?: ReadonlyArray<number>
  readonly url?: string
  readonly dest?: unknown
}

/** The links of a page by their places. One that runs a script or sends a form is none. */
export const pdfLinks = (annotations: ReadonlyArray<PdfAnnotation>, view: PdfPageView): ReadonlyArray<LinkArea> =>
  annotations.flatMap((one) => {
    if (one.subtype !== 'Link' || one.rect === undefined) return []
    const url = one.url === undefined ? undefined : externalUrl(one.url)
    const link: PageLink | undefined =
      url !== undefined
        ? { kind: 'external', url }
        : one.dest !== undefined && one.dest !== null
          ? { kind: 'internal', bookmark: JSON.stringify(one.dest) }
          : undefined
    if (link === undefined) return []
    const corner = (x: number, y: number) => times(view.transform, [1, 0, 0, 1, x, y])
    const [, , , , x1, y1] = corner(at(one.rect, 0), at(one.rect, 1))
    const [, , , , x2, y2] = corner(at(one.rect, 2), at(one.rect, 3))
    return [
      {
        left: Math.min(x1, x2) / view.width,
        top: Math.min(y1, y2) / view.height,
        width: Math.abs(x2 - x1) / view.width,
        height: Math.abs(y2 - y1) / view.height,
        link,
      },
    ]
  })

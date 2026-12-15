import type { SlideDisplayList, SlidePrimitive, TextBoxPrimitive, TextLinkTarget } from '@betteroffice/pptx'

import { externalUrl } from '../office/links'
import { spanOver, type TextMeasure } from '../pages/measure'
import type { PageLink, TextSpan } from '../pages/pages'

/* A slide's text, over the words the engine painted: each run of each line, where layout put it. */

const ENDS: Record<'next' | 'previous' | 'first' | 'last', null> = { next: null, previous: null, first: null, last: null }

const linkTo = (target: TextLinkTarget): PageLink | undefined => {
  if (target.kind === 'slide') return { kind: 'internal', bookmark: String(target.index) }
  // A step from slide to slide is for a show, and a column of slides is scrolled.
  if (target.kind === 'jump') return ENDS[target.jump] ?? undefined
  const url = externalUrl(target.href)
  return url === undefined ? undefined : { kind: 'external', url }
}

/** The links of a box's text by where they stand in it, paragraph after paragraph, one character between two. */
const linksOf = (box: TextBoxPrimitive) => {
  let start = 0
  return box.paragraphs.flatMap((paragraph) => {
    const from = start
    start += paragraph.runs.reduce((length, run) => length + run.text.length, 0) + 1
    return (paragraph.links ?? []).map((link) => ({ start: from + link.start, end: from + link.end, link: linkTo(link.target) }))
  })
}

const boxSpans = (box: TextBoxPrimitive, slide: SlideDisplayList, measure: TextMeasure): ReadonlyArray<TextSpan> => {
  const links = linksOf(box)
  const turn = ((box.transform?.rotationDeg ?? 0) * Math.PI) / 180
  const middle = { x: box.x + box.w / 2, y: box.y + box.h / 2 }
  // A turned box turns its lines about its middle.
  const turned = (x: number, y: number) => ({
    x: middle.x + (x - middle.x) * Math.cos(turn) - (y - middle.y) * Math.sin(turn),
    y: middle.y + (x - middle.x) * Math.sin(turn) + (y - middle.y) * Math.cos(turn),
  })
  return box.lines.flatMap((line) =>
    line.runs.flatMap((run, index) => {
      if (run.text === '') return []
      const at = turned(run.x, line.baseline + (run.baselineOffsetPx ?? 0))
      const span = spanOver(
        { text: run.text, x: at.x, baseline: at.y, width: run.width, size: run.fontSizePx, angle: turn, dir: 'ltr' },
        slide,
        measure,
      )
      const link = links.find((one) => one.start <= run.start && run.start < one.end)?.link
      return [{ ...span, link, after: index === line.runs.length - 1 ? ('br' as const) : undefined }]
    }),
  )
}

export const slideSpans = (slide: SlideDisplayList, measure: TextMeasure): ReadonlyArray<TextSpan> => {
  const read = (primitives: ReadonlyArray<SlidePrimitive>): ReadonlyArray<TextSpan> =>
    primitives.flatMap((primitive) => {
      if (primitive.kind === 'textBox') return boxSpans(primitive, slide, measure)
      if (primitive.kind === 'table' || primitive.kind === 'chart') return read(primitive.primitives)
      return []
    })
  return read(slide.primitives)
}

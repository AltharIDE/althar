/*
 * What the person draws on an image before sending it, as data: where each
 * mark is, in fractions of the image (0 to 1 across and down), so it stays
 * right whatever size the image is drawn at. The window keeps the marks
 * beside the original image while the message is a draft, and draws them into
 * the pixels only as it is sent (`drawMarks`), so marking up again stays
 * editable. Pins are numbered in the order they were made; a pin's note, if
 * it has one, goes under the person's words as text (`notesText`).
 */

/** A numbered dot, with a note the person may type beside it. */
export interface PinMark {
  readonly id: string
  readonly kind: 'pin'
  readonly x: number
  readonly y: number
  readonly note: string
}

/** A rectangle drawn round something. */
export interface BoxMark {
  readonly id: string
  readonly kind: 'box'
  /** Its top left corner. */
  readonly x: number
  readonly y: number
  readonly width: number
  readonly height: number
}

/** A line with its head at the end drawn last. */
export interface ArrowMark {
  readonly id: string
  readonly kind: 'arrow'
  /** Its tail. */
  readonly x: number
  readonly y: number
  /** Its head. */
  readonly toX: number
  readonly toY: number
}

export type Mark = PinMark | BoxMark | ArrowMark

export type MarkTool = Mark['kind']

/** The pins among the marks, in the order they were made: their numbers are their places here, from 1. */
export const pinsOf = (marks: ReadonlyArray<Mark>): ReadonlyArray<PinMark> => marks.filter((mark): mark is PinMark => mark.kind === 'pin')

/** A pin's number among the pins of its image, from 1; 0 for a mark that isn't one. */
export const pinNumber = (marks: ReadonlyArray<Mark>, id: string): number => pinsOf(marks).findIndex((pin) => pin.id === id) + 1

/** The least a box or an arrow measures, along either side as a fraction of the image, to count as drawn rather than pressed. */
export const LEAST = 0.01

/** Whether a mark has a size worth keeping: a box or an arrow only pressed, not dragged, has none. */
export const drawn = (mark: Mark): boolean => {
  if (mark.kind === 'pin') return true
  if (mark.kind === 'box') return mark.width >= LEAST && mark.height >= LEAST
  return Math.hypot(mark.toX - mark.x, mark.toY - mark.y) >= LEAST
}

const clamp = (n: number) => Math.min(1, Math.max(0, n))

/** A mark as it is where the image ends: nothing outside it. */
export const within = (mark: Mark): Mark => {
  switch (mark.kind) {
    case 'pin':
      return { ...mark, x: clamp(mark.x), y: clamp(mark.y) }
    case 'box': {
      const x = clamp(mark.x)
      const y = clamp(mark.y)
      return { ...mark, x, y, width: clamp(mark.x + mark.width) - x, height: clamp(mark.y + mark.height) - y }
    }
    case 'arrow':
      return { ...mark, x: clamp(mark.x), y: clamp(mark.y), toX: clamp(mark.toX), toY: clamp(mark.toY) }
  }
}

/** A mark of this tool put in the middle of the image, for a person who places marks with the keyboard: moved and sized from there. */
export const placedAt = (tool: MarkTool, id: string): Mark =>
  tool === 'pin'
    ? { id, kind: 'pin', x: 0.5, y: 0.5, note: '' }
    : tool === 'box'
      ? { id, kind: 'box', x: 0.4, y: 0.4, width: 0.2, height: 0.2 }
      : { id, kind: 'arrow', x: 0.4, y: 0.5, toX: 0.6, toY: 0.5 }

/** How far a key moves a mark, in the image's fractions, and how far with Shift held. */
export const KEY_STEP = 0.01
export const KEY_STEP_BIG = 0.05

/** `n` moved by `by`, and kept so that it and the `span` after it stay in the image. */
const slid = (n: number, by: number, span = 0) => Math.min(1 - span, Math.max(0, n + by))

/**
 * A mark moved by an arrow key (`dx`, `dy` in steps of the image's size), or, with `resize`, a box's size changed, or an
 * arrow's head moved, the rest staying. A mark stays inside the image, and a box at least `LEAST` large.
 */
export const nudged = (mark: Mark, dx: number, dy: number, resize = false): Mark => {
  switch (mark.kind) {
    case 'pin':
      return { ...mark, x: slid(mark.x, dx), y: slid(mark.y, dy) }
    case 'box':
      return resize
        ? {
            ...mark,
            width: Math.max(LEAST, Math.min(1 - mark.x, mark.width + dx)),
            height: Math.max(LEAST, Math.min(1 - mark.y, mark.height + dy)),
          }
        : { ...mark, x: slid(mark.x, dx, mark.width), y: slid(mark.y, dy, mark.height) }
    case 'arrow': {
      if (resize) return { ...mark, toX: slid(mark.toX, dx), toY: slid(mark.toY, dy) }
      // Both ends together, by as much as keeps both in the image.
      const by = (from: number, to: number, d: number) => Math.min(1 - Math.max(from, to), Math.max(-Math.min(from, to), d))
      const [mx, my] = [by(mark.x, mark.toX, dx), by(mark.y, mark.toY, dy)]
      return { ...mark, x: mark.x + mx, y: mark.y + my, toX: mark.toX + mx, toY: mark.toY + my }
    }
  }
}

/** The notes of the pins that have one, each as `1: …` by its pin's number, in pin order. */
export const noteLines = (marks: ReadonlyArray<Mark>): ReadonlyArray<string> =>
  pinsOf(marks).flatMap((pin, index) => {
    const note = oneLine(pin.note)
    return note === '' ? [] : [`${index + 1}: ${note}`]
  })

/** A note on one line: its lines trimmed, the empty ones left out, the rest joined by a space; a line is split at its breaks, so no pattern backtracks over whitespace. */
const oneLine = (note: string): string =>
  note
    .split(/\r\n|\r|\n/)
    .map((line) => line.trim())
    .filter((line) => line !== '')
    .join(' ')

/**
 * The notes of the marked images of a message, as it says them under the person's words, in pin order. Pins are
 * numbered from 1 in each image, so where more than one image has a note each line says whose it is by the image's place
 * in the message (`Image 2, 1: …`); where one does, the lines are the plain `1: …` its picture shows.
 */
export const notesText = (
  images: ReadonlyArray<{ readonly marks: ReadonlyArray<Mark> }>,
  image: (position: number) => string = (position) => `Image ${position}`,
): string => {
  const lines = images.map((one, index) => ({ position: index + 1, lines: noteLines(one.marks) }))
  const noted = lines.filter((one) => one.lines.length > 0)
  if (noted.length === 0) return ''
  // Several images are marked up, even if one of them has only a pin with no note: its numbers would clash otherwise.
  const several = images.filter((one) => pinsOf(one.marks).length > 0).length > 1
  return noted.flatMap((one) => (several ? one.lines.map((line) => `${image(one.position)}, ${line}`) : one.lines)).join('\n')
}

/** The person's words, then the notes of their pins under them: a blank line between. */
export const withNotes = (words: string, notes: string): string =>
  notes === '' ? words : [words.trim(), notes].filter((part) => part !== '').join('\n\n')

/* ---- How marks are drawn, the same in the editor, the thumbnails and the pixels ---- */

/** The ink of every mark, the same on paper and in the dark: it is drawn on the image, and the agent reads it as it is. */
export const MARK_INK = '#7a3ff0'
/** Round each mark, so it reads on any picture. */
export const MARK_HALO = '#ffffff'
/** The ink's words, a pin's number. */
export const MARK_ON_INK = '#ffffff'

/** What one unit of a mark's size is, in an image's pixels: marks grow with the image so they read at any size. */
export const unitOf = (width: number, height: number): number => Math.max(1, Math.max(width, height) / 900)

/** A pin's radius, in units. */
export const PIN_RADIUS = 11
/** A box's and an arrow's line, in units, and the halo round it. */
export const LINE_WIDTH = 3
export const HALO_WIDTH = 6

/** The three corners of an arrow's head, in the image's pixels. The head sits at the arrow's end and points away from its tail. */
export const headOf = (
  from: { readonly x: number; readonly y: number },
  to: { readonly x: number; readonly y: number },
  unit: number,
): ReadonlyArray<{ readonly x: number; readonly y: number }> => {
  const angle = Math.atan2(to.y - from.y, to.x - from.x)
  const length = 14 * unit
  const spread = Math.PI / 7
  return [
    to,
    { x: to.x - length * Math.cos(angle - spread), y: to.y - length * Math.sin(angle - spread) },
    { x: to.x - length * Math.cos(angle + spread), y: to.y - length * Math.sin(angle + spread) },
  ]
}

/** The least of a canvas's drawing the marks need, which an offscreen canvas and a page's both have. */
export interface MarkContext {
  fillStyle: string | CanvasGradient | CanvasPattern
  strokeStyle: string | CanvasGradient | CanvasPattern
  lineWidth: number
  lineJoin: CanvasLineJoin
  lineCap: CanvasLineCap
  font: string
  textAlign: CanvasTextAlign
  textBaseline: CanvasTextBaseline
  beginPath(): void
  moveTo(x: number, y: number): void
  lineTo(x: number, y: number): void
  closePath(): void
  arc(x: number, y: number, radius: number, from: number, to: number): void
  rect(x: number, y: number, width: number, height: number): void
  fill(): void
  stroke(): void
  fillText(text: string, x: number, y: number): void
}

/** Draws the marks on a canvas the size of the image: what the message is sent with. */
export const drawMarks = (context: MarkContext, width: number, height: number, marks: ReadonlyArray<Mark>) => {
  const unit = unitOf(width, height)
  context.lineJoin = 'round'
  context.lineCap = 'round'
  // Lines under pins, so a number is never struck through.
  for (const mark of marks) {
    if (mark.kind === 'box') {
      context.beginPath()
      context.rect(mark.x * width, mark.y * height, mark.width * width, mark.height * height)
      for (const [colour, line] of [
        [MARK_HALO, HALO_WIDTH],
        [MARK_INK, LINE_WIDTH],
      ] as const) {
        context.strokeStyle = colour
        context.lineWidth = line * unit
        context.stroke()
      }
    } else if (mark.kind === 'arrow') {
      const tail = { x: mark.x * width, y: mark.y * height }
      const head = { x: mark.toX * width, y: mark.toY * height }
      const corners = headOf(tail, head, unit)
      for (const [colour, line] of [
        [MARK_HALO, HALO_WIDTH],
        [MARK_INK, LINE_WIDTH],
      ] as const) {
        context.strokeStyle = colour
        context.lineWidth = line * unit
        context.beginPath()
        context.moveTo(tail.x, tail.y)
        context.lineTo(head.x, head.y)
        context.stroke()
        context.beginPath()
        corners.forEach((corner, at) => (at === 0 ? context.moveTo(corner.x, corner.y) : context.lineTo(corner.x, corner.y)))
        context.closePath()
        context.fillStyle = colour
        context.fill()
        context.stroke()
      }
    }
  }
  context.font = `600 ${PIN_RADIUS * 1.15 * unit}px system-ui, -apple-system, "Segoe UI", sans-serif`
  context.textAlign = 'center'
  context.textBaseline = 'middle'
  pinsOf(marks).forEach((pin, index) => {
    context.beginPath()
    context.arc(pin.x * width, pin.y * height, PIN_RADIUS * unit, 0, Math.PI * 2)
    context.fillStyle = MARK_INK
    context.fill()
    context.strokeStyle = MARK_HALO
    context.lineWidth = 2 * unit
    context.stroke()
    context.fillStyle = MARK_ON_INK
    context.fillText(String(index + 1), pin.x * width, pin.y * height + unit * 0.5)
  })
}

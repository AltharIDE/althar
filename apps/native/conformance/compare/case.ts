/*
 * A case as both sides write it (README, "A case"), and what both the capture and the comparison need of one: boxes
 * rounded the same way, and text lines put in reading order by one rule, so the two sides' sorting can't differ.
 */

export interface Box {
  readonly x: number
  readonly y: number
  readonly width: number
  readonly height: number
}

export interface CaseNode {
  readonly role: string
  readonly name: string
  readonly description: string
  readonly value: string | null
  readonly level: number | null
  readonly states: readonly string[]
  /** Only those present: current, haspopup, live (text), valuemin, valuemax, valuenow (numbers). */
  readonly props: Readonly<Record<string, string | number>>
  readonly box: Box
  /** Meaningful ancestors within its layer. */
  readonly depth: number
  /** 0 for the page; 1, 2, … for each overlay, in the order they opened. */
  readonly layer: number
}

export interface CaseText {
  readonly text: string
  readonly box: Box
  /** The line's ink, `#rrggbb` or `#rrggbbaa`, where a side can say. */
  readonly color?: string
}

/** Where one Tab press put focus: an index into `nodes`, or -1 when focus left the story. */
export interface CaseFocus {
  readonly index: number
  readonly visible: boolean
}

export type Layout = 'padded' | 'centered' | 'fullscreen'

export interface Case {
  readonly story: string
  readonly theme: 'light' | 'dark'
  readonly scale: number
  readonly viewport: { readonly width: number; readonly height: number }
  readonly layout: Layout
  readonly root: Box
  readonly settled: boolean
  readonly nodes: readonly CaseNode[]
  readonly texts: readonly CaseText[]
  readonly focus?: readonly CaseFocus[]
  /** Infinite animations, paused at their start rather than finished (web side; optional). */
  readonly infinite?: number
}

export interface MotionSample {
  readonly t: number
  readonly nodes: readonly {
    readonly index: number
    readonly opacity: number
    readonly dx: number
    readonly dy: number
    readonly scale: number
  }[]
}

export interface Motion {
  readonly trigger: string
  readonly samples: readonly MotionSample[]
}

/** The variants a case may have, in the order its key lists them (README, "A case"); `w<px>` stands for any width. */
export const variantOrder = ['w', 'reduced', 'nohover', 'inactive', 'pseudo'] as const

const variantRank = (variant: string) => variantOrder.indexOf((/^w\d+$/.test(variant) ? 'w' : variant) as (typeof variantOrder)[number])

/** Whether a word is a variant a case can have. */
export const isVariant = (variant: string) => variantRank(variant) >= 0

/** Variants in their order, each once. */
export const orderVariants = (variants: readonly string[]) => [...new Set(variants)].toSorted((a, b) => variantRank(a) - variantRank(b))

/** A case's key and folder under a side's output: `<story>/<theme>@<scale>[+<variant>…]`. */
export const caseKey = (story: string, theme: string, scale: number, variants: readonly string[] = []) =>
  `${story}/${theme}@${scale}${orderVariants(variants)
    .map((variant) => `+${variant}`)
    .join('')}`

/** A case's appearance folder, `<theme>@<scale>[+<variant>…]`, read back. */
export const appearancePattern = /^(light|dark)@(\d+(?:\.\d+)?)((?:\+[a-z0-9]+)*)$/

export const round = (value: number) => Math.round(value * 100) / 100

export const roundBox = (box: Box): Box => ({
  x: round(box.x),
  y: round(box.y),
  width: round(box.width),
  height: round(box.height),
})

/** A box moved so that `origin` is its frame's top-left corner. */
export const relativeTo = (box: Box, origin: Box): Box =>
  roundBox({ x: box.x - origin.x, y: box.y - origin.y, width: box.width, height: box.height })

export const union = (boxes: readonly Box[]): Box | null => {
  if (boxes.length === 0) return null
  let left = Infinity
  let top = Infinity
  let right = -Infinity
  let bottom = -Infinity
  for (const box of boxes) {
    left = Math.min(left, box.x)
    top = Math.min(top, box.y)
    right = Math.max(right, box.x + box.width)
    bottom = Math.max(bottom, box.y + box.height)
  }
  return { x: left, y: top, width: right - left, height: bottom - top }
}

export const collapseSpace = (text: string) => text.replace(/\s+/g, ' ').trim()

/*
 * Reading order: top to bottom, then left to right. Lines whose tops differ by a pixel or two sit on one row (a
 * label beside a bolder word), so a row is every line whose middle falls within the first line of the row; the row
 * is then read left to right. Both sides' lines go through this before they're compared, so how each side sorted
 * them doesn't matter.
 */
export const readingOrder = <T extends { readonly box: Box }>(items: readonly T[]): T[] => {
  const byTop = items.toSorted((a, b) => a.box.y - b.box.y || a.box.x - b.box.x)
  const rows: T[][] = []
  let band: { top: number; bottom: number } | null = null
  for (const item of byTop) {
    const middle = item.box.y + item.box.height / 2
    if (band && middle >= band.top && middle <= band.bottom) rows.at(-1)!.push(item)
    else {
      rows.push([item])
      band = { top: item.box.y, bottom: item.box.y + item.box.height }
    }
  }
  return rows.flatMap((row) => row.toSorted((a, b) => a.box.x - b.box.x || a.box.y - b.box.y))
}

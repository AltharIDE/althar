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
  /** How the story's play went, where it has one: on the web a play that fails is the case's error instead. */
  readonly play?: CasePlay
}

/** A play's run (README, "Passing", rule 7). */
export interface CasePlay {
  /** How many steps its script has, and how many ran to their end (native). */
  readonly steps?: number
  readonly done?: number
  /** The step it stopped at, from 0, and why. */
  readonly failed?: { readonly step: number; readonly why: string }
  readonly unread: number
  readonly calls: number
  readonly synthetic: number
  readonly unported?: boolean
  /** Where the pixels' window went another way than the tree's (native). */
  readonly diverged?: string
}

/** What a motion entry is: a node, by its index into `nodes`, or a part the accessibility tree doesn't have. */
export type MotionKey = { readonly index: number; readonly part?: never } | { readonly part: string; readonly index?: never }

/** One thing that moves, at one sample (README, `motion.json`). */
export type MotionValues = MotionKey & {
  /** Its effective opacity. */
  readonly opacity: number
  /** Its box's centre from where it settles, in CSS px. */
  readonly dx: number
  readonly dy: number
  /** Its width over its width where it settles. */
  readonly scale: number
  /** Its painted box, relative to `root`; a pseudo-element has none. */
  readonly box?: Box
  /** Its own turn, in degrees, where it turns. */
  readonly rotate?: number
  /** Its colours, where they change. */
  readonly color?: string
  readonly background?: string
}

export interface MotionSample {
  readonly t: number
  readonly nodes: readonly MotionValues[]
}

/** What moves, named once: a node with its role and name, or a part with what it is; `gone` once everything settles. */
export type MotionItem = MotionKey & { readonly role?: string; readonly name?: string; readonly what?: string; readonly gone?: boolean }

/** A step of the play, when it came. */
export interface MotionInteraction {
  readonly t: number
  readonly kind: 'hover' | 'press' | 'release' | 'key'
  readonly key?: string
  readonly target: string
}

export interface Motion {
  /** `mount`, or `play` where the story's play runs from the trigger on. */
  readonly trigger: string
  /** How often the page is drawn while something moves, in ms. */
  readonly frame?: number
  /** Whether nothing moved by the last sample. */
  readonly settled?: boolean
  /** Infinite animations, left at their start once the window ended (web side). */
  readonly infinite?: number
  /** What the page waited on in real time and the clock went on without: a capture that may not repeat (web side). */
  readonly impatient?: readonly string[]
  /** The tree the motion was captured on wasn't the case's, so an index may not name the same node (web side). */
  readonly treeDiffers?: boolean
  readonly items?: readonly MotionItem[]
  readonly interactions?: readonly MotionInteraction[]
  readonly samples: readonly MotionSample[]
}

/** A motion entry's key, the same for a node and a part on both sides. */
export const motionKey = (entry: MotionKey) => (entry.index !== undefined ? `[${entry.index}]` : entry.part)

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

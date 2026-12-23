/*
 * A document as pages, whatever reads it: PDF, Word and PowerPoint each answer this, and the viewer knows no more of
 * them. Pages are painted as they near the screen, and their text comes apart from the picture, to select and search.
 */

/** One page as the column lays it out, before anything of it is painted. */
export interface PageSize {
  /** In CSS pixels, at 100%. */
  readonly width: number
  readonly height: number
  readonly background?: string | undefined
  /** What the speaker wrote under a slide. */
  readonly notes?: string | undefined
  /** A slide left out when the deck is shown. */
  readonly hidden?: boolean | undefined
}

/** Where a link leads: out of Althar, or to a place in the same document. */
export type PageLink = { readonly kind: 'external'; readonly url: string } | { readonly kind: 'internal'; readonly bookmark: string }

/**
 * A piece of a page's text, over the words painted there. Places are fractions of the page and lengths are ems of
 * `size`, so it follows the page at any zoom.
 */
export interface TextSpan {
  readonly text: string
  readonly left: number
  readonly top: number
  /** The font's size, as a fraction of the page's width. */
  readonly size: number
  /** Stretches the text to the width painted, about its left edge. */
  readonly transform: string
  readonly dir: 'ltr' | 'rtl'
  readonly link?: PageLink | undefined
  readonly title?: string | undefined
  /** What stands between it and the next, in copied text. */
  readonly after?: 'br' | 'tab' | undefined
}

/** A link said by its place on the page rather than by its words, in fractions of the page. */
export interface LinkArea {
  readonly left: number
  readonly top: number
  readonly width: number
  readonly height: number
  readonly link: PageLink
}

export interface PagesNow {
  readonly sizes: ReadonlyArray<PageSize>
  /** How many times each page's picture has changed since it was first laid out: painted again when it does. */
  readonly versions: ReadonlyArray<number>
  /** Every page is laid out: until then, more may follow. */
  readonly whole: boolean
}

export interface Pages {
  readonly now: () => PagesNow
  readonly onChange: (listener: () => void) => () => void
  /** A page painted at `density` device pixels to a CSS pixel, or null where it was given up or can't be drawn. */
  readonly paint: (index: number, density: number, signal: AbortSignal) => Promise<HTMLCanvasElement | null>
  readonly text: (index: number) => Promise<ReadonlyArray<TextSpan>>
  readonly links: (index: number) => Promise<ReadonlyArray<LinkArea>>
  /** Where a place in the document is: its page, and how far down, as a fraction of it. */
  readonly find: (bookmark: string) => Promise<{ readonly index: number; readonly top: number } | null>
  /** Gives back all it holds. */
  readonly close: () => void
}

/** The line height its text is set at, in ems: a painted line's box, descenders included. */
export const LINE_HEIGHT = 1.2

/** The family its text is set in: it is transparent, so only its widths matter. */
export const LAYER_FONT = 'sans-serif'

/** The most pixels one page's picture holds: about two 4K screens. */
export const MOST_PIXELS = 16_000_000

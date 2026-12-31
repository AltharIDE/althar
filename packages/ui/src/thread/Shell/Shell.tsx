import { createContext, useContext, type ReactNode } from 'react'

import type { ModelInfo } from '../../primitives/Model/Model'
import type { StepState } from '../../foundations/vocabulary'
import type { FoundCode } from '../Code/code'
import type { CanvasRef } from '../Canvas/canvas'

/*
 * What a thread's host offers the parts inside it: a side panel for reading
 * a document at full size, a lightbox for an image, a step's own thread.
 * Each is optional. A part whose control needs one the host does not offer
 * leaves that control out, so a part renders on its own in a story, and
 * never shows a button that does nothing.
 */

export interface DocRef {
  title?: string
  /** Where it is, as the person reads it. */
  path?: string
  /** Where the host reads it from, where that isn't its path as shown: its whole path, say. */
  source?: string
  /** The document, as markdown. */
  body: string
  /** A CSV or TSV's rows as far as they were read, where it is one: it opens as a table, and its body is nothing. */
  table?: TableRef
}

/** A file the host shows as what it is: a PDF, a workbook, a picture, a film. */
export interface ShownFile {
  /** Where it is, as the person reads it; for one sent with a message, its name. */
  readonly path: string
  /** Where the host reads it from, where that isn't its path as shown. */
  readonly source?: string
  /** It was sent with a message: `source` is its copy there. */
  readonly sent?: boolean
}

/** A table's rows as far as they were read: its head, the first row, and the rows after it. */
export interface TableRef {
  readonly head: readonly string[]
  readonly rows: readonly (readonly string[])[]
  /** How many rows it has past its head; undefined while they are counted. */
  readonly total?: number
}

export interface ImageRef {
  name: string
  /** An animated image, played only on request in the lightbox. thumb is its still poster. */
  animated?: boolean
  /** A known still poster; otherwise the browser makes one from the first frame. */
  poster?: string
  meta?: string
  /** What the picture shows, in words: its alternative text. Without it, its name. */
  alt?: string
  /** A caption to show in place of the name. */
  label?: string
  /** Where the image is, at full size. */
  src?: string
  /** Where its full-size original is, to save it, where src is a copy the host drew it from instead. Without it, src. */
  original?: string
  /** A smaller copy, for where it shows small, as in Shots. Without it, src. */
  thumb?: string
  /** Its size in pixels, when known, so its box has its shape before it loads. */
  width?: number
  height?: number
  /**
   * What the host already knows of it: still on its way, or not to be had
   * (with `meta` saying why). Without it, the picture says itself as it loads.
   */
  status?: ImageStatus
  /** Something to draw in place of an image, when there is no src. */
  view?: ReactNode
  /**
   * For a view that is a drawing, with no pixels of its own (a diagram), whose `width` and `height` are its size where it
   * was opened from: how many times that the Lightbox draws it. Whole, as large as the screen has room for, from `least`
   * to `most`; `scrolling` where it can't be whole at its least, and scrolls. It fills the box it is given.
   */
  scale?: { readonly least: number; readonly most: number; readonly scrolling: number }
}

/** How saving a picture went: kept, not wanted after all (the person cancelled), or not kept, with why in a line. */
export type PictureSaved = { readonly kind: 'saved' } | { readonly kind: 'cancelled' } | { readonly kind: 'failed'; readonly why: string }

/** Where an image stands, when the host knows before the picture loads. */
export type ImageStatus = 'loading' | 'failed'

export interface StepRef {
  id: string
  label: string
  model?: ModelInfo
  state?: StepState
}

/**
 * What the host does with the code an agent names in what it says: finds
 * what each name names, where the thread's agent works; shows a peek at
 * it; opens it beside the thread, or in the person's editor.
 */
export interface CodeShell {
  /**
   * What a text's names name, by name: only those that are code; undefined
   * while the host looks. A hook, called once a render by each text that
   * has any such names, with the same names until its text changes.
   */
  useFound: (names: readonly string[]) => ReadonlyMap<string, FoundCode> | undefined
  /** What the peek over a name holds, as the host fills a CodePeek; `from` is the name it is over. */
  peek: (found: FoundCode, from: HTMLElement | null) => ReactNode
  /** Opens it beside the thread; `from` is the name pressed, which stepping through the thread's names goes on from. */
  open: (found: FoundCode, from: HTMLElement | null) => void
  /** Opens the file a path names, as it is found where the thread's agent works: from a document's link; `from` is where it was pressed. */
  openByName?: (name: string, from: HTMLElement | null) => void
  /** Opens it in the person's editor, as ⌘-click on its name does. */
  openInEditor?: (found: FoundCode) => void
  /** The reference open beside the thread, as its `codeKey`: its chips show it open, and pressing one again closes it. */
  opened?: string | null
  close?: () => void
}

export interface ThreadShell {
  openDoc?: (doc: DocRef) => void
  /** Opens a file beside the thread, shown as what it is: a PDF, a workbook, a picture, a film. */
  openFile?: (file: ShownFile) => void
  /** Opens an image at full size; with the set it belongs to, such as a turn's screenshots, the others are a key away. */
  openImage?: (image: ImageRef, set?: readonly ImageRef[]) => void
  /**
   * Saves a picture's full-size original on this computer, where the person chooses, under a name made from its own.
   * Without it, pictures offer no download.
   */
  savePicture?: (image: ImageRef) => Promise<PictureSaved>
  openStep?: (step: StepRef) => void
  /** The code an agent names: without it, a name in backticks is code text, as any other. */
  code?: CodeShell
  /**
   * Opens a web link a message holds, as the host chooses: beside the
   * conversation, or in the person's browser. A link pressed with a
   * modifier, or with any button but the first, is left to open in a new
   * tab. Without it, every link does.
   */
  openLink?: (href: string) => void
  /** What a link says it does, for assistive technology, where `openLink` takes it: one line for every link, or by the link's address. */
  linkNote?: string | ((href: string) => string)
  /** Opens one of the project's canvases beside the conversation (ADR-104): a line naming it is pressed. */
  openCanvas?: (canvas: CanvasRef) => void
  /** The canvas open beside the conversation, by its id: its lines show it open. */
  openedCanvas?: string | null
}

const ThreadShellContext = createContext<ThreadShell>({})

/** The host's services, for every part inside. */
export function ThreadShellProvider({ value, children }: { value: ThreadShell; children: ReactNode }) {
  return <ThreadShellContext.Provider value={value}>{children}</ThreadShellContext.Provider>
}

export const useThreadShell = () => useContext(ThreadShellContext)

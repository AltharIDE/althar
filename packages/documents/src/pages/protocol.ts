import type { VectorBitmap, VectorRequest } from '../office/vectorPictures'
import type { Method } from '../worker/rpc'
import type { PageSize, TextSpan } from './pages'

/* What the window and a worker holding a document of pages (Word, PowerPoint) say to each other. */

/** One step of laying out the rest of a document. */
export type LayoutStep =
  | { readonly done: false }
  /** It is whole. `kept` says, page by page, whether it is the one shown so far, so its picture can stay. */
  | { readonly done: true; readonly pages: ReadonlyArray<PageSize>; readonly kept: ReadonlyArray<boolean> }

/** A page's picture, and the SVG pictures it was drawn without, or too coarse: painted again once the worker has them. */
export interface PaintedPage {
  readonly bitmap: ImageBitmap
  readonly vectors: ReadonlyArray<VectorRequest>
}

export type PageMethods = {
  /** Opens the file's bytes: every page laid out so far, and whether more follow. */
  readonly open: Method<{ readonly bytes: ArrayBuffer }, { readonly pages: ReadonlyArray<PageSize>; readonly loading: boolean }>
  readonly layout: Method<undefined, LayoutStep>
  readonly paint: Method<{ readonly index: number; readonly density: number }, PaintedPage | undefined>
  readonly vectors: Method<ReadonlyArray<VectorBitmap>, undefined>
  readonly text: Method<{ readonly index: number }, ReadonlyArray<TextSpan>>
  readonly bookmark: Method<{ readonly name: string }, { readonly index: number; readonly top: number } | undefined>
}

/*
 * Reads a file for Althar to show: PDF, Word, Excel, PowerPoint, a notebook, or a CSV or TSV. Each opens in a worker of
 * its own, and the libraries behind them are known only here, so one can be swapped for another without the viewer
 * knowing (ARCHITECTURE.md).
 */
export { DocumentError, failureOf, type FailureCode } from './worker/failure'
export { WorkerClosedError } from './worker/rpc'
export { serveWorkersAt } from './worker/start'
export type { FileSource, Progress } from './file/bytes'
export {
  LAYER_FONT,
  LINE_HEIGHT,
  type LinkArea,
  type PageLink,
  type Pages,
  type PageSize,
  type PagesNow,
  type TextSpan,
} from './pages/pages'
export { search, type Match, type TextPoint } from './pages/search'
export { openPdf, type PdfOptions } from './pdf/pdf'
export { openWord } from './word/word'
export { openSlides } from './slides/slides'
export { openWorkbook, type Workbook } from './sheet/sheet'
export type { Grid, GridCell, GridEvents } from './sheet/grid'
export type { SheetLayout } from './sheet/protocol'
export { openNotebook } from './notebook/notebook'
export type { Notebook, NotebookCell, NotebookOutput } from './notebook/read'
export { openTable, type OpenTable } from './table/table'

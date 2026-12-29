import type { Notebook, OpenTable, Pages, PdfOptions, Progress, Workbook } from '@althar/documents'

/*
 * What reads each kind of file, as the viewer asks for it. The real ones are loaded as the first file opens, each
 * with the library behind it only once its own kind does; a test gives its own.
 */
export interface ViewedSource {
  readonly url: string
  readonly bytes?: number
}

export interface Readers {
  readonly pdf: (source: ViewedSource, signal: AbortSignal, options?: PdfOptions) => Promise<Pages>
  readonly word: (source: ViewedSource, signal: AbortSignal, onProgress: Progress) => Promise<Pages>
  readonly slides: (source: ViewedSource, signal: AbortSignal, onProgress: Progress) => Promise<Pages>
  readonly sheet: (source: ViewedSource, signal: AbortSignal, onProgress: Progress) => Promise<Workbook>
  readonly notebook: (source: ViewedSource, signal: AbortSignal, onProgress: Progress) => Promise<Notebook>
  readonly table: (source: ViewedSource, name: string, signal: AbortSignal, onProgress: Progress) => Promise<OpenTable>
}

const documents = () => import('@althar/documents')

export const readers: Readers = {
  pdf: async (...asked) => (await documents()).openPdf(...asked),
  word: async (...asked) => (await documents()).openWord(...asked),
  slides: async (...asked) => (await documents()).openSlides(...asked),
  sheet: async (...asked) => (await documents()).openWorkbook(...asked),
  notebook: async (...asked) => (await documents()).openNotebook(...asked),
  table: async (...asked) => (await documents()).openTable(...asked),
}

/** Why a file didn't open, as a code. Loaded with what reads it, so it costs the window nothing before. */
export type Trouble = 'gone' | 'away' | 'too-large' | 'password' | 'wrong-password' | 'damaged' | 'changed' | 'stopped'

const TROUBLES: ReadonlyArray<string> = [
  'gone',
  'away',
  'too-large',
  'password',
  'wrong-password',
  'damaged',
  'changed',
  'stopped',
] satisfies ReadonlyArray<Trouble>

export const troubleOf = (error: unknown): Trouble => {
  const code = typeof error === 'object' && error !== null && 'code' in error ? error.code : null
  return typeof code === 'string' && TROUBLES.includes(code) ? (code as Trouble) : 'damaged'
}

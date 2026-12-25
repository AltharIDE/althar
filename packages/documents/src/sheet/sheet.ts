import { checkOfficePackage } from '../file/officePackage'
import { readWhole, type FileSource, type Progress } from '../file/bytes'
import { createWorkerClient } from '../worker/rpc'
import { startWorker } from '../worker/start'
import type { Grid, GridEvents, GridParts } from './grid'
import type { SheetFrame, SheetFrameRequest, SheetLayout, SheetMethods, SheetTab } from './protocol'
import workerUrl from './sheet.worker.ts?worker&url'
import { columnDigitWidth } from './sizing'

/** What its grid asks of the workbook's worker. */
export interface SheetWork {
  /** One frame: a newer one asked for takes the place of one still waiting. */
  readonly frame: (wanted: SheetFrameRequest) => Promise<SheetFrame | undefined>
  readonly position: (sheet: number, cell: { readonly row: number; readonly col: number }) => Promise<SheetMethods['position']['output']>
  readonly cells: (sheet: number, range: SheetMethods['cells']['input']['range']) => Promise<SheetMethods['cells']['output']>
  readonly copy: (sheet: number, range: SheetMethods['copy']['input']['range']) => Promise<string | undefined>
}

/** An open workbook: its sheets as tabs, and the grid each is shown in. */
export interface Workbook {
  /** Its sheets, without its hidden ones. Empty where it has none to show. */
  readonly tabs: ReadonlyArray<SheetTab>
  /** The sheet to show first, and what its grid needs. */
  readonly first: { readonly sheet: number; readonly layout: SheetLayout } | null
  readonly show: (sheet: number) => Promise<SheetLayout>
  /** Shows a sheet in a box, from a cell where one is given. */
  readonly mount: (
    parts: GridParts,
    layout: SheetLayout,
    events: GridEvents,
    start?: { readonly row: number; readonly col: number },
    zoom?: number,
  ) => Grid
  readonly find: (text: string) => Promise<SheetMethods['find']['output']>
  readonly close: () => void
}

/** A workbook's own bytes are a tenth or less of what it takes in memory, so past this none opens on any computer. */
export const WORKBOOK_BYTES = 256 * 1024 * 1024

export const openWorkbook = async (source: FileSource, signal: AbortSignal, onProgress?: Progress): Promise<Workbook> => {
  const bytes = await readWhole(source, WORKBOOK_BYTES, signal, onProgress)
  checkOfficePackage(bytes)
  const client = createWorkerClient<SheetMethods>(startWorker(workerUrl))
  const view = { digitWidth: columnDigitWidth('Calibri', 11), themeFonts: { major: 'Calibri Light', minor: 'Calibri' } }
  const opened = await client.call('open', { bytes, view }, { transfer: [bytes], signal, long: true }).catch((error: unknown) => {
    client.close()
    throw error
  })
  const { mountGrid } = await import('./grid')
  const sheet = opened?.layout.info.activeSheet
  const work: SheetWork = {
    frame: (wanted) => client.call('frame', wanted, { key: 'frame' }),
    position: (on, cell) => client.call('position', { sheet: on, cell }),
    cells: (on, range) => client.call('cells', { sheet: on, range }, { key: 'cells' }),
    copy: (on, range) => client.call('copy', { sheet: on, range }),
  }
  return {
    tabs: opened?.tabs ?? [],
    first: opened === undefined || sheet === undefined ? null : { sheet, layout: opened.layout },
    show: (wanted) => client.call('show', { sheet: wanted }),
    mount: (parts, layout, events, start, zoom) => mountGrid(parts, work, layout, events, start, zoom),
    find: (text) => client.call('find', { text }, { key: 'find', long: true }),
    close: client.close,
  }
}

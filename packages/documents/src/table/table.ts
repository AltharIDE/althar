import { readWhole, type FileSource, type Progress } from '../file/bytes'
import { createWorkerClient } from '../worker/rpc'
import { startWorker } from '../worker/start'
import type { TableMethods } from './table.worker'
import workerUrl from './table.worker.ts?worker&url'

/** A CSV or TSV, open: its first row names its columns, and the rest are read as the person comes to them. */
export interface OpenTable {
  readonly head: ReadonlyArray<string>
  /** How many rows it has past its head. */
  readonly total: number
  readonly next: (most: number) => Promise<ReadonlyArray<ReadonlyArray<string>>>
  readonly close: () => void
}

/** It is held whole while it is open, so it is read once however far the person scrolls. */
export const TABLE_BYTES = 1024 ** 3

export const openTable = async (source: FileSource, name: string, signal: AbortSignal, onProgress?: Progress): Promise<OpenTable> => {
  const bytes = await readWhole(source, TABLE_BYTES, signal, onProgress)
  const client = createWorkerClient<TableMethods>(startWorker(workerUrl))
  const opened = await client.call('open', { bytes, name }, { transfer: [bytes], signal, long: true }).catch((error: unknown) => {
    client.close()
    throw error
  })
  return { ...opened, next: (most) => client.call('next', { most }), close: client.close }
}

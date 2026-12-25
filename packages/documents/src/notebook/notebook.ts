import { readWhole, type FileSource, type Progress } from '../file/bytes'
import { createWorkerClient } from '../worker/rpc'
import { startWorker } from '../worker/start'
import type { NotebookMethods } from './notebook.worker'
import workerUrl from './notebook.worker.ts?worker&url'
import type { Notebook } from './read'

/** A text is held at most this long: V8 has no longer one. */
export const NOTEBOOK_BYTES = 500 * 1024 * 1024

export const openNotebook = async (source: FileSource, signal: AbortSignal, onProgress?: Progress): Promise<Notebook> => {
  const bytes = await readWhole(source, NOTEBOOK_BYTES, signal, onProgress)
  const client = createWorkerClient<NotebookMethods>(startWorker(workerUrl))
  try {
    return await client.call('read', { bytes }, { transfer: [bytes], signal, long: true })
  } finally {
    client.close()
  }
}

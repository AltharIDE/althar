import { readWhole, type FileSource, type Progress } from '../file/bytes'
import { checkOfficePackage } from '../file/officePackage'
import type { Pages } from '../pages/pages'
import { openWorkerPages } from '../pages/workerPages'
import { startWorker } from '../worker/start'
import workerUrl from './word.worker.ts?worker&url'

/** Past this, what the engine lays out is more than its memory holds: 9 MB of text alone takes 1.5 GB. */
export const WORD_BYTES = 256 * 1024 * 1024

export const openWord = async (source: FileSource, signal: AbortSignal, onProgress?: Progress): Promise<Pages> => {
  const bytes = await readWhole(source, WORD_BYTES, signal, onProgress)
  checkOfficePackage(bytes)
  return openWorkerPages(startWorker(workerUrl), bytes, signal)
}

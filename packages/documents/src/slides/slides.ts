import { readWhole, type FileSource, type Progress } from '../file/bytes'
import { checkOfficePackage } from '../file/officePackage'
import type { Pages } from '../pages/pages'
import { openWorkerPages } from '../pages/workerPages'
import { startWorker } from '../worker/start'
import workerUrl from './slides.worker.ts?worker&url'

/** A deck of photos and films is large without being slow, so it may be larger than a document of text. */
export const SLIDES_BYTES = 512 * 1024 * 1024

export const openSlides = async (source: FileSource, signal: AbortSignal, onProgress?: Progress): Promise<Pages> => {
  const bytes = await readWhole(source, SLIDES_BYTES, signal, onProgress)
  checkOfficePackage(bytes)
  return openWorkerPages(startWorker(workerUrl), bytes, signal)
}

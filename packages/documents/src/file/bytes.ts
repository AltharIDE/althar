import { DocumentError, type FailureCode } from '../worker/failure'

/** A file to show: the address its bytes are read at, and its size where it is known. */
export interface FileSource {
  readonly url: string
  readonly bytes?: number
}

/** How far a file is read: what has come, of how much where that is known. */
export type Progress = (read: number, total: number | null) => void

const REFUSED: Record<number, FailureCode> = { 404: 'gone', 410: 'gone', 413: 'too-large', 415: 'damaged', 502: 'away' }

const answered = async (url: string, init: RequestInit): Promise<Response> => {
  const response = await fetch(url, init).catch((error: unknown) => {
    if (init.signal?.aborted === true) throw error
    throw new DocumentError('away')
  })
  if (!response.ok) throw new DocumentError(REFUSED[response.status] ?? 'away')
  return response
}

/** The whole file, refused before it is read where it is more than `most`. */
export const readWhole = async (source: FileSource, most: number, signal: AbortSignal, onProgress?: Progress): Promise<ArrayBuffer> => {
  if ((source.bytes ?? 0) > most) throw new DocumentError('too-large')
  const response = await answered(source.url, { signal })
  const said = Number(response.headers.get('content-length'))
  const total = said > 0 ? said : (source.bytes ?? null)
  if (total !== null && total > most) {
    void response.body?.cancel()
    throw new DocumentError('too-large')
  }
  if (response.body === null) return response.arrayBuffer()
  const pieces: Array<Uint8Array> = []
  let read = 0
  const reader = response.body.getReader()
  for (;;) {
    const next = await reader.read().catch((error: unknown) => {
      if (signal.aborted) throw error
      // The file changed under it, or the workspace went away part way.
      throw new DocumentError('changed')
    })
    if (next.done) break
    pieces.push(next.value)
    read += next.value.length
    if (read > most) {
      void reader.cancel()
      throw new DocumentError('too-large')
    }
    onProgress?.(read, total)
  }
  const whole = new Uint8Array(read)
  let at = 0
  for (const piece of pieces) {
    whole.set(piece, at)
    at += piece.length
  }
  return whole.buffer
}

/** The bytes from one to another, not counting the last, and how many there are in all. */
export const readPart = async (
  source: FileSource,
  from: number,
  to: number,
  signal: AbortSignal,
): Promise<{ readonly bytes: Uint8Array; readonly total: number }> => {
  const response = await answered(source.url, { signal, headers: { range: `bytes=${from}-${to - 1}` } })
  const bytes = new Uint8Array(await response.arrayBuffer())
  const total = Number(/\/(\d+)$/.exec(response.headers.get('content-range') ?? '')?.[1] ?? bytes.length)
  // A server that knows no ranges sends the file whole.
  return response.status === 206 ? { bytes, total } : { bytes: bytes.subarray(from, to), total: bytes.length }
}

import { FILE_PIECE, type FilePiece, refusedAs } from '@althar/contracts'

import type { FileNamed, PieceWanted } from '../workspaces/pictures'
import { fileAsked } from './fileAddress'

/*
 * The files a thread shows, served to the window's viewer from its home: a
 * stream of pieces, read as they are taken, so a long video plays from where
 * the person is and a large deck is never held whole here. A range is
 * answered as one, as a video or an audio player asks. What a file is comes
 * from its name and is never a page: nothing served here runs in the window.
 */

/** A piece of a file's bytes, from the window's workspace; failing with the workspace's own error. */
export type ReadPiece = (file: FileNamed, wanted: PieceWanted, signal: AbortSignal) => Promise<FilePiece>

/** Makes a JPEG of a photo only the system can read; null where this computer can't. */
export type ToJpeg = (bytes: Uint8Array) => Promise<Uint8Array | null>

/** The largest photo made into a JPEG: it is held whole for it. */
export const PHOTO_BYTES = 64 * 1024 * 1024

/** What the window draws itself, by what a name ends in; anything else is bytes, for the viewer's own code to read. */
const TYPES: Readonly<Record<string, string>> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
  avif: 'image/avif',
  svg: 'image/svg+xml',
  bmp: 'image/bmp',
  ico: 'image/x-icon',
  mp4: 'video/mp4',
  m4v: 'video/mp4',
  // A QuickTime movie holds what an MP4 does, and Chromium plays it under that name alone.
  mov: 'video/mp4',
  webm: 'video/webm',
  mp3: 'audio/mpeg',
  m4a: 'audio/mp4',
  wav: 'audio/wav',
  ogg: 'audio/ogg',
  flac: 'audio/flac',
}

const typeOf = (path: string) => TYPES[/\.([a-z0-9]+)$/i.exec(path)?.[1]?.toLowerCase() ?? ''] ?? 'application/octet-stream'

const HEADERS = {
  'x-content-type-options': 'nosniff',
  // A file is read again as it changes, by a new address or a new opening: nothing here is kept.
  'cache-control': 'no-store',
  // The window is a page of a file's origin, and so is what it runs apart.
  'access-control-allow-origin': 'null',
  // How much there is, which the viewer counts its reading by.
  'access-control-expose-headers': 'content-length, content-range',
  'content-security-policy': "default-src 'none'; style-src 'unsafe-inline'; sandbox",
} as const

const refusal = (status: number) => new Response(null, { status, headers: HEADERS })

/** Why a workspace gave nothing, as a status the viewer says in words: not there, too large to read, or not to be reached. */
const statusOf = (error: unknown) => (refusedAs(error, 'NotFound') ? 404 : refusedAs(error, 'DocumentRefused') ? 413 : 502)

/** The bytes a range asks for, of a file `size` long: null for none asked, 'none' where the file has none of them. */
export const rangeOf = (header: string | null, size: number): { readonly from: number; readonly to: number } | 'none' | null => {
  const asked = /^bytes=(\d*)-(\d*)$/.exec(header ?? '')
  if (asked === null || (asked[1] === '' && asked[2] === '')) return null
  const last = size - 1
  const from = asked[1] === '' ? Math.max(0, size - Number(asked[2])) : Number(asked[1])
  const to = asked[1] === '' || asked[2] === '' ? last : Math.min(last, Number(asked[2]))
  return from > to ? 'none' : { from, to }
}

/** The first piece a range needs, before the file's size is known: no more than it asks for. */
const firstOf = (header: string | null) => {
  const [, from = '0', to = ''] = /^bytes=(\d+)-(\d*)$/.exec(header ?? '') ?? []
  const offset = Number(from)
  return { offset, length: to === '' ? FILE_PIECE : Math.min(FILE_PIECE, Math.max(1, Number(to) - offset + 1)) }
}

/** A file whole, from its pieces: each of the same bytes as the first. */
const whole = async (read: ReadPiece, file: FileNamed, first: FilePiece, signal: AbortSignal) => {
  const parts = [Buffer.from(first.bodyBase64, 'base64')]
  let held = parts[0]?.length ?? 0
  while (held < first.bytes) {
    const next = await read(file, { offset: held, length: FILE_PIECE, version: first.version }, signal)
    const bytes = Buffer.from(next.bodyBase64, 'base64')
    if (next.version !== first.version || bytes.length === 0) throw new Error('The file changed as it was read.')
    parts.push(bytes)
    held += bytes.length
  }
  return Buffer.concat(parts)
}

/** Answers a file's address, for a window on the home `read` reads from. */
export const serveFile =
  (read: ReadPiece, toJpeg: ToJpeg) =>
  async (request: Request): Promise<Response> => {
    const asked = fileAsked(request.url)
    if (asked === null || (request.method !== 'GET' && request.method !== 'HEAD')) return refusal(404)
    const { file } = asked
    const header = request.headers.get('range')
    const stopped = new AbortController()
    const signal = AbortSignal.any([request.signal, stopped.signal])
    try {
      const wanted = firstOf(asked.jpeg ? null : header)
      const first = await read(file, wanted, signal)
      if (asked.jpeg) {
        if (first.bytes > PHOTO_BYTES) return refusal(413)
        const jpeg = await toJpeg(await whole(read, file, first, signal))
        return jpeg === null ? refusal(415) : new Response(new Uint8Array(jpeg), { headers: { ...HEADERS, 'content-type': 'image/jpeg' } })
      }
      const range = rangeOf(header, first.bytes)
      if (range === 'none') return new Response(null, { status: 416, headers: { ...HEADERS, 'content-range': `bytes */${first.bytes}` } })
      const { from, to } = range ?? { from: 0, to: first.bytes - 1 }
      let at = from
      // A range from the file's end starts elsewhere than was read to learn its size.
      let held = from === wanted.offset ? Buffer.from(first.bodyBase64, 'base64') : null
      const after = async (offset: number, length: number) => {
        const next = await read(file, { offset, length, version: first.version }, signal)
        if (next.version !== first.version) throw new Error('The file changed as it was read.')
        return Buffer.from(next.bodyBase64, 'base64')
      }
      const body = new ReadableStream<Uint8Array>(
        {
          pull: async (controller) => {
            if (at > to) return controller.close()
            try {
              const piece: Buffer = held ?? (await after(at, Math.min(FILE_PIECE, to - at + 1)))
              held = null
              if (piece.length === 0) throw new Error('The file ended before it said it would.')
              const bytes = piece.subarray(0, to - at + 1)
              at += bytes.length
              controller.enqueue(new Uint8Array(bytes))
            } catch (error) {
              controller.error(error)
            }
          },
          cancel: () => stopped.abort(),
        },
        { highWaterMark: 1 },
      )
      return new Response(request.method === 'HEAD' ? null : body, {
        status: range === null ? 200 : 206,
        headers: {
          ...HEADERS,
          'content-type': typeOf(asked.name),
          'content-length': String(to - from + 1),
          'accept-ranges': 'bytes',
          ...(range === null ? {} : { 'content-range': `bytes ${from}-${to}/${first.bytes}` }),
        },
      })
    } catch (error) {
      return refusal(statusOf(error))
    }
  }

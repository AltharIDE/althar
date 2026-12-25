// @vitest-environment node
import { ApiError, FILE_PIECE } from '@althar/contracts'
import { describe, expect, it, vi } from 'vitest'

import { canvasFileUrl, fileAsked, fileUrl } from '../../../src/main/files/fileAddress'
import { PHOTO_BYTES, rangeOf, serveFile } from '../../../src/main/files/serveFile'
import type { FileNamed, PieceWanted } from '../../../src/main/workspaces/pictures'

/*
 * A file a thread shows, served to the window's viewer from its home a piece
 * at a time: whole, or the range a video asks for; never as a page.
 */

const THREAD = `thr_${'a'.repeat(32)}`
const CANVAS = `cnv_${'b'.repeat(32)}`

/** A workspace with one file of these bytes, saying what it was asked. */
const home = (bytes: Uint8Array, version: (asked: number) => string = () => 'one') => {
  const asked: Array<PieceWanted & { readonly file: FileNamed }> = []
  const read = vi.fn(async (file: FileNamed, wanted: PieceWanted) => {
    asked.push({ file, ...wanted })
    return {
      bytes: bytes.length,
      version: version(asked.length),
      bodyBase64: Buffer.from(bytes.subarray(wanted.offset, wanted.offset + wanted.length)).toString('base64'),
    }
  })
  return { read, asked }
}

const LONG = Uint8Array.from({ length: FILE_PIECE * 2 + 5 }, (_, at) => at % 251)
const get = (url: string, range?: string) => new Request(url, range === undefined ? {} : { headers: { range } })
const bytesOf = async (response: Response) => new Uint8Array(await response.arrayBuffer())

describe('a file’s address', () => {
  it('names a thread’s file by its path, whatever is in it, and how it was before, and comes back the same', () => {
    for (const path of ['docs/report.pdf', '/Users/me/a b/rapport é.docx', 'what?#100%.xlsx', 'a/../b.pdf']) {
      expect(fileAsked(fileUrl({ threadId: THREAD, path }))).toEqual({
        file: { kind: 'thread', threadId: THREAD, path, side: null },
        name: path,
        jpeg: false,
      })
      expect(fileAsked(fileUrl({ threadId: THREAD, path, side: 'before', version: 'turn 2' }))?.file).toMatchObject({
        path,
        side: 'before',
      })
    }
    expect(fileAsked(`${fileUrl({ threadId: THREAD, path: 'a.heic', version: '1' })}&as=jpeg`)?.jpeg).toBe(true)
    expect(fileAsked(canvasFileUrl(CANVAS, 3, 'deck.pptx'))?.file).toEqual({
      kind: 'canvas',
      canvasId: CANVAS,
      number: 3,
      path: 'deck.pptx',
    })
  })

  it('is nothing where it names no thread, file or side there can be', () => {
    for (const url of [
      'nonsense',
      'https://example.com/a.pdf',
      `althar-file://thread/${THREAD}`,
      `althar-file://thread/${THREAD}/`,
      `althar-file://thread/me/a.pdf`,
      `althar-file://thread/${THREAD}/a/b.pdf`,
      `althar-file://thread/${THREAD}/%E0%A4%A.pdf`,
      `althar-file://thread/${THREAD}/a.pdf?side=after`,
      `althar-file://elsewhere/${THREAD}/a.pdf`,
      `althar-file://canvas/${CANVAS}/0/a.pdf`,
      `althar-file://canvas/${CANVAS}/1`,
    ])
      expect(fileAsked(url), url).toBeNull()
  })
})

describe('serving a file', () => {
  it('streams it whole, a piece at a time, each of the same bytes', async () => {
    const { read, asked } = home(LONG)
    const response = await serveFile(read, async () => null)(get(fileUrl({ threadId: THREAD, path: 'talk.mp4' })))
    expect(response.status).toBe(200)
    expect(Object.fromEntries(response.headers)).toMatchObject({
      'content-type': 'video/mp4',
      'content-length': String(LONG.length),
      'accept-ranges': 'bytes',
      'x-content-type-options': 'nosniff',
    })
    expect(Buffer.compare(await bytesOf(response), LONG)).toBe(0)
    expect(asked.map(({ offset, version }) => [offset, version])).toEqual([
      [0, undefined],
      [FILE_PIECE, 'one'],
      [FILE_PIECE * 2, 'one'],
    ])
  })

  it('answers the range a player asks for, from where it starts, from the file’s end too', async () => {
    const serve = serveFile(home(LONG).read, async () => null)
    const url = fileUrl({ threadId: THREAD, path: 'talk.mov' })
    for (const [range, from, to] of [
      ['bytes=10-19', 10, 19],
      [`bytes=${LONG.length - 4}-`, LONG.length - 4, LONG.length - 1],
      ['bytes=-3', LONG.length - 3, LONG.length - 1],
      [`bytes=${LONG.length - 2}-${LONG.length + 50}`, LONG.length - 2, LONG.length - 1],
    ] as const) {
      const response = await serve(get(url, range))
      expect([response.status, response.headers.get('content-range')]).toEqual([206, `bytes ${from}-${to}/${LONG.length}`])
      expect(await bytesOf(response)).toEqual(LONG.slice(from, to + 1))
    }
    const past = await serve(get(url, `bytes=${LONG.length}-`))
    expect([past.status, past.headers.get('content-range')]).toEqual([416, `bytes */${LONG.length}`])
    expect(rangeOf('bytes=a-b', 10)).toBeNull()
    expect(rangeOf('bytes=-', 10)).toBeNull()
  })

  it('never gives a page or a script as one', async () => {
    const serve = serveFile(home(new Uint8Array(3)).read, async () => null)
    for (const path of ['index.html', 'a.js', 'a.xhtml', 'noextension', 'report.pdf']) {
      const response = await serve(get(fileUrl({ threadId: THREAD, path })))
      expect(response.headers.get('content-type'), path).toBe('application/octet-stream')
      expect(response.headers.get('content-security-policy')).toContain('sandbox')
    }
  })

  it('gives a sent file, whose path is an id, the type its name says', async () => {
    const serve = serveFile(home(new Uint8Array(3)).read, async () => null)
    const typed = async (name: string) =>
      (await serve(get(fileUrl({ threadId: THREAD, path: 'input_1:1', side: 'sent', name })))).headers.get('content-type')
    expect(await typed('logo & mark.svg')).toBe('image/svg+xml')
    expect(await typed('talk.mov')).toBe('video/mp4')
    expect(await typed('page.html')).toBe('application/octet-stream')
  })

  it('asks its home for no more than the range wanted', async () => {
    const { read, asked } = home(LONG)
    await bytesOf(await serveFile(read, async () => null)(get(fileUrl({ threadId: THREAD, path: 'a.pdf' }), 'bytes=10-19')))
    expect(asked.map(({ offset, length }) => [offset, length])).toEqual([[10, 10]])
  })

  it('stops a file that changes as it is read, rather than give half of each', async () => {
    const response = await serveFile(home(LONG, (n) => `v${n}`).read, async () => null)(get(fileUrl({ threadId: THREAD, path: 'a.pdf' })))
    await expect(response.arrayBuffer()).rejects.toThrow('changed')
  })

  it('stops one that ends before it said it would', async () => {
    const read = async (_file: FileNamed, wanted: PieceWanted) => ({
      bytes: 100,
      version: 'one',
      bodyBase64: wanted.offset === 0 ? 'AAAA' : '',
    })
    const response = await serveFile(read, async () => null)(get(fileUrl({ threadId: THREAD, path: 'a.pdf' })))
    await expect(response.arrayBuffer()).rejects.toThrow('ended')
  })

  it('says by its status why there is none: gone, too large to read, or its home not reached', async () => {
    const failing = (error: unknown) =>
      serveFile(
        () => Promise.reject(error),
        async () => null,
      )(get(fileUrl({ threadId: THREAD, path: 'a.pdf' })))
    const coded = (code: ApiError['code']) => new ApiError({ reason: 'x', message: 'x', code })
    expect((await failing(coded({ _tag: 'NotFound' }))).status).toBe(404)
    expect((await failing(coded({ _tag: 'DocumentRefused', why: 'too_large' }))).status).toBe(413)
    expect((await failing(new Error('No window is connected to this workspace.'))).status).toBe(502)
    const serve = serveFile(home(LONG).read, async () => null)
    expect((await serve(get('althar-file://thread/x/y'))).status).toBe(404)
    expect((await serve(new Request(fileUrl({ threadId: THREAD, path: 'a.pdf' }), { method: 'POST' }))).status).toBe(404)
  })

  it('gives a photo only the system reads as a JPEG, where this computer makes one', async () => {
    const url = `${fileUrl({ threadId: THREAD, path: 'photo.heic' })}?as=jpeg`
    const toJpeg = vi.fn(async (bytes: Uint8Array) => new Uint8Array([bytes.length % 256]))
    const response = await serveFile(home(LONG).read, toJpeg)(get(url))
    expect(response.headers.get('content-type')).toBe('image/jpeg')
    expect(Buffer.compare(toJpeg.mock.calls[0]?.[0] ?? new Uint8Array(), LONG)).toBe(0)
    expect((await serveFile(home(LONG).read, async () => null)(get(url))).status).toBe(415)
    const huge = async () => ({ bytes: PHOTO_BYTES + 1, version: 'one', bodyBase64: '' })
    expect((await serveFile(huge, toJpeg)(get(url))).status).toBe(413)
    expect((await serveFile(home(LONG, (n) => `v${n}`).read, toJpeg)(get(url))).status).toBe(502)
  })
})

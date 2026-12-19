import { afterEach, describe, expect, it, vi } from 'vite-plus/test'

import { readPart, readWhole } from '../../src/file/bytes'
import { failureOf } from '../../src/worker/failure'
import { partOf, unhurried } from '../support/app'

const URL = 'https://althar.test/file'
const bytes = new TextEncoder().encode('What the file says.')

const answers = (response: (request: Request) => Response | Promise<Response>) => {
  const asked = vi.fn<(input: string, init: RequestInit) => Promise<Response>>(async (input, init) => response(new Request(input, init)))
  vi.stubGlobal('fetch', asked)
  return asked
}

/** An answer that comes in pieces, and then ends, or breaks off. */
const inPieces = (pieces: ReadonlyArray<string>, broken?: Error, headers: Record<string, string> = {}) => {
  const waiting = [...pieces]
  const cancelled = vi.fn<() => void>()
  const body = new ReadableStream<Uint8Array<ArrayBuffer>>({
    pull: (controller) => {
      const next = waiting.shift()
      if (next !== undefined) controller.enqueue(new TextEncoder().encode(next))
      else if (broken === undefined) controller.close()
      else controller.error(broken)
    },
    cancel: cancelled,
  })
  return { response: () => new Response(body, { headers }), cancelled }
}

const textOf = (read: ArrayBuffer | Uint8Array) => new TextDecoder().decode(read)

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('a file read whole', () => {
  it('is put together from the pieces it comes in, saying how far it is', async () => {
    answers(inPieces(['one ', 'two ', 'three'], undefined, { 'content-length': '13' }).response)
    const progress = vi.fn<(read: number, total: number | null) => void>()
    expect(textOf(await readWhole({ url: URL }, 100, unhurried(), progress))).toBe('one two three')
    expect(progress.mock.calls).toEqual([
      [4, 13],
      [8, 13],
      [13, 13],
    ])
  })

  it('says how far it is of the size it was listed with, or of no known one', async () => {
    const progress = vi.fn<(read: number, total: number | null) => void>()
    answers(inPieces(['one']).response)
    await readWhole({ url: URL, bytes: 3 }, 100, unhurried(), progress)
    answers(inPieces(['one']).response)
    await readWhole({ url: URL }, 100, unhurried(), progress)
    expect(progress.mock.calls).toEqual([
      [3, 3],
      [3, null],
    ])
  })

  it('may be empty', async () => {
    answers(() => new Response(null))
    expect((await readWhole({ url: URL }, 100, unhurried())).byteLength).toBe(0)
  })

  it('is never asked for where it is listed larger than can be held', async () => {
    const asked = answers(() => new Response(bytes))
    expect(await readWhole({ url: URL, bytes: 101 }, 100, unhurried()).catch(failureOf)).toBe('too-large')
    expect(asked).not.toHaveBeenCalled()
  })

  it('stops where the host says it is larger than can be held', async () => {
    const { response, cancelled } = inPieces(['a'.repeat(101)], undefined, { 'content-length': '101' })
    answers(response)
    expect(await readWhole({ url: URL }, 100, unhurried()).catch(failureOf)).toBe('too-large')
    expect(cancelled).toHaveBeenCalled()
  })

  it('stops once more has come than can be held, where nobody said how large it is', async () => {
    const { response, cancelled } = inPieces(['a'.repeat(60), 'b'.repeat(60), 'c'.repeat(60)])
    answers(response)
    const progress = vi.fn<(read: number, total: number | null) => void>()
    expect(await readWhole({ url: URL }, 100, unhurried(), progress).catch(failureOf)).toBe('too-large')
    expect(progress.mock.calls).toEqual([[60, null]])
    expect(cancelled).toHaveBeenCalled()
  })

  it('changed under it where it breaks off part way', async () => {
    answers(inPieces(['one '], new TypeError('network error')).response)
    expect(await readWhole({ url: URL }, 100, unhurried()).catch(failureOf)).toBe('changed')
  })

  it('says it was given up, not that it changed, where the person closed it part way', async () => {
    const closed = new AbortController()
    const gaveUp = new DOMException('Aborted', 'AbortError')
    answers(inPieces(['one '], gaveUp).response)
    const reading = readWhole({ url: URL }, 100, closed.signal, () => closed.abort())
    await expect(reading).rejects.toBe(gaveUp)
  })
})

describe('a file that does not come', () => {
  it.each([
    [404, 'gone'],
    [410, 'gone'],
    [413, 'too-large'],
    [415, 'damaged'],
    [502, 'away'],
    [500, 'away'],
  ] as const)('answered %i, is %s', async (status, failure) => {
    answers(() => new Response(null, { status }))
    expect(await readWhole({ url: URL }, 100, unhurried()).catch(failureOf)).toBe(failure)
    expect(await readPart({ url: URL }, 0, 10, unhurried()).catch(failureOf)).toBe(failure)
  })

  it('is away where nothing answers', async () => {
    answers(() => Promise.reject(new TypeError('Failed to fetch')))
    expect(await readWhole({ url: URL }, 100, unhurried()).catch(failureOf)).toBe('away')
  })

  it('is neither where the person closed it before it answered', async () => {
    const gaveUp = new DOMException('Aborted', 'AbortError')
    answers(() => Promise.reject(gaveUp))
    await expect(readWhole({ url: URL }, 100, AbortSignal.abort())).rejects.toBe(gaveUp)
  })
})

describe('a part of a file', () => {
  it('is the bytes asked for, and how many there are in all', async () => {
    const asked = answers((request) => partOf(bytes, request))
    const { bytes: part, total } = await readPart({ url: URL }, 5, 13, unhurried())
    expect(textOf(part)).toBe('the file')
    expect(total).toBe(bytes.length)
    expect(new Headers(asked.mock.calls[0]?.[1].headers).get('range')).toBe('bytes=5-12')
  })

  it('is cut from the whole where the server knows no parts', async () => {
    answers(() => new Response(bytes))
    const { bytes: part, total } = await readPart({ url: URL }, 5, 13, unhurried())
    expect(textOf(part)).toBe('the file')
    expect(total).toBe(bytes.length)
  })

  it('is all there is where the server doesn’t say how much that is', async () => {
    answers(() => new Response(bytes, { status: 206 }))
    expect((await readPart({ url: URL }, 0, 100, unhurried())).total).toBe(bytes.length)
  })
})

import { waitFor } from '@althar/testing'
import { afterEach, describe, expect, it, vi } from 'vite-plus/test'

import { DocumentError, failureOf } from '../../src/worker/failure'
import { createWorkerClient, serveWorker, SupersededError, Transfer, WorkerClosedError, type Method } from '../../src/worker/rpc'
import { End, workerOf } from '../support/workers'

type Echo = {
  readonly say: Method<string, string>
  readonly measure: Method<ArrayBuffer, number>
  readonly picture: Method<undefined, ImageBitmap>
}

/** A worker whose `say` waits for the test to let each call go. */
const held = () => {
  const started: Array<{ readonly input: string; readonly signal: AbortSignal; readonly go: (said?: unknown) => void }> = []
  const { worker, end } = workerOf(() =>
    serveWorker<Echo>({
      say: (input, signal) =>
        new Promise<string>((resolve, reject) => {
          started.push({ input, signal, go: (said = input) => (typeof said === 'string' ? resolve(said) : reject(said)) })
        }),
      measure: (bytes) => bytes.byteLength,
      picture: () => {
        const bitmap = new OffscreenCanvas(2, 2).transferToImageBitmap()
        return new Transfer(bitmap, [bitmap])
      },
    }),
  )
  /** The call it ran at this place, once it has. */
  const nth = (at: number) => waitFor(() => started[at]).then((call) => call!)
  return { client: createWorkerClient<Echo>(worker), started, nth, end }
}

afterEach(() => {
  vi.useRealTimers()
})

describe('a call to a worker', () => {
  it('answers with what its method returns', async () => {
    const { client, nth } = held()
    const said = client.call('say', 'hello')
    ;(await nth(0)).go('hello back')
    expect(await said).toBe('hello back')
    expect(client.failed()).toBe(false)
  })

  it('moves the bytes it hands over, rather than copying them', async () => {
    const { client } = held()
    const bytes = new ArrayBuffer(2048)
    expect(await client.call('measure', bytes, { transfer: [bytes] })).toBe(2048)
    expect(bytes.byteLength).toBe(0)
  })

  it('moves a picture back to the window', async () => {
    const { client } = held()
    const picture = await client.call('picture', undefined)
    expect(picture).toBeInstanceOf(ImageBitmap)
    expect([picture.width, picture.height]).toEqual([2, 2])
  })

  it('runs after the ones before it, one at a time', async () => {
    const { client, started, nth } = held()
    const answers = [client.call('say', 'first'), client.call('say', 'second')]
    const first = await nth(0)
    expect(await client.call('say', 'never runs', { signal: AbortSignal.abort() }).catch((error: unknown) => error)).toBeInstanceOf(
      WorkerClosedError,
    )
    expect(started).toHaveLength(1)
    first.go()
    ;(await nth(1)).go()
    expect(await Promise.all(answers)).toEqual(['first', 'second'])
    expect(started.map(({ input }) => input)).toEqual(['first', 'second'])
  })

  it('gives way to a newer one of the same key while it waits, and never once it runs', async () => {
    const { client, started, nth } = held()
    const running = client.call('say', 'running', { key: 'frame' })
    const first = await nth(0)
    const waiting = client.call('say', 'waiting', { key: 'frame' })
    const other = client.call('say', 'other', { key: 'cells' })
    const newest = client.call('say', 'newest', { key: 'frame' })
    await expect(waiting).rejects.toBeInstanceOf(SupersededError)
    first.go()
    ;(await nth(1)).go()
    ;(await nth(2)).go()
    expect(await Promise.all([running, other, newest])).toEqual(['running', 'other', 'newest'])
    expect(started.map(({ input }) => input)).toEqual(['running', 'other', 'newest'])
  })

  it('never runs once it is aborted as it waits', async () => {
    const { client, nth } = held()
    const asked = new AbortController()
    const before = client.call('say', 'before')
    const first = await nth(0)
    const waiting = client.call('say', 'waiting', { signal: asked.signal })
    const after = client.call('say', 'after')
    asked.abort()
    await expect(waiting).rejects.toBeInstanceOf(WorkerClosedError)
    first.go()
    ;(await nth(1)).go()
    expect(await Promise.all([before, after])).toEqual(['before', 'after'])
  })

  it.each([
    ['answers', 'too late'],
    ['fails', new Error('too late')],
  ])('tells its method it is aborted as it runs, and drops what it %s', async (_, late) => {
    const { client, nth, end } = held()
    const asked = new AbortController()
    const running = client.call('say', 'running', { signal: asked.signal })
    const first = await nth(0)
    asked.abort()
    await expect(running).rejects.toBeInstanceOf(WorkerClosedError)
    await waitFor(() => first.signal.aborted)
    const replies = vi.fn<(event: Event) => void>()
    end.addEventListener('message', replies)
    first.go(late)
    const next = client.call('say', 'next')
    ;(await nth(1)).go()
    expect(await next).toBe('next')
    // Only the second one's.
    expect(replies).toHaveBeenCalledTimes(1)
  })

  it('frees the picture of an answer that crossed its abort on the way', async () => {
    const window = new End()
    const posted: Array<unknown> = []
    const client = createWorkerClient<Echo>(Object.assign(window, { postMessage: (data: unknown) => posted.push(data) }) as never)
    const asked = new AbortController()
    const picture = client.call('picture', undefined, { signal: asked.signal })
    asked.abort()
    await expect(picture).rejects.toBeInstanceOf(WorkerClosedError)
    expect(posted).toEqual([expect.objectContaining({ id: 1, method: 'picture' }), { cancel: 1 }])
    const bitmap = new OffscreenCanvas(1, 1).transferToImageBitmap()
    const close = vi.spyOn(bitmap, 'close')
    const reply = (data: unknown) => window.dispatchEvent(new MessageEvent('message', { data }))
    reply({ id: 1, ok: true, value: bitmap, transferred: [bitmap] })
    expect(close).toHaveBeenCalledTimes(1)
    reply({ id: 1, ok: false, superseded: false, message: 'late' })
    expect(client.failed()).toBe(false)
  })
})

describe('a call that fails', () => {
  it('carries the code the viewer has words for', async () => {
    const { client, nth } = held()
    const said = client.call('say', 'locked').catch((error: unknown) => error)
    ;(await nth(0)).go(new DocumentError('password', 'It is locked.'))
    const error = await said
    expect(error).toBeInstanceOf(DocumentError)
    expect(failureOf(error)).toBe('password')
    expect(error).toHaveProperty('message', 'It is locked.')
  })

  it("says an engine's own error as a file that doesn't read", async () => {
    const { client, nth } = held()
    const said = client.call('say', 'broken').catch((error: unknown) => error)
    ;(await nth(0)).go(new Error('offset 12 out of bounds'))
    const error = await said
    expect(error).not.toBeInstanceOf(DocumentError)
    expect(error).toHaveProperty('message', 'offset 12 out of bounds')
    expect(failureOf(error)).toBe('damaged')
  })

  it('says what was thrown where it is no error', async () => {
    const { client, nth } = held()
    const said = client.call('say', 'odd')
    ;(await nth(0)).go(42)
    await expect(said).rejects.toThrow('42')
  })

  it('fails by name where the worker has no such method, and goes on with the next', async () => {
    const { worker } = workerOf(() => serveWorker<Pick<Echo, 'measure'>>({ measure: (bytes) => bytes.byteLength }))
    const client = createWorkerClient<Echo & { readonly toString: Method<null, string> }>(worker)
    await expect(client.call('say', 'hello')).rejects.toThrow('Unknown method say')
    // Nor is one that every object has a method of the worker's.
    await expect(client.call('toString', null)).rejects.toThrow('Unknown method toString')
    expect(await client.call('measure', new ArrayBuffer(3))).toBe(3)
  })
})

describe('a worker that stops', () => {
  it.each([
    ['its code fails', 'error'],
    ['a message of it cannot be read', 'messageerror'],
  ])('fails every call as %s, those waiting and those to come', async (_, event) => {
    const { client, nth, end } = held()
    const waiting = [client.call('say', 'one'), client.call('say', 'two')].map((call) => call.catch(failureOf))
    await nth(0)
    end.dispatchEvent(Object.assign(new Event(event), { message: 'out of memory' }))
    expect(await Promise.all(waiting)).toEqual(['stopped', 'stopped'])
    expect(client.failed()).toBe(true)
    expect(end.stopped).toBe(true)
    expect(await client.call('say', 'three').catch(failureOf)).toBe('stopped')
  })

  it('is stopped as its file closes, and its calls say so', async () => {
    const { client, nth, end } = held()
    const waiting = client.call('say', 'one')
    await nth(0)
    client.close()
    await expect(waiting).rejects.toBeInstanceOf(WorkerClosedError)
    await expect(client.call('say', 'two')).rejects.toBeInstanceOf(WorkerClosedError)
    expect(end.stopped).toBe(true)
  })

  it('is given half a minute to answer, and three for what may take long', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const silent = () => {
      const { worker, end } = workerOf(() => {})
      return { client: createWorkerClient<Echo>(worker), end }
    }
    const short = silent()
    const long = silent()
    const said = short.client.call('say', 'hello').catch((error: unknown) => error)
    const opened = long.client.call('say', 'a long document', { long: true }).catch((error: unknown) => error)
    vi.advanceTimersByTime(30_000)
    expect(failureOf(await said)).toBe('stopped')
    expect([short.end.stopped, long.end.stopped]).toEqual([true, false])
    vi.advanceTimersByTime(150_000)
    expect(failureOf(await opened)).toBe('stopped')
    expect(long.end.stopped).toBe(true)
  })
})

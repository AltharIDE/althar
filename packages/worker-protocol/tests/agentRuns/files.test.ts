import { createHash } from 'node:crypto'
import { setImmediate as nextTurn } from 'node:timers/promises'

import { create } from '@bufbuild/protobuf'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  makeWorkerFiles,
  MAX_WORKER_FILE_BYTES,
  MAX_WORKER_FILE_PART,
  MAX_WORKER_LISTED_FILES,
  MAX_WORKER_REFS,
  validWorkerFilePath,
  validWorkerPutPath,
  validWorkerRef,
  type WorkerRefsBundle,
} from '../../src/agentRuns/agentFiles.ts'
import {
  AgentFileChunkSchema,
  AgentFileListingSchema,
  AgentFileResultSchema,
  AgentRefsResultSchema,
  type AgentHomeFrame,
} from '../../src/index.ts'
import { workspaceId } from './worker.ts'

/*
 * The files of a run's checkout the home reads, lists, puts and brings refs into, one of each at a time: what it
 * asks the worker on the stream, what it takes back, and what ends the stream where the worker answers wrongly.
 */

const runId = `war_${'1'.repeat(32)}`
const digest = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest()

const files = ({ owns = (): boolean => true } = {}) => {
  const sent: Array<NonNullable<AgentHomeFrame['payload']>> = []
  const refused: string[] = []
  const exchange = makeWorkerFiles(
    runId,
    owns,
    (payload) => void sent.push(payload!),
    (message) => void refused.push(message),
  )
  /** The id of the last request of a kind the home sent. */
  const idOf = (kind: string) => {
    const frame = sent.findLast((one) => one.case === kind)
    return (frame?.value as { file?: { fileId: string } } | undefined)?.file?.fileId ?? ''
  }
  return { exchange, sent, refused, idOf }
}

afterEach(() => void vi.useRealTimers())

describe('a path of a worker’s checkout', () => {
  it('stays beneath its folder, out of git’s, and is plain', () => {
    expect(['src/a.ts', '.althar/notes.md', 'a/b/c'].every(validWorkerFilePath)).toBe(true)
    expect(['', '/a', 'a//b', '../a', 'a/./b', '.git/config', 'a/.GIT/x', 'a\\b', 'a\nb', 'x'.repeat(513)].some(validWorkerFilePath)).toBe(
      false,
    )
    expect(validWorkerPutPath('.althar/plan.md')).toBe(true)
    expect(validWorkerPutPath('src/plan.md')).toBe(false)
  })

  it('takes a ref beneath refs/, never HEAD nor Althar’s own transfer, at a full commit', () => {
    const commit = 'a'.repeat(40)
    expect(validWorkerRef({ name: 'refs/heads/main', commit })).toBe(true)
    expect(validWorkerRef({ name: 'refs/althar/review/1', commit: 'b'.repeat(64) })).toBe(true)
    for (const name of [
      'HEAD',
      'refs/althar/incoming/1',
      'refs/althar/have/1',
      'refs/heads/a..b',
      'refs/heads/a.lock',
      'refs/heads/',
      'refs/heads/@{1}',
    ])
      expect(validWorkerRef({ name, commit })).toBe(false)
    expect(validWorkerRef({ name: 'refs/heads/main', commit: 'main' })).toBe(false)
  })
})

describe('a file the home reads', () => {
  it('comes back in chunks, checked against its digest', async () => {
    const { exchange, sent, idOf, refused } = files()
    const bytes = Buffer.alloc(3_000, 7)
    const reading = exchange.read(workspaceId, 'src/a.ts')
    expect(sent[0]).toMatchObject({ case: 'fileRequest', value: { workspaceId, relativePath: 'src/a.ts' } })
    const file = { runId, fileId: idOf('fileRequest') }
    exchange.receive({ case: 'fileResult', value: create(AgentFileResultSchema, { file, size: bytes.length, sha256: digest(bytes) }) })
    exchange.receive({ case: 'fileChunk', value: create(AgentFileChunkSchema, { file, data: bytes.subarray(0, 2_048) }) })
    exchange.receive({ case: 'fileChunk', value: create(AgentFileChunkSchema, { file, data: bytes.subarray(2_048) }) })
    await expect(reading).resolves.toEqual({ bytes, sha256: digest(bytes).toString('hex') })
    expect(refused).toEqual([])
  })

  it('may be empty, or not on the worker', async () => {
    const { exchange, idOf } = files()
    const empty = exchange.read(workspaceId, 'empty')
    exchange.receive({
      case: 'fileResult',
      value: create(AgentFileResultSchema, { file: { runId, fileId: idOf('fileRequest') }, size: 0, sha256: digest(new Uint8Array()) }),
    })
    expect((await empty).bytes.length).toBe(0)
    const missing = exchange.read(workspaceId, 'missing')
    exchange.receive({
      case: 'fileResult',
      value: create(AgentFileResultSchema, { file: { runId, fileId: idOf('fileRequest') }, unavailable: true }),
    })
    await expect(missing).rejects.toThrow('The file is unavailable in this worker checkout.')
  })

  it('is asked one at a time, of a run the stream still owns, at a plain path', async () => {
    const { exchange } = files()
    void exchange.read(workspaceId, 'a')
    await expect(exchange.read(workspaceId, 'b')).rejects.toThrow('This worker file is unavailable.')
    await expect(files().exchange.read(workspaceId, '../a')).rejects.toThrow('This worker file is unavailable.')
    await expect(files({ owns: () => false }).exchange.read(workspaceId, 'a')).rejects.toThrow('This worker file is unavailable.')
  })

  it('ends the stream where the worker answers what wasn’t asked, or wrongly', () => {
    const answered = (send: (exchange: ReturnType<typeof files>['exchange'], file: { runId: string; fileId: string }) => void) => {
      const { exchange, idOf, refused } = files()
      void exchange.read(workspaceId, 'a').catch(() => undefined)
      send(exchange, { runId, fileId: idOf('fileRequest') })
      return refused
    }
    const result = (value: object) => ({ case: 'fileResult' as const, value: create(AgentFileResultSchema, value) })
    const chunk = (file: object, data: Uint8Array) => ({ case: 'fileChunk' as const, value: create(AgentFileChunkSchema, { file, data }) })
    expect(answered((exchange) => exchange.receive(result({ file: { runId, fileId: 'wfl_other' } })))).toEqual([
      'The worker sent a file for a different request.',
    ])
    const header = 'The worker sent an invalid file header.'
    expect(
      answered((exchange, file) => exchange.receive(result({ file, size: MAX_WORKER_FILE_BYTES + 1, sha256: new Uint8Array(32) }))),
    ).toEqual([header])
    expect(answered((exchange, file) => exchange.receive(result({ file, unavailable: true, size: 1 })))).toEqual([header])
    expect(answered((exchange, file) => exchange.receive(result({ file, size: 1, sha256: new Uint8Array(3) })))).toEqual([header])
    expect(
      answered((exchange, file) => {
        exchange.receive(result({ file, size: 1, sha256: new Uint8Array(32) }))
        exchange.receive(result({ file, size: 1, sha256: new Uint8Array(32) }))
      }),
    ).toEqual([header])
    const bytes = 'The worker sent an invalid file chunk.'
    expect(answered((exchange, file) => exchange.receive(chunk(file, new Uint8Array(1))))).toEqual([bytes])
    expect(
      answered((exchange, file) => {
        exchange.receive(result({ file, size: 1, sha256: new Uint8Array(32) }))
        exchange.receive(chunk(file, new Uint8Array(2)))
        exchange.receive(chunk(file, new Uint8Array()))
        exchange.receive(chunk(file, new Uint8Array(2_049)))
      }),
    ).toEqual([bytes, bytes, bytes])
    expect(
      answered((exchange, file) => {
        exchange.receive(result({ file, size: 1, sha256: new Uint8Array(32) }))
        exchange.receive(chunk(file, new Uint8Array(1)))
      }),
    ).toEqual(['The worker returned the wrong file checksum.'])
  })

  it('ends the stream where the worker doesn’t answer in a minute', () => {
    vi.useFakeTimers()
    const { exchange, refused } = files()
    void exchange.read(workspaceId, 'a')
    void exchange.list(workspaceId, 'src')
    void exchange.write(workspaceId, '.althar/a', new Uint8Array(1))
    vi.advanceTimersByTime(60_000)
    expect(refused).toEqual([
      'The worker did not return the requested file.',
      'The worker did not list the folder.',
      'The worker did not say whether it wrote the file.',
    ])
  })
})

describe('a part of a file the home reads', () => {
  const answer = (exchange: ReturnType<typeof files>['exchange'], fileId: string, body: string, about: object = {}) => {
    const file = { runId, fileId }
    const data = Buffer.from(body)
    const value = { file, size: data.length, sha256: digest(data), total: 5_000_000_000n, version: 'v1', ...about }
    exchange.receive({ case: 'fileResult', value: create(AgentFileResultSchema, value) })
    if (data.length > 0) exchange.receive({ case: 'fileChunk', value: create(AgentFileChunkSchema, { file, data }) })
  }
  const requests = (sent: ReturnType<typeof files>['sent']) =>
    sent.flatMap((one) => (one.case === 'fileRequest' ? [[one.value.relativePath, one.value.part?.offset, one.value.part?.length]] : []))

  it('comes back with how large the whole is and its version, however large, each in its turn', async () => {
    const { exchange, sent, idOf, refused } = files()
    const first = exchange.part(workspaceId, 'talk.mp4', 4_000_000_000, 5)
    const second = exchange.part(workspaceId, 'talk.mp4', 0, MAX_WORKER_FILE_PART * 2)
    await nextTurn()
    const whole = exchange.read(workspaceId, 'notes.md')
    expect(requests(sent)).toEqual([['talk.mp4', 4_000_000_000n, 5]])
    answer(exchange, idOf('fileRequest'), 'later')
    expect(await first).toEqual({ bytes: Buffer.from('later'), total: 5_000_000_000, version: 'v1' })
    await nextTurn()
    expect(requests(sent).at(-1)).toEqual(['talk.mp4', 0n, MAX_WORKER_FILE_PART])
    answer(exchange, idOf('fileRequest'), 'start')
    expect((await second)?.bytes.toString()).toBe('start')
    // A file read whole waits the parts out.
    await nextTurn()
    expect(requests(sent).at(-1)).toEqual(['notes.md', undefined, undefined])
    const after = exchange.part(workspaceId, 'talk.mp4', 0, 5)
    await nextTurn()
    expect(requests(sent)).toHaveLength(3)
    answer(exchange, idOf('fileRequest'), 'notes')
    expect((await whole).bytes.toString()).toBe('notes')
    await nextTurn()
    expect(requests(sent)).toHaveLength(4)
    answer(exchange, idOf('fileRequest'), '')
    expect((await after)?.bytes.length).toBe(0)
    expect(refused).toEqual([])
  })

  it('is none where the worker has no such file, and fails where it can’t be asked', async () => {
    const { exchange, idOf } = files()
    expect(await exchange.part(workspaceId, '../a', 0, 5)).toBeNull()
    const gone = exchange.part(workspaceId, 'gone.mp4', 0, 5)
    await nextTurn()
    exchange.receive({
      case: 'fileResult',
      value: create(AgentFileResultSchema, { file: { runId, fileId: idOf('fileRequest') }, unavailable: true }),
    })
    expect(await gone).toBeNull()
    await expect(files({ owns: () => false }).exchange.part(workspaceId, 'a', 0, 5)).rejects.toThrow('This worker file is unavailable.')
    const asked = exchange.part(workspaceId, 'a', 0, 5)
    const waiting = exchange.part(workspaceId, 'a', 5, 5)
    const ended = Promise.all([
      expect(asked).rejects.toThrow('The worker went away.'),
      expect(waiting).rejects.toThrow('The worker went away.'),
    ])
    await nextTurn()
    exchange.close(new Error('The worker went away.'))
    await ended
  })

  it('ends the stream where its header can’t be one of it', async () => {
    for (const about of [{ total: 4n }, { total: 2n ** 60n }, { version: '' }, { version: 'v'.repeat(201) }, { size: 6 }]) {
      const { exchange, idOf, refused } = files()
      void exchange.part(workspaceId, 'a', 0, 5).catch(() => undefined)
      await nextTurn()
      exchange.receive({
        case: 'fileResult',
        value: create(AgentFileResultSchema, {
          file: { runId, fileId: idOf('fileRequest') },
          size: 5,
          sha256: digest(new Uint8Array()),
          total: 100n,
          version: 'v1',
          ...about,
        }),
      })
      expect(refused, Object.keys(about)[0]).toEqual(['The worker sent an invalid file header.'])
    }
  })
})

describe('a folder the home lists', () => {
  const listing = (file: { runId: string; fileId: string }, value: object = {}) => ({
    case: 'fileListing' as const,
    value: create(AgentFileListingSchema, { file, ...value }),
  })

  it('comes back as its files and their sizes, or as not there', async () => {
    const { exchange, sent, idOf } = files()
    const listed = exchange.list(workspaceId, 'src')
    expect(sent[0]).toMatchObject({ case: 'fileList', value: { workspaceId, relativePath: 'src' } })
    exchange.listed(listing({ runId, fileId: idOf('fileList') }, { files: [{ path: 'a.ts', size: 3 }] }))
    await expect(listed).resolves.toEqual([{ path: 'a.ts', size: 3 }])
    const gone = exchange.list(workspaceId, 'gone')
    exchange.listed(listing({ runId, fileId: idOf('fileList') }, { unavailable: true }))
    await expect(gone).rejects.toThrow(`The folder isn’t there on the worker, or holds more than ${MAX_WORKER_LISTED_FILES} files.`)
  })

  it('is asked one at a time, at a plain path, and its answer is checked', async () => {
    const { exchange, idOf, refused } = files()
    void exchange.list(workspaceId, 'src')
    await expect(exchange.list(workspaceId, 'src')).rejects.toThrow('The worker can’t list this folder now.')
    await expect(files().exchange.list(workspaceId, '.git')).rejects.toThrow('The worker can’t list this folder now.')
    exchange.listed(listing({ runId, fileId: 'wfl_other' }))
    const file = { runId, fileId: idOf('fileList') }
    exchange.listed(listing(file, { unavailable: true, files: [{ path: 'a', size: 1 }] }))
    exchange.listed(
      listing(file, {
        files: [
          { path: 'a', size: 1 },
          { path: 'a', size: 2 },
        ],
      }),
    )
    exchange.listed(listing(file, { files: [{ path: '../a', size: 1 }] }))
    exchange.listed(listing(file, { files: Array.from({ length: MAX_WORKER_LISTED_FILES + 1 }, (_, at) => ({ path: `f${at}`, size: 1 })) }))
    expect(refused).toEqual([
      'The worker listed a folder the home didn’t ask for.',
      ...Array<string>(4).fill('The worker sent an invalid folder listing.'),
    ])
  })
})

describe('a file the home puts in the checkout', () => {
  it('goes beneath .althar in chunks, and settles as the worker says it was written', async () => {
    const { exchange, sent, idOf } = files()
    const bytes = new Uint8Array(3_000)
    const writing = exchange.write(workspaceId, '.althar/plan.md', bytes)
    expect(sent.map((one) => one.case)).toEqual(['filePut', 'filePutChunk', 'filePutChunk'])
    expect(sent[0]).toMatchObject({ value: { relativePath: '.althar/plan.md', size: 3_000, sha256: digest(bytes) } })
    exchange.written({ case: 'filePutResult', value: create(AgentFileResultSchema, { file: { runId, fileId: idOf('filePut') } }) })
    await writing
    const refused = exchange.write(workspaceId, '.althar/plan.md', bytes)
    exchange.written({
      case: 'filePutResult',
      value: create(AgentFileResultSchema, { file: { runId, fileId: idOf('filePut') }, unavailable: true }),
    })
    await expect(refused).rejects.toThrow('The worker couldn’t write the file in its checkout.')
  })

  it('goes one at a time, beneath .althar alone, no larger than a worker reads', async () => {
    const { exchange, refused } = files()
    void exchange.write(workspaceId, '.althar/a', new Uint8Array())
    await expect(exchange.write(workspaceId, '.althar/b', new Uint8Array())).rejects.toThrow('The worker can’t take this file now.')
    await expect(files().exchange.write(workspaceId, 'src/a', new Uint8Array())).rejects.toThrow('The worker can’t take this file now.')
    await expect(files().exchange.write(workspaceId, '.althar/a', new Uint8Array(MAX_WORKER_FILE_BYTES + 1))).rejects.toThrow(
      'The worker can’t take this file now.',
    )
    exchange.written({ case: 'filePutResult', value: create(AgentFileResultSchema, { file: { runId, fileId: 'wfl_other' } }) })
    expect(refused).toEqual(['The worker answered a file the home didn’t put.'])
  })
})

describe('refs the home brings into the checkout', () => {
  const refs = [{ name: 'refs/heads/main', commit: 'a'.repeat(40) }]
  const bundleOf = (chunks: ReadonlyArray<Uint8Array>, size = chunks.reduce((sum, one) => sum + one.byteLength, 0)): WorkerRefsBundle => ({
    size,
    sha256: new Uint8Array(32),
    contents: async function* () {
      yield* chunks
    },
  })
  const result = (fileId: string, value: object = {}) => ({
    case: 'refsResult' as const,
    value: create(AgentRefsResultSchema, { file: { runId, fileId }, ...value }),
  })

  it('go as a bundle in chunks, and settle as the worker says they are set', async () => {
    const { exchange, sent, idOf } = files()
    const bringing = exchange.bring(workspaceId, refs, bundleOf([new Uint8Array(3_000), new Uint8Array(10)]))
    await nextTurn()
    expect(sent.map((one) => one.case)).toEqual(['refsPut', 'refsChunk', 'refsChunk', 'refsChunk'])
    expect(sent[0]).toMatchObject({ value: { workspaceId, size: 3_010, refs } })
    exchange.brought(result(idOf('refsPut')))
    await bringing
  })

  it('stay off the worker in its words, where it says them plainly, or the home’s', async () => {
    const { exchange, idOf } = files()
    const plain = exchange.bring(workspaceId, refs, bundleOf([new Uint8Array(1)]))
    await nextTurn()
    exchange.brought(result(idOf('refsPut'), { unavailable: true, problem: 'The disk is full.' }))
    await expect(plain).rejects.toThrow('The disk is full.')
    const garbled = exchange.bring(workspaceId, refs, bundleOf([new Uint8Array(1)]))
    exchange.brought(result(idOf('refsPut'), { unavailable: true, problem: 'two\nlines' }))
    await expect(garbled).rejects.toThrow('The worker couldn’t set the refs in its checkout.')
  })

  it('fail where the bundle isn’t the size it said', async () => {
    await expect(files().exchange.bring(workspaceId, refs, bundleOf([new Uint8Array(4)], 2))).rejects.toThrow(
      'The refs’ bundle grew as it was sent.',
    )
    await expect(files().exchange.bring(workspaceId, refs, bundleOf([new Uint8Array(1)], 2))).rejects.toThrow(
      'The refs’ bundle ended early.',
    )
    const broken: WorkerRefsBundle = {
      size: 1,
      sha256: new Uint8Array(32),
      contents: async function* () {
        yield* []
        throw 'unreadable'
      },
    }
    await expect(files().exchange.bring(workspaceId, refs, broken)).rejects.toThrow('The worker couldn’t take the refs.')
  })

  it('are refused where they aren’t refs a worker may set, one bring at a time', async () => {
    const bundle = bundleOf([new Uint8Array(1)])
    const refusedWith = (given: Parameters<ReturnType<typeof files>['exchange']['bring']>) =>
      expect(files().exchange.bring(...given)).rejects.toThrow('The worker can’t take these refs now.')
    await refusedWith([workspaceId, [], bundle])
    await refusedWith([
      workspaceId,
      Array.from({ length: MAX_WORKER_REFS + 1 }, (_, at) => ({ name: `refs/heads/b${at}`, commit: 'a'.repeat(40) })),
      bundle,
    ])
    await refusedWith([workspaceId, [{ name: 'HEAD', commit: 'a'.repeat(40) }], bundle])
    await refusedWith([workspaceId, [...refs, ...refs], bundle])
    await refusedWith([workspaceId, refs, { ...bundle, size: 0 }])
    await refusedWith([workspaceId, refs, { ...bundle, size: 2 ** 32 }])
    await refusedWith([workspaceId, refs, { ...bundle, sha256: new Uint8Array(1) }])
    const { exchange, refused } = files()
    void exchange.bring(workspaceId, refs, bundle)
    await expect(exchange.bring(workspaceId, refs, bundle)).rejects.toThrow('The worker can’t take these refs now.')
    exchange.brought(result('wfl_other'))
    expect(refused).toEqual(['The worker answered refs the home didn’t bring.'])
  })

  it('stop being sent once the run’s stream closes, and the worker is waited for no longer than the bundle takes', async () => {
    vi.useFakeTimers()
    const { exchange, refused, sent } = files()
    let more: () => void = () => undefined
    const bundle: WorkerRefsBundle = {
      size: 4_096,
      sha256: new Uint8Array(32),
      contents: async function* () {
        yield new Uint8Array(2_048)
        await new Promise<void>((resolve) => (more = resolve))
        yield new Uint8Array(2_048)
      },
    }
    const bringing = exchange.bring(workspaceId, refs, bundle)
    await nextTurn()
    expect(sent.map((one) => one.case)).toEqual(['refsPut', 'refsChunk'])
    vi.advanceTimersByTime(61_000)
    expect(refused).toEqual(['The worker did not say whether it took the refs.'])
    exchange.close(new Error('The worker disconnected.'))
    more()
    await expect(bringing).rejects.toThrow('The worker disconnected.')
    expect(sent.map((one) => one.case)).toEqual(['refsPut', 'refsChunk'])
  })
})

describe('what is under way as the stream closes', () => {
  it('fails, each with why', async () => {
    const { exchange } = files()
    const reading = exchange.read(workspaceId, 'a')
    const listing = exchange.list(workspaceId, 'a')
    const writing = exchange.write(workspaceId, '.althar/a', new Uint8Array())
    exchange.close(new Error('The worker disconnected.'))
    for (const one of [reading, listing, writing]) await expect(one).rejects.toThrow('The worker disconnected.')
  })
})

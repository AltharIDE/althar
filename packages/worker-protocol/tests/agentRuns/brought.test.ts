import { createHash, randomBytes } from 'node:crypto'
import { existsSync } from 'node:fs'

import { create } from '@bufbuild/protobuf'
import { describe, expect, it } from 'vitest'

import {
  AgentFileChunkSchema,
  AgentFileListingSchema,
  AgentFileRefSchema,
  AgentFileResultSchema,
  AgentRunBytesSchema,
  AgentSnapshotIndexSchema,
  AgentSnapshotResultSchema,
  type AgentFileRef,
  type AgentSnapshotResult,
} from '../../src/gen/althar/worker/v1/control_pb.ts'
import {
  receiveBrought,
  type BringingBack,
  type ReceivingBrought,
  type WorkerBrought,
  type WorkerCheckoutAsked,
} from '../../src/agentRuns/agentBrought.ts'
import { readBytes, type WorkerBytes } from '../../src/agentRuns/agentReceived.ts'

type Frame = Parameters<ReceivingBrought['frame']>[0]

const RUN = 'run_1'
const digest = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest()
const EMPTY = digest(new Uint8Array())
const BASE_HEAD = 'a'.repeat(40)

const asked = (folderId = ''): WorkerCheckoutAsked => ({
  folderId,
  directory: folderId,
  baseTree: 'b'.repeat(40),
  baseHead: BASE_HEAD,
})

/** A workspace that takes what came, keeping a copy of each checkout's bytes, and says all of it landed where it was whole. */
const home = (checkouts: ReadonlyArray<WorkerCheckoutAsked>, options: { canvases?: boolean; refuses?: boolean } = {}) => {
  const took: Array<WorkerBrought> = []
  const patches: Array<string> = []
  const bringing: BringingBack = {
    asked: checkouts,
    ...(options.canvases === undefined ? {} : { canvases: options.canvases }),
    take: async (brought) => {
      took.push(brought)
      if (options.refuses === true) throw new Error('The workspace’s disk is full.')
      if (brought.kind !== 'whole') return brought.kind === 'older'
      for (const one of brought.checkouts) {
        patches.push(readBytes(one.patch).toString())
        one.release()
      }
      return true
    },
  }
  return { took, patches, receiving: receiveBrought(RUN, bringing) }
}

/** A workspace whose `take` is given, as is whether the worker's project still grants it the run. */
const receiveBroughtWith = (
  checkouts: ReadonlyArray<WorkerCheckoutAsked>,
  take: BringingBack['take'],
  permitted: () => boolean,
  canvases = false,
) => ({
  receiving: receiveBrought(RUN, { asked: checkouts, take, ...(canvases ? { canvases } : {}) }, permitted),
})

const snapshot = (fields: Partial<Omit<AgentSnapshotResult, '$typeName'>> = {}): Frame => ({
  case: 'snapshot',
  value: create(AgentSnapshotResultSchema, {
    runId: RUN,
    tree: 'c'.repeat(40),
    head: BASE_HEAD,
    sha256: EMPTY,
    commitsSha256: EMPTY,
    ...fields,
  }),
})

/** A checkout's snapshot and its patch and commits, as a worker sends them. */
const checkout = (patch: Uint8Array, commits = new Uint8Array(), folderId = ''): ReadonlyArray<Frame> => [
  snapshot({
    workspaceId: folderId,
    size: patch.byteLength,
    sha256: digest(patch),
    commitsSize: commits.byteLength,
    commitsSha256: digest(commits),
    ...(commits.byteLength === 0 ? {} : { head: 'd'.repeat(40) }),
  }),
  ...(patch.byteLength === 0 ? [] : [{ case: 'patch', value: create(AgentRunBytesSchema, { runId: RUN, data: patch }) } as const]),
  ...(commits.byteLength === 0 ? [] : [{ case: 'commits', value: create(AgentRunBytesSchema, { runId: RUN, data: commits }) } as const]),
]

const listing = (
  file: AgentFileRef | undefined,
  fields: { unavailable?: boolean; problem?: string; files?: Array<{ path: string; size: number }> },
): Frame => ({
  case: 'fileListing',
  value: create(AgentFileListingSchema, { ...(file === undefined ? {} : { file }), ...fields }),
})

const result = (file: AgentFileRef | undefined, fields: { unavailable?: boolean; size?: number; sha256?: Uint8Array }): Frame => ({
  case: 'fileResult',
  value: create(AgentFileResultSchema, { ...(file === undefined ? {} : { file }), ...fields }),
})

const chunk = (file: AgentFileRef | undefined, data: Uint8Array): Frame => ({
  case: 'fileChunk',
  value: create(AgentFileChunkSchema, { ...(file === undefined ? {} : { file }), data }),
})

/** A canvas as a worker sends it: its result, then its bytes. */
const canvas = (file: AgentFileRef | undefined, bytes: Uint8Array): ReadonlyArray<Frame> => [
  result(file, { size: bytes.byteLength, sha256: digest(bytes) }),
  ...(bytes.byteLength === 0 ? [] : [chunk(file, bytes)]),
]

const feed = async (receiving: ReceivingBrought, frames: ReadonlyArray<Frame>) => {
  for (const one of frames) {
    const answer = receiving.frame(one)
    expect(answer).not.toBe('invalid')
    await answer
  }
}

const whyOf = (took: ReadonlyArray<WorkerBrought>) => {
  const [only] = took
  expect(took).toHaveLength(1)
  expect(only?.kind).toBe('short')
  return only?.kind === 'short' ? only.why : ''
}

describe('what a worker brings back of a run the workspace reconciles', () => {
  it('asks for each checkout from its base, and takes each whole, with its commits', async () => {
    const { took, patches, receiving } = home([asked('ws_a'), asked('ws_b')])
    expect(receiving.canvases).toBeUndefined()
    expect(receiving.checkouts.map((one) => [one.workspaceId, one.baseHead])).toEqual([
      ['ws_a', BASE_HEAD],
      ['ws_b', BASE_HEAD],
    ])
    await feed(receiving, checkout(Buffer.from('first'), new Uint8Array(), 'ws_a'))
    await feed(receiving, checkout(Buffer.from('second'), Buffer.from('bundle'), 'ws_b'))
    expect(await receiving.end(true)).toBe(true)
    expect(took.map((one) => one.kind)).toEqual(['whole'])
    expect(patches).toEqual(['first', 'second'])
    const [whole] = took
    expect(whole?.kind === 'whole' ? whole.checkouts.map((one) => one.head) : []).toEqual([BASE_HEAD, 'd'.repeat(40)])
    expect(whole?.kind === 'whole' ? whole.canvases : 'none').toBeUndefined()
    // Taken once: what comes after is refused, and a second end says nothing landed.
    expect(receiving.frame(snapshot())).toBe('invalid')
    expect(await receiving.end(true)).toBe(false)
    expect(took).toHaveLength(1)
  })

  it('names what the workspace holds, and takes a head it holds with no commits and a patch against that head', async () => {
    const main = 'e'.repeat(40)
    const { took, patches, receiving } = home([{ ...asked('ws_a'), holds: [main, 'main', 'f'.repeat(64)] }, asked('ws_b')])
    // Of what it holds, the commits of the base's kind; the patch taken against the head's tree, for each.
    expect(receiving.checkouts.map((one) => [one.holds, one.patchFromHead])).toEqual([
      [[main], true],
      [[], true],
    ])
    const patch = Buffer.from('draft')
    await feed(receiving, [
      snapshot({ workspaceId: 'ws_a', head: main, size: patch.byteLength, sha256: digest(patch), patchFromHead: true }),
      { case: 'patch', value: create(AgentRunBytesSchema, { runId: RUN, data: patch }) },
    ])
    await feed(receiving, checkout(new Uint8Array(), new Uint8Array(), 'ws_b'))
    expect(await receiving.end(true)).toBe(true)
    expect(patches).toEqual(['draft', ''])
    const [whole] = took
    expect(
      whole?.kind === 'whole' ? whole.checkouts.map((one) => [one.head, readBytes(one.commits).byteLength, one.fromHead]) : [],
    ).toEqual([
      [main, 0, true],
      [BASE_HEAD, 0, undefined],
    ])
    // Where it named none, a new head comes with its commits, or not at all.
    expect(home([asked()]).receiving.frame(snapshot({ head: main }))).toBe('invalid')
  })

  it('waits for the workspace’s disk where it is slower than the worker', async () => {
    const { patches, receiving } = home([asked()])
    const patch = randomBytes(256 * 1024)
    const [first] = checkout(patch)
    expect(receiving.frame(first!)).toBeUndefined()
    const answer = receiving.frame({ case: 'patch', value: create(AgentRunBytesSchema, { runId: RUN, data: patch }) })
    expect(answer).toBeInstanceOf(Promise)
    await answer
    expect(await receiving.end(true)).toBe(true)
    expect(patches[0]?.length).toBe(patch.toString().length)
  })

  it('takes the canvases above a repository set’s repositories, by their paths, and none where there is no folder', async () => {
    const canvases = home([asked('ws_a')], { canvases: true })
    const file = canvases.receiving.canvases
    expect(file?.runId).toBe(RUN)
    const drawn = Buffer.from('<svg/>')
    await feed(canvases.receiving, [
      ...checkout(Buffer.from('change'), new Uint8Array(), 'ws_a'),
      listing(file, {
        files: [
          { path: 'flow/index.html', size: drawn.byteLength },
          { path: 'flow/empty.txt', size: 0 },
        ],
      }),
      ...canvas(file, drawn),
      ...canvas(file, new Uint8Array()),
    ])
    expect(await canvases.receiving.end(true)).toBe(true)
    const [whole] = canvases.took
    expect(whole?.kind === 'whole' ? [...(whole.canvases ?? new Map()).keys()] : []).toEqual(['flow/index.html', 'flow/empty.txt'])
    expect(whole?.kind === 'whole' ? readBytes(whole.canvases?.get('flow/index.html') ?? new Uint8Array()).toString() : '').toBe('<svg/>')

    const none = home([asked('ws_a')], { canvases: true })
    await feed(none.receiving, [
      ...checkout(Buffer.from('change'), new Uint8Array(), 'ws_a'),
      listing(none.receiving.canvases, { unavailable: true }),
    ])
    expect(await none.receiving.end(true)).toBe(true)
    const [kept] = none.took
    expect(kept?.kind).toBe('whole')
    expect(kept !== undefined && 'canvases' in kept).toBe(false)
  })

  it('says why where the worker couldn’t send some of it, and keeps the run there', async () => {
    const unread = home([asked(), asked('ws_b')])
    await feed(unread.receiving, [
      snapshot({ unavailable: true }),
      snapshot({ unavailable: true, workspaceId: 'ws_b', problem: 'The checkout is gone.' }),
    ])
    expect(await unread.receiving.end(true)).toBe(false)
    expect(whyOf(unread.took)).toBe('The worker couldn’t read the task’s checkout there. The checkout is gone.')

    const unlisted = home([], { canvases: true })
    await feed(unlisted.receiving, [listing(unlisted.receiving.canvases, { unavailable: true, problem: 'Too many files.' })])
    expect(await unlisted.receiving.end(true)).toBe(false)
    expect(whyOf(unlisted.took)).toBe('Too many files.')

    // Its words are shown only where they read as words.
    const garbled = home([], { canvases: true })
    await feed(garbled.receiving, [listing(garbled.receiving.canvases, { unavailable: true, problem: 'bad\u0007' })])
    expect(await garbled.receiving.end(true)).toBe(false)
    expect(whyOf(garbled.took)).toBe('The worker couldn’t list the task’s canvases there.')

    const unsent = home([], { canvases: true })
    const file = unsent.receiving.canvases
    const drawn = Buffer.from('drawn')
    await feed(unsent.receiving, [
      listing(file, {
        files: [
          { path: 'a.svg', size: 1 },
          { path: 'b.svg', size: drawn.byteLength },
        ],
      }),
      result(file, { unavailable: true }),
      result(file, { size: drawn.byteLength, sha256: digest(Buffer.from('other')) }),
      chunk(file, drawn),
    ])
    expect(await unsent.receiving.end(true)).toBe(false)
    expect(whyOf(unsent.took)).toBe('The worker couldn’t send the canvas a.svg. The canvas b.svg arrived damaged.')
  })

  it('receives each canvas into a file of its own, waiting on the home’s disk, and lets it go once taken', async () => {
    const big = randomBytes(4 * 1024 * 1024)
    let kept: WorkerBytes | undefined
    const { receiving } = receiveBroughtWith(
      [],
      async (brought) => {
        if (brought.kind !== 'whole') return false
        kept = brought.canvases?.get('flow/big.png')
        // In a file, not in memory, until it is let go.
        expect(kept instanceof Uint8Array).toBe(false)
        expect(readBytes(kept ?? new Uint8Array()).equals(big)).toBe(true)
        brought.release?.()
        return true
      },
      () => true,
      true,
    )
    const ref = receiving.canvases
    await feed(receiving, [listing(ref, { files: [{ path: 'flow/big.png', size: big.byteLength }] })])
    expect(receiving.frame(result(ref, { size: big.byteLength, sha256: digest(big) }))).toBeUndefined()
    // More than the disk takes at once: the worker waits for it.
    const waits = receiving.frame(chunk(ref, big))
    expect(waits).toBeInstanceOf(Promise)
    await waits
    expect(await receiving.end(true)).toBe(true)
    expect(kept !== undefined && !(kept instanceof Uint8Array) && existsSync(kept.file)).toBe(false)
  })

  it('keeps the run where changes arrived damaged, the workspace had no room, or some never came', async () => {
    const damaged = home([asked()])
    const patch = Buffer.from('change')
    await feed(damaged.receiving, [
      snapshot({ size: patch.byteLength, sha256: digest(Buffer.from('other')) }),
      { case: 'patch', value: create(AgentRunBytesSchema, { runId: RUN, data: patch }) },
    ])
    expect(await damaged.receiving.end(true)).toBe(false)
    expect(whyOf(damaged.took)).toBe('The changes the worker sent arrived damaged.')

    // More than any disk holds: its bytes are let go as they come, and it stays on the worker.
    const roomless = home([asked()])
    const huge = 2 ** 50
    await feed(roomless.receiving, [
      snapshot({ size: huge, sha256: EMPTY }),
      { case: 'patch', value: create(AgentRunBytesSchema, { runId: RUN, data: patch }) },
    ])
    expect(roomless.receiving.frame({ case: 'patch', value: create(AgentRunBytesSchema, { runId: RUN, data: new Uint8Array(1) }) })).toBe(
      undefined,
    )
    expect(await roomless.receiving.end(true)).toBe(false)
    expect(whyOf(roomless.took)).toMatch(/^The workspace had no room for the changes the worker sent\. .*didn’t send all/u)

    const cut = home([asked(), asked('ws_b')], { canvases: true })
    await feed(cut.receiving, [snapshot({ size: 10, sha256: EMPTY })])
    expect(await cut.receiving.end(true)).toBe(false)
    expect(whyOf(cut.took)).toBe('The worker didn’t send all of the task’s last changes there.')

    const unlisted = home([], { canvases: true })
    await feed(unlisted.receiving, [
      listing(unlisted.receiving.canvases, { files: [{ path: 'a.svg', size: 4 }] }),
      result(unlisted.receiving.canvases, { size: 4, sha256: EMPTY }),
    ])
    expect(await unlisted.receiving.end(true)).toBe(false)
    expect(whyOf(unlisted.took)).toBe('The worker didn’t send all of the task’s last changes there.')
  })

  it('takes nothing sent at all as short, as its worker said it sends what it is asked, and a stream that ended first too', async () => {
    const silent = home([asked()], { canvases: true })
    expect(await silent.receiving.end(true)).toBe(false)
    expect(whyOf(silent.took)).toBe('The worker didn’t send all of the task’s last changes there.')

    const dropped = home([asked()])
    await feed(dropped.receiving, checkout(Buffer.from('change')))
    expect(await dropped.receiving.end(false)).toBe(false)
    expect(whyOf(dropped.took)).toBe('The worker’s connection ended before the task’s last changes there came back.')
  })

  it('lands nothing once its project no longer grants the worker the run, and asks before each write where it still does', async () => {
    const withdrawn = home([asked()], { canvases: true })
    await feed(withdrawn.receiving, checkout(Buffer.from('change')))
    expect(withdrawn.receiving.withdraw()).toBeUndefined()
    // What comes after is dropped, not refused (the pool withdraws each): the worker can still say how its run ended.
    expect(withdrawn.receiving.withdraw()).toBeUndefined()
    expect(await withdrawn.receiving.end(true)).toBe(false)
    expect(withdrawn.took).toEqual([{ kind: 'withdrawn' }])

    let granted = true
    const asking: Array<boolean> = []
    const { receiving } = receiveBroughtWith(
      [asked()],
      (_brought, permitted) => {
        asking.push(permitted?.() ?? true)
        granted = false
        asking.push(permitted?.() ?? true)
        return Promise.resolve(false)
      },
      () => granted,
    )
    await feed(receiving, checkout(Buffer.from('change')))
    await receiving.end(true)
    expect(asking).toEqual([true, false])
  })

  it('says nothing landed where the workspace couldn’t take it', async () => {
    for (const frames of [[], checkout(Buffer.from('change'))]) {
      const failing = home([asked()], { refuses: true })
      await feed(failing.receiving, frames)
      expect(await failing.receiving.end(true)).toBe(false)
    }
    const short = home([asked()], { refuses: true })
    expect(await short.receiving.end(false)).toBe(false)
  })

  it('refuses what it wasn’t asked for', async () => {
    const { receiving } = home([asked('ws_a')], { canvases: true })
    const file = receiving.canvases
    const other = create(AgentFileRefSchema, { runId: RUN, fileId: 'wfl_other' })
    const bytes = (data: Uint8Array, runId = RUN) => create(AgentRunBytesSchema, { runId, data })
    // Before any checkout: no bytes, no canvases, and only the checkout asked for.
    expect(receiving.frame({ case: 'patch', value: bytes(new Uint8Array(1)) })).toBe('invalid')
    expect(receiving.frame(listing(file, {}))).toBe('invalid')
    expect(receiving.frame(snapshot({ runId: 'run_other' }))).toBe('invalid')
    expect(receiving.frame({ case: 'indexPatch', value: bytes(new Uint8Array(1)) })).toBe('invalid')
    expect(receiving.frame(snapshot({ workspaceId: 'ws_other' }))).toBe('invalid')
    for (const wrong of [
      { tree: 'tree' },
      { head: 'head' },
      { sha256: new Uint8Array(3) },
      { commitsSha256: new Uint8Array(3) },
      { commitsSize: 4 },
      { index: create(AgentSnapshotIndexSchema, { tree: 'c'.repeat(40), sha256: EMPTY }) },
    ])
      // The workspace ends the stream on any of them, so each is asked of a receiver of its own.
      expect(home([asked('ws_a')]).receiving.frame(snapshot({ workspaceId: 'ws_a', ...wrong }))).toBe('invalid')
    // One checkout at a time, each no longer than it said.
    expect(receiving.frame(snapshot({ workspaceId: 'ws_a', size: 2, sha256: EMPTY }))).toBeUndefined()
    expect(receiving.frame(listing(file, {}))).toBe('invalid')
    expect(receiving.frame({ case: 'patch', value: bytes(new Uint8Array(3)) })).toBe('invalid')
    expect(receiving.frame({ case: 'patch', value: bytes(new Uint8Array(2)) })).toBeUndefined()
    // Then the canvases: their own reference, listed once, each as listed and no longer than it said.
    expect(receiving.frame(listing(other, {}))).toBe('invalid')
    expect(receiving.frame(listing(undefined, {}))).toBe('invalid')
    expect(receiving.frame(result(file, { size: 1, sha256: EMPTY }))).toBe('invalid')
    for (const files of [
      Array.from({ length: 513 }, (_, at) => ({ path: `${at}.svg`, size: 1 })),
      [
        { path: 'a.svg', size: 1 },
        { path: 'a.svg', size: 1 },
      ],
      [{ path: '../a.svg', size: 1 }],
      [{ path: 'a.svg', size: 17 * 1024 * 1024 }],
    ])
      expect(receiving.frame(listing(file, { files }))).toBe('invalid')
    expect(receiving.frame(listing(file, { files: [{ path: 'a.svg', size: 2 }] }))).toBeUndefined()
    expect(receiving.frame(listing(file, { files: [] }))).toBe('invalid')
    expect(receiving.frame(chunk(file, new Uint8Array(1)))).toBe('invalid')
    expect(receiving.frame(result(file, { size: 17 * 1024 * 1024, sha256: EMPTY }))).toBe('invalid')
    expect(receiving.frame(result(file, { size: 2, sha256: new Uint8Array(3) }))).toBe('invalid')
    expect(receiving.frame(result(file, { size: 2, sha256: EMPTY }))).toBeUndefined()
    expect(receiving.frame(result(file, { size: 2, sha256: EMPTY }))).toBe('invalid')
    expect(receiving.frame(chunk(file, new Uint8Array(3)))).toBe('invalid')
    expect(receiving.frame(chunk(file, new Uint8Array(2)))).toBeUndefined()
    expect(receiving.frame(result(file, { size: 1, sha256: EMPTY }))).toBe('invalid')
    expect(await receiving.end(true)).toBe(false)
  })
})

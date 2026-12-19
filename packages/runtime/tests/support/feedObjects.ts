import { randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort, type FeedObject, type FeedPositions, type WatchEvent } from '@althar/contracts'
import { scenarios } from '@althar/provider-adapters/testing'
import { until } from '@althar/testing/effect'
import { Context, Deferred, Duration, Effect, Exit, Layer, Stream } from 'effect'
import { RpcClient, type RpcClientError } from 'effect/rpc'

import { connection, services } from '../../src/api/api'
import { Secrets } from '../../src/connections/secrets'
import { Background } from '../../src/kit/background/background'
import { Queries } from '../../src/read/queries/queries'
import { cardObject, projectObject } from '../../src/read/queries/objects'
import { Folders } from '../../src/workspace/projects/folders'
import { fakeAgents, fakeConnectors, ROOMY, settle } from './support'

/*
 * An object equals its read (docs/plans/sync.md, 1.6): what the feed sends of a card, an item or a project is what a
 * read of the same gives, made into an object the same way. A feed test hears the watch's objects (`heardObjects`),
 * lets what it started settle and the watch hear all of it, then asks `unlikeReads` once of the newest of each: none,
 * as every change that moved one after sent it again. What the read is made into is worked out from the reads and the
 * workspace alone, never from the object it is compared with, so an object that says what is no longer so is told apart.
 */

type Client = RpcClient.FromGroup<typeof Api, RpcClientError.RpcClientError>

/** What a card says that no read gives a client: when the workspace's clock moves it, and the computer the workspace is on. */
export interface Workspace {
  readonly turnsAt: (taskId: string) => Effect.Effect<number | null>
  /** `hostDeviceId`, as `GetConnectionInfo` says it. */
  readonly deviceId: string
  /** The threads the watch follows, where an item it says is gone is looked for. */
  readonly threads: ReadonlyArray<string>
}

/** The objects a watch's changes carried, in the order they came. */
export const heardObjects = (heard: ReadonlyArray<WatchEvent | { readonly _tag: 'Unknown' }>): ReadonlyArray<FeedObject> =>
  heard.flatMap((event) => (event._tag === 'Changed' && event.objects !== undefined ? event.objects : []))

/** The newest of each object, by kind and id, as a client keeps them: of two, the one made later. */
export const newestObjects = (objects: ReadonlyArray<FeedObject>) => {
  const kept = new Map<string, FeedObject>()
  for (const object of objects) {
    const key = `${object.kind === 'gone' ? object.of : object.kind}:${object.id}`
    const before = kept.get(key)
    if (before === undefined || before.at <= object.at) kept.set(key, object)
  }
  return [...kept.values()]
}

/** An item as a read gives it now, in the first of the threads that has it: gone where none does. */
const itemRead = (client: Client, threads: ReadonlyArray<string>, id: string, at: number) =>
  Effect.gen(function* () {
    for (const threadId of threads) {
      const item = yield* client.GetThreadItem({ threadId, itemId: id }).pipe(Effect.option)
      if (item._tag === 'Some' && item.value !== null) return { kind: 'item', id, threadId, at, item: item.value } satisfies FeedObject
    }
    return { kind: 'gone', of: 'item', id, at } satisfies FeedObject
  })

/** A card as its board reads it now, in whichever project shows it, made as the workspace makes it: gone where none does. */
const cardRead = (client: Client, workspace: Workspace, id: string, at: number) =>
  Effect.gen(function* () {
    for (const { id: projectId } of (yield* client.ListProjects()).projects) {
      const own = id === projectId
      const board = yield* client.GetBoard({ projectId })
      const task = own ? undefined : board.tasks.find((one) => one.taskId === id)
      const calls = board.calls.filter((call) => call.taskId === (own ? null : id))
      if (own || task !== undefined || calls.length > 0)
        return cardObject({
          id,
          projectId,
          at,
          task,
          calls,
          turnsAt: own ? null : yield* workspace.turnsAt(id),
          deviceId: workspace.deviceId,
          own,
          ...(own && board.drafts !== undefined ? { drafts: board.drafts } : {}),
        })
    }
    return { kind: 'gone', of: 'card', id, at } satisfies FeedObject
  })

/** A project as the projects list it now, with its board's count: gone where it isn't listed. */
const projectRead = (client: Client, id: string, at: number) =>
  Effect.gen(function* () {
    const listed = (yield* client.ListProjects()).projects.find((one) => one.id === id)
    const board = listed === undefined ? undefined : yield* client.GetBoard({ projectId: id })
    return projectObject(
      id,
      at,
      listed === undefined || board === undefined ? undefined : { project: listed, settledTotal: board.settledTotal },
    )
  })

/** As JSON with its keys in order, so two alike are the same text however each was put together. */
const canonical = (value: unknown): string =>
  JSON.stringify(value, (_, one: unknown) =>
    one !== null && typeof one === 'object' && !Array.isArray(one)
      ? Object.fromEntries(Object.entries(one).sort(([a], [b]) => a.localeCompare(b)))
      : one,
  )

/**
 * The newest of each object heard that a read now gives otherwise, each with what the read gave: none, where every one
 * equals its read. Asked once, after what moved them settled and the watch heard all of it.
 */
export const unlikeReads = (client: Client, workspace: Workspace, heard: ReadonlyArray<FeedObject>) =>
  Effect.gen(function* () {
    const unlike: Array<{ readonly sent: FeedObject; readonly read: FeedObject }> = []
    for (const sent of newestObjects(heard)) {
      const kind = sent.kind === 'gone' ? sent.of : sent.kind
      const read =
        kind === 'item'
          ? yield* itemRead(client, workspace.threads, sent.id, sent.at)
          : kind === 'card'
            ? yield* cardRead(client, workspace, sent.id, sent.at)
            : yield* projectRead(client, sent.id, sent.at)
      if (canonical(read) !== canonical(sent)) unlike.push({ sent, read })
    }
    return unlike
  })

/** A command's id, as a client makes one. */
export const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

/** The runtime serving the API on one end of a channel, and a window's client on the other; built with `more` where given. */
export const connecting = (more: Layer.Layer<never> = Layer.empty) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    const context = yield* Layer.build(
      services({
        database: ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents(),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
        agentsRoot: mkdtempSync(join(tmpdir(), 'althar-agents-')),
        busy: { machine: ROOMY },
        checksAppear: Duration.zero,
      }).pipe(Layer.provide(more)),
    )
    yield* Effect.forkScoped(
      Layer.launch(
        connection(
          emitterPort(channel.port1, (data) => data),
          { kind: 'window' },
        ),
      ).pipe(Effect.provideContext(context)),
    )
    const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
    const client = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
    const grant = (path: string) => Context.get(context, Folders).allow(path)
    // What the runtime started let finish, by its own registry; and when its clock moves a card, which no read says.
    const settled = settle().pipe(Effect.provideService(Background, Context.get(context, Background)))
    const info = yield* client.GetConnectionInfo({})
    const workspace = (threads: ReadonlyArray<string>) => ({
      turnsAt: (taskId: string) => Context.get(context, Queries).turnsAt(taskId),
      deviceId: info.hostDeviceId,
      threads,
    })
    return { client, grant, settled, workspace }
  })

export const connected = connecting()

/** What a watch gives: its events, and one a newer workspace sends that this client doesn't know. */
export type Heard = WatchEvent | { readonly _tag: 'Unknown' }

/**
 * Every event a watch from `from` gives, from now until the scope closes, as it gives them; and `upTo`, once it has
 * heard each log as far as later positions say it stands.
 */
export const hearing = <E>(stream: Stream.Stream<Heard, E>, from?: FeedPositions) =>
  Effect.gen(function* () {
    const heard: Array<Heard> = []
    const waiting = new Set<() => void>()
    yield* Effect.forkScoped(
      Stream.runForEach(stream, (event) =>
        Effect.sync(() => {
          heard.push(event)
          for (const wake of waiting) wake()
        }),
      ),
    )
    const upTo = (positions: FeedPositions) =>
      Effect.suspend(() => {
        const begun = (log: string) => from?.logs.find((one) => one.log === log)?.sequence ?? 0
        const reached = () =>
          positions.logs.every(
            ({ log, sequence }) =>
              sequence <= begun(log) || heard.some((event) => event._tag === 'Changed' && event.log === log && event.sequence >= sequence),
          )
        if (reached()) return Effect.void
        const done = Deferred.makeUnsafe<void>()
        const wake = () => {
          if (!reached()) return
          waiting.delete(wake)
          Deferred.doneUnsafe(done, Exit.void)
        }
        waiting.add(wake)
        return Deferred.await(done)
      })
    return { heard, upTo }
  })

/** A task's lead started, and asked to say Hello: once it has, the command that asked it. */
export const said = (client: Effect.Success<typeof connected>['client'], threadId: string) =>
  Effect.gen(function* () {
    yield* client.StartSession({ commandId: commandId(), threadId, agentId: 'codex' })
    const idle = (thread: { readonly session: { readonly turnRunning: boolean } | null }) =>
      thread.session !== null && !thread.session.turnRunning
    yield* until(client.GetThread({ threadId }), (thread) => idle(thread) && thread.items.length > 0, 'the lead to start')
    const sending = commandId()
    yield* client.Send({ commandId: sending, threadId, body: scenarios.hello, disposition: 'after_current' })
    yield* until(
      client.GetThread({ threadId }),
      (thread) => idle(thread) && thread.items.some((item) => item.kind === 'agent_message' && item.content.text === 'Hello'),
      'the lead to say Hello',
    )
    return sending
  })

/** The changes a watch heard, in order. */
export const changed = (heard: ReadonlyArray<Heard>) => heard.flatMap((event) => (event._tag === 'Changed' ? [event] : []))

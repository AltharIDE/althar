import { generateKeyPairSync, randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort, type FeedObject, type WatchEvent } from '@althar/contracts'
import { scenarios } from '@althar/provider-adapters/testing'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Context, Duration, Effect, Layer, Stream } from 'effect'
import { RpcClient } from 'effect/rpc'

import { connection, services } from '../../src/api/api'
import { Secrets } from '../../src/connections/secrets'
import { Folders } from '../../src/workspace/projects/folders'
import { heardObjects, unlikeReads } from '../support/feedObjects'
import { fakeAgents, fakeConnectors, repository, ROOMY } from '../support/support'

/*
 * Objects on the feed (docs/plans/sync.md, Phase 1): a watch that asks for objects is sent, with each change, what it
 * moved of them, each equal to what a read gives at the same place (1.6); the client that sent a command hears it named
 * on what it caused (1.1, 1.5); and what was written and logged nowhere is logged now, each by a kind of its own.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

/** The runtime serving the API on one end of a channel, and a window's client on the other. */
const connected = Effect.gen(function* () {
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
    }),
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
  return { client, grant }
})

/** What a watch gives: its events, and one a newer home sends that this client doesn't know. */
type Heard = WatchEvent | { readonly _tag: 'Unknown' }

/** Every event a stream gives, from now until the scope closes, as it gives them. */
const hearing = <E>(stream: Stream.Stream<Heard, E>) =>
  Effect.gen(function* () {
    const heard: Array<Heard> = []
    yield* Effect.forkScoped(Stream.runForEach(stream, (event) => Effect.sync(() => void heard.push(event))))
    return heard
  })

/** A task's lead started, and asked to say Hello: once it has, the command that asked it. */
const said = (client: Effect.Success<typeof connected>['client'], threadId: string) =>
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

const changed = (heard: ReadonlyArray<Heard>) => heard.flatMap((event) => (event._tag === 'Changed' ? [event] : []))

describe('objects on the feed', () => {
  it.live('sends what each change moved, each as a read at the same place gives it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Objects' })
        // From before the task, following its thread: everything it moved comes, with what it moved.
        const heard = yield* hearing(
          client.WatchFrom({ positions, objects: { kinds: ['card', 'item', 'project'], threads: [task.threadId] } }),
        )
        const info = yield* client.GetConnectionInfo({})
        assert.deepStrictEqual(info.projections, { card: 1, item: 1, project: 1 })
        yield* said(client, task.threadId)
        const kinds = (objects: ReadonlyArray<FeedObject>) => new Set(objects.map((one) => (one.kind === 'gone' ? one.of : one.kind)))
        yield* until(
          Effect.sync(() => kinds(heardObjects(heard))),
          (seen) => seen.has('card') && seen.has('item') && seen.has('project'),
          'a card, an item and a project',
        )
        // Once nothing moves them, the newest of each is what a read gives: every change that moved one after sent it again.
        const unlike = yield* until(
          Effect.suspend(() => unlikeReads(client, heardObjects(heard))),
          (found) => found.length === 0,
          'objects like their reads',
        )
        assert.lengthOf(unlike, 0)
        const card = heardObjects(heard).findLast((one) => one.kind === 'card' && one.id === task.id)
        assert.strictEqual(card?.kind === 'card' ? card.task?.title : undefined, 'Objects')
        // Each goes once a batch, with the last change that moved it; a change carries only what it moved.
        for (const event of changed(heard)) {
          const ids = (event.objects ?? []).map((one) => `${one.kind === 'gone' ? one.of : one.kind}:${one.id}`)
          assert.strictEqual(new Set(ids).size, ids.length)
          for (const object of event.objects ?? []) assert.isAtLeast(object.at, event.cursor)
          if (event.aggregateType === 'setting') assert.isUndefined(event.objects)
        }
      }),
    ),
  )

  it.live('sends none to a watch that asks for none', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        const heard = yield* hearing(client.WatchFrom({ positions }))
        yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Plain' })
        yield* until(
          Effect.sync(() => changed(heard)),
          (seen) => seen.some((event) => event.aggregateType === 'card'),
          'the task’s card',
        )
        assert.isTrue(changed(heard).every((event) => event.objects === undefined))
      }),
    ),
  )

  it.live('names the command that caused a change, and the card it moved, to the client that sent it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        const heard = yield* hearing(client.WatchFrom({ positions }))
        const making = commandId()
        const task = yield* client.CreateTask({ commandId: making, projectId: project.id, title: 'Caused' })
        const sending = yield* said(client, task.threadId)
        yield* until(
          Effect.sync(() => changed(heard)),
          (seen) => seen.some((event) => event.aggregateType === 'card' && event.aggregateId === task.id),
          'the task’s card',
        )
        const ofTask = changed(heard).filter((event) => event.aggregateType === 'task' && event.aggregateId === task.id)
        // Made by CreateTask; moved after by the start the next press asked for.
        assert.strictEqual(ofTask[0]?.command, making)
        // The watcher's card names the press that moved it, so a client holding that press lets go on the card.
        const card = changed(heard).find((event) => event.aggregateType === 'card' && event.aggregateId === task.id)
        assert.isTrue(card?.command === making || card?.command === undefined)
        assert.isTrue(
          changed(heard).some((event) => event.aggregateType === 'card' && event.aggregateId === task.id && event.command !== undefined),
        )
        // What the person sent names their press; what the agent says back is its own, and names none.
        const { items } = yield* client.GetThread({ threadId: task.threadId })
        const asked = items.find((item) => item.kind === 'user_message' && item.content.text === scenarios.hello)
        const answered = items.find((item) => item.kind === 'agent_message' && item.content.text === 'Hello')
        yield* until(
          Effect.sync(() => changed(heard)),
          (seen) => seen.some((event) => event.aggregateId === answered?.id),
          'the lead’s answer',
        )
        const of = (id: string | undefined) => changed(heard).filter((event) => event.aggregateId === id)
        assert.isTrue(of(asked?.id).length > 0 && of(asked?.id).every((event) => event.command === sending), JSON.stringify(of(asked?.id)))
        assert.isTrue(
          of(answered?.id).every((event) => event.command === undefined),
          JSON.stringify(of(answered?.id)),
        )
      }),
    ),
  )

  it.live('logs what was written and logged nowhere, each by its kind, on the home’s log or its project’s', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        const heard = yield* hearing(client.WatchFrom({ positions }))
        const coAuthor = commandId()
        yield* client.SetCoAuthor({ commandId: coAuthor, on: false })
        yield* client.SetFolderWait({ commandId: commandId(), wait: 'week' })
        yield* client.SetModelBlocked({ commandId: commandId(), agentId: 'claude', model: 'large', blocked: true })
        yield* client.TunePreset({ commandId: commandId(), id: 'builtin:change', tuning: { brief: 'Keep it short.' } })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Kept' })
        yield* client.SavePreset({ commandId: commandId(), name: 'Mine', taskId: task.id, projectOnly: true })
        const publicKey = generateKeyPairSync('ed25519').publicKey.export({ format: 'jwk' }).x ?? ''
        const device = yield* client.RegisterClientDevice({ commandId: commandId(), name: 'Phone', publicKey, role: 'paired_device' })
        yield* client.RevokeClientDevice({ commandId: commandId(), deviceId: device.deviceId })
        const of = (kind: string) => changed(heard).filter((event) => event.aggregateType === kind)
        yield* until(
          Effect.sync(() => of('client_device')),
          (seen) => seen.length === 2,
          'the device paired and revoked',
        )
        const home = positions.homeId
        assert.deepStrictEqual(
          of('setting').map((event) => [event.aggregateId, event.log]),
          [
            ['settings:coAuthor', home],
            ['settings:folderWait', home],
          ],
        )
        assert.strictEqual(of('setting')[0]?.command, coAuthor)
        assert.deepStrictEqual(
          of('model_preference').map((event) => [event.aggregateId, event.log]),
          [['claude', home]],
        )
        assert.deepStrictEqual(
          of('preset').map((event) => event.log),
          [home, project.id],
        )
        assert.deepStrictEqual(
          of('client_device').map((event) => [event.aggregateId, event.log]),
          [
            [device.deviceId, home],
            [device.deviceId, home],
          ],
        )
      }),
    ),
  )
})

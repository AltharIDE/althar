import { MessageChannel } from 'node:worker_threads'

import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Schema, Stream } from 'effect'
import { Rpc, RpcClient, RpcGroup, RpcServer } from 'effect/rpc'

import {
  Api,
  API_CALLS,
  API_VERSION,
  API_VERSION_MISMATCH,
  ApiError,
  ConnectionInfo,
  WORKSPACE_LACKS,
  workspaceHas,
  workspaceLacks,
  workspaceTooOldFor,
  workspaceVersionRefusal,
  workspaceVersionWords,
  isKnownEvent,
  WatchEvent,
} from '../../src/index'
import { clientProtocol, emitterPort, refusingCalls, serverProtocol } from '../../src/protocol/transport'

/*
 * A client and a workspace of different releases (docs/decisions/foundations.md,
 * "Clients of another version"). Of the same major version they work
 * together, whichever is the newer: a newer client makes no call its home
 * doesn't say it has, and an older one reads what a newer workspace adds. Of
 * another, each says which to update.
 */

const workspaceId = `home_${'1'.repeat(32)}`
const identity = { workspaceId, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'socket' } as const
const info = {
  identity,
  hostDeviceId: `dev_${'4'.repeat(32)}`,
  apiVersion: API_VERSION,
  appVersion: 'test',
  positions: { workspaceId, logs: [{ log: workspaceId, sequence: 0, checkpoint: null }] },
}

/** Serves `group` over a port, and makes a client of this release's whole API on the other end. */
const serving = <R extends Rpc.Any>(group: RpcGroup.RpcGroup<R>, handlers: Layer.Layer<Rpc.ToHandler<R>>) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    yield* Effect.forkScoped(
      Layer.launch(
        RpcServer.layer(group).pipe(Layer.provide(handlers), Layer.provide(serverProtocol(emitterPort(channel.port1, (data) => data)))),
      ),
    )
    const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
    return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
  })

describe('what a workspace has', () => {
  it('is every call of the API, by name', () => {
    assert.deepStrictEqual(new Set(API_CALLS), new Set(Api.requests.keys()))
    assert.include(API_CALLS, 'GetConnectionInfo')
  })

  it('is what a workspace said, or every call where it said nothing, as workspaces before it did', () => {
    assert.isFalse(workspaceHas({ has: ['GetConnectionInfo'] }, 'GetMissedReports'))
    assert.isTrue(workspaceHas({ has: ['GetConnectionInfo'] }, 'GetConnectionInfo'))
    assert.isTrue(workspaceHas({}, 'GetMissedReports'))
  })

  it('is too old for a call it lacks only where this connection could make it there', () => {
    const older = { identity, has: ['GetConnectionInfo'] }
    // A socket may make GetMachine on a newer workspace: updating this one would give it.
    assert.isTrue(workspaceTooOldFor(older, 'GetMachine'))
    // It may make Merge on none, so the workspace's age isn't why it can't here.
    assert.isFalse(workspaceTooOldFor(older, 'Merge'))
    assert.isTrue(workspaceTooOldFor({ ...older, identity: { ...identity, role: 'paired_device' } }, 'Merge'))
    assert.isFalse(workspaceTooOldFor({ identity }, 'GetMachine'))
  })

  it('is too old for a call a socket may make that the workspace doesn’t list for it, whether or not it says what it has', () => {
    // A workspace from before SetProjectRules came to a socket: it has the call, yet doesn't list it in what this socket may make.
    const before = { identity, calls: ['GetConnectionInfo', 'GetMachine'] }
    assert.isTrue(workspaceTooOldFor(before, 'SetProjectRules'))
    assert.isTrue(workspaceTooOldFor({ ...before, has: ['GetConnectionInfo', 'GetMachine', 'SetProjectRules'] }, 'SetProjectRules'))
    // Listed, it can make it; one a socket can make on none, and one only the person's own clients may, aren't for its age.
    assert.isFalse(workspaceTooOldFor(before, 'GetMachine'))
    assert.isFalse(workspaceTooOldFor(before, 'Merge'))
    assert.isFalse(workspaceTooOldFor(before, 'AddWorker'))
  })
})

describe('a newer client on an older workspace', () => {
  it.live('refuses a call its home doesn’t have before it goes, in words, and makes the ones it has', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // An older workspace: it has what says what it has, and the workspace's status, and none of what came after.
        const Older = RpcGroup.make(
          Rpc.make('GetConnectionInfo', { payload: {}, success: ConnectionInfo, error: ApiError }),
          Rpc.make('Status', { payload: { recheck: Schema.optional(Schema.Boolean) }, success: Api.requests.get('Status')!.successSchema }),
        )
        const made = yield* serving(
          Older,
          Older.toLayer({
            GetConnectionInfo: () => Effect.succeed({ ...info, has: ['GetConnectionInfo', 'Status'] }),
            Status: () => Effect.succeed({ apiVersion: API_VERSION, appVersion: 'older', agents: [] }),
          }),
        )
        const said = yield* made.GetConnectionInfo({})
        const client = refusingCalls(made, (tag) => (workspaceHas(said, tag) ? undefined : workspaceLacks(tag)))

        assert.strictEqual((yield* client.Status({})).appVersion, 'older')
        const refused = yield* Effect.flip(client.GetMissedReports({}))
        assert.instanceOf(refused, ApiError)
        assert.strictEqual(refused.reason, WORKSPACE_LACKS)
        assert.strictEqual(refused.detail, 'GetMissedReports')
        assert.strictEqual(
          refused.message,
          'This workspace runs an older Althar, without this yet. Update Althar on the workspace to use it.',
        )
        // A stream it doesn't have ends with the same refusal.
        assert.strictEqual((yield* Effect.flip(Stream.runDrain(client.Watch({})))).reason, WORKSPACE_LACKS)
      }),
    ),
  )
})

describe('an older client on a newer workspace', () => {
  it.live('reads what the workspace says it has, a call it doesn’t know among them, and passes over an event it doesn’t know', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // A newer workspace: a call this client doesn't know, and a type of event it doesn't know either.
        const Weather = Schema.Struct({ _tag: Schema.Literal('Weather'), sky: Schema.String })
        const Newer = RpcGroup.make(
          Rpc.make('GetConnectionInfo', {
            payload: {},
            success: Schema.Struct({ ...ConnectionInfo.fields, rooms: Schema.Array(Schema.String) }),
            error: ApiError,
          }),
          Rpc.make('Watch', {
            payload: { deltas: Schema.optional(Schema.Boolean) },
            success: Schema.Union([...WatchEvent.members, Weather]),
            error: ApiError,
            stream: true,
          }),
        )
        const changed = {
          _tag: 'Changed',
          cursor: 1,
          log: workspaceId,
          sequence: 1,
          checkpoint: 'a'.repeat(32),
          aggregateType: 'connection',
          aggregateId: 'c1',
          projectId: null,
          threadId: null,
        } as const
        const made = yield* serving(
          Newer,
          Newer.toLayer({
            GetConnectionInfo: () => Effect.succeed({ ...info, has: ['GetConnectionInfo', 'Watch', 'PlanTheWeek'], rooms: ['studio'] }),
            Watch: () => Stream.make({ _tag: 'Weather', sky: 'clear' } as const, changed),
          }),
        )
        const said = yield* made.GetConnectionInfo({})
        assert.deepStrictEqual(said.has, ['GetConnectionInfo', 'Watch', 'PlanTheWeek'])
        assert.notProperty(said, 'rooms')
        const client = refusingCalls(made, (tag) => (workspaceHas(said, tag) ? undefined : workspaceLacks(tag)))
        const heard = yield* Stream.runCollect(client.Watch({}))
        assert.deepStrictEqual(heard.filter(isKnownEvent), [changed])
      }),
    ),
  )
})

describe('a client and a workspace of another major version', () => {
  it('say which runs the older Althar, and so which to update', () => {
    assert.strictEqual(
      workspaceVersionWords(API_VERSION + 1),
      'This workspace runs a newer Althar than this one. Update this one, then connect again.',
    )
    assert.strictEqual(
      workspaceVersionWords(API_VERSION - 1),
      'This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again.',
    )
    // A client of another version than this release's says it from where it stands.
    assert.include(workspaceVersionWords(API_VERSION, API_VERSION + 1), 'an older Althar')
    // A workspace that says the client's own version and refuses it is of two releases itself.
    assert.strictEqual(
      workspaceVersionWords(API_VERSION, API_VERSION),
      'This workspace’s host and its runtime are different releases of Althar. Update Althar on the workspace, then connect again.',
    )
    const refused = workspaceVersionRefusal(API_VERSION + 1)
    assert.strictEqual(refused.reason, API_VERSION_MISMATCH)
    assert.strictEqual(refused.clientVersion, API_VERSION)
    assert.strictEqual(refused.runtimeVersion, API_VERSION + 1)
  })
})

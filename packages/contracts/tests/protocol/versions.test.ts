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
  HOME_LACKS,
  homeHas,
  homeLacks,
  homeTooOldFor,
  homeVersionRefusal,
  homeVersionWords,
  isKnownEvent,
  WatchEvent,
} from '../../src/index'
import { clientProtocol, emitterPort, refusingCalls, serverProtocol } from '../../src/protocol/transport'

/*
 * A client and a home of different releases (docs/decisions/foundations.md,
 * "Clients of another version"). Of the same major version they work
 * together, whichever is the newer: a newer client makes no call its home
 * doesn't say it has, and an older one reads what a newer home adds. Of
 * another, each says which to update.
 */

const homeId = `home_${'1'.repeat(32)}`
const identity = { homeId, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'socket' } as const
const info = {
  identity,
  hostDeviceId: `dev_${'4'.repeat(32)}`,
  apiVersion: API_VERSION,
  appVersion: 'test',
  positions: { homeId, logs: [{ log: homeId, sequence: 0, checkpoint: null }] },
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

describe('what a home has', () => {
  it('is every call of the API, by name', () => {
    assert.deepStrictEqual(new Set(API_CALLS), new Set(Api.requests.keys()))
    assert.include(API_CALLS, 'GetConnectionInfo')
  })

  it('is what a home said, or every call where it said nothing, as homes before it did', () => {
    assert.isFalse(homeHas({ has: ['GetConnectionInfo'] }, 'GetMissedReports'))
    assert.isTrue(homeHas({ has: ['GetConnectionInfo'] }, 'GetConnectionInfo'))
    assert.isTrue(homeHas({}, 'GetMissedReports'))
  })

  it('is too old for a call it lacks only where this connection could make it there', () => {
    const older = { identity, has: ['GetConnectionInfo'] }
    // A socket may make GetMachine on a newer home: updating this one would give it.
    assert.isTrue(homeTooOldFor(older, 'GetMachine'))
    // It may make Merge on none, so the home's age isn't why it can't here.
    assert.isFalse(homeTooOldFor(older, 'Merge'))
    assert.isTrue(homeTooOldFor({ ...older, identity: { ...identity, role: 'paired_device' } }, 'Merge'))
    assert.isFalse(homeTooOldFor({ identity }, 'GetMachine'))
  })

  it('is too old for a call a socket may make that the home doesn’t list for it, whether or not it says what it has', () => {
    // A home from before SetProjectRules came to a socket: it has the call, yet doesn't list it in what this socket may make.
    const before = { identity, calls: ['GetConnectionInfo', 'GetMachine'] }
    assert.isTrue(homeTooOldFor(before, 'SetProjectRules'))
    assert.isTrue(homeTooOldFor({ ...before, has: ['GetConnectionInfo', 'GetMachine', 'SetProjectRules'] }, 'SetProjectRules'))
    // Listed, it can make it; one a socket can make on none, and one only the person's own clients may, aren't for its age.
    assert.isFalse(homeTooOldFor(before, 'GetMachine'))
    assert.isFalse(homeTooOldFor(before, 'Merge'))
    assert.isFalse(homeTooOldFor(before, 'AddWorker'))
  })
})

describe('a newer client on an older home', () => {
  it.live('refuses a call its home doesn’t have before it goes, in words, and makes the ones it has', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // An older home: it has what says what it has, and the home's status, and none of what came after.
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
        const client = refusingCalls(made, (tag) => (homeHas(said, tag) ? undefined : homeLacks(tag)))

        assert.strictEqual((yield* client.Status({})).appVersion, 'older')
        const refused = yield* Effect.flip(client.GetMissedReports({}))
        assert.instanceOf(refused, ApiError)
        assert.strictEqual(refused.reason, HOME_LACKS)
        assert.strictEqual(refused.detail, 'GetMissedReports')
        assert.strictEqual(refused.message, 'This home runs an older Althar, without this yet. Update Althar on the home to use it.')
        // A stream it doesn't have ends with the same refusal.
        assert.strictEqual((yield* Effect.flip(Stream.runDrain(client.Watch({})))).reason, HOME_LACKS)
      }),
    ),
  )
})

describe('an older client on a newer home', () => {
  it.live('reads what the home says it has, a call it doesn’t know among them, and passes over an event it doesn’t know', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // A newer home: a call this client doesn't know, and a type of event it doesn't know either.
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
          log: homeId,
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
        const client = refusingCalls(made, (tag) => (homeHas(said, tag) ? undefined : homeLacks(tag)))
        const heard = yield* Stream.runCollect(client.Watch({}))
        assert.deepStrictEqual(heard.filter(isKnownEvent), [changed])
      }),
    ),
  )
})

describe('a client and a home of another major version', () => {
  it('say which runs the older Althar, and so which to update', () => {
    assert.strictEqual(
      homeVersionWords(API_VERSION + 1),
      'This home runs a newer Althar than this one. Update this one, then connect again.',
    )
    assert.strictEqual(
      homeVersionWords(API_VERSION - 1),
      'This home runs an older Althar than this one. Update Althar on the home, then connect again.',
    )
    // A client of another version than this release's says it from where it stands.
    assert.include(homeVersionWords(API_VERSION, API_VERSION + 1), 'an older Althar')
    // A home that says the client's own version and refuses it is of two releases itself.
    assert.strictEqual(
      homeVersionWords(API_VERSION, API_VERSION),
      'This home’s host and its runtime are different releases of Althar. Update Althar on the home, then connect again.',
    )
    const refused = homeVersionRefusal(API_VERSION + 1)
    assert.strictEqual(refused.reason, API_VERSION_MISMATCH)
    assert.strictEqual(refused.clientVersion, API_VERSION)
    assert.strictEqual(refused.runtimeVersion, API_VERSION + 1)
  })
})

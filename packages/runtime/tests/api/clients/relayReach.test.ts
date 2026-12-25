import { generateKeyPairSync } from 'node:crypto'
import { tmpdir } from 'node:os'

import { Database, Ledger } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Layer } from 'effect'

import { ClientIdentities } from '../../../src/api/clients/identities'
import { type RelayStanding, RelayReaches } from '../../../src/api/clients/relayReach'
import { RuntimeConfig, WebCrypto } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'

const base = Instance.layer.pipe(
  Layer.provideMerge(Ledger.layer),
  Layer.provideMerge(Database.layer({ filename: ':memory:' })),
  Layer.provideMerge(WebCrypto),
  Layer.provideMerge(Layer.succeed(RuntimeConfig, { worktreeRoot: tmpdir(), appVersion: 'test', deviceName: 'Host' })),
)
const env = RelayReaches.layer.pipe(Layer.provideMerge(ClientIdentities.layer), Layer.provideMerge(base))

const publicKey = () => {
  const key = generateKeyPairSync('ed25519').publicKey.export({ format: 'jwk' }).x
  if (key === undefined) throw new Error('No public key')
  return key
}

/** A host that runs the relay as the desktop's does: it keeps what it was told, and stands as the test says. */
const host = (reaches: RelayReaches['Service']) => {
  const told: Array<boolean | 'new-key'> = []
  const control = {
    set: (on: boolean) =>
      Effect.gen(function* () {
        told.push(on)
        yield* reaches.stands(on ? { on, state: 'connecting' } : { on, state: 'off' })
      }),
    newKey: Effect.gen(function* () {
      told.push('new-key')
      yield* reaches.stands({ on: true, state: 'connecting' })
    }),
  }
  return { told, control }
}

describe('reaching a workspace from anywhere', () => {
  it.effect('can’t be switched from a window where no host runs the relay', () =>
    Effect.gen(function* () {
      const reaches = yield* RelayReaches
      assert.deepStrictEqual(yield* reaches.read(), { switchable: false, on: false, state: 'off' })
      assert.strictEqual((yield* Effect.flip(reaches.set(true))).reason, 'Forbidden')
      assert.strictEqual((yield* Effect.flip(reaches.newKey())).reason, 'Forbidden')
    }).pipe(Effect.provide(env)),
  )

  it.effect('switches through the host, and says how the relay stands as the host tells it', () =>
    Effect.gen(function* () {
      const reaches = yield* RelayReaches
      const { told, control } = host(reaches)
      yield* reaches.switchable(control, { on: false, state: 'off' })
      assert.deepStrictEqual(yield* reaches.set(true), { switchable: true, on: true, state: 'connecting' })
      yield* reaches.stands({ on: true, state: 'on' })
      assert.deepStrictEqual(yield* reaches.read(), { switchable: true, on: true, state: 'on' })
      // Another computer linked with a copy of this one's key: a new key, and linking again.
      const copied: RelayStanding = { on: true, state: 'copied' }
      yield* reaches.stands(copied)
      assert.strictEqual((yield* reaches.read()).state, 'copied')
      assert.strictEqual((yield* reaches.newKey()).state, 'connecting')
      assert.deepStrictEqual(yield* reaches.set(false), { switchable: true, on: false, state: 'off' })
      assert.deepStrictEqual(told, [true, 'new-key', false])
    }).pipe(Effect.provide(env)),
  )

  it.effect('asks again whether a switch may go once its turn comes, refusing one queued behind another as it went off', () =>
    Effect.gen(function* () {
      const reaches = yield* RelayReaches
      const told: Array<boolean> = []
      const first = yield* Deferred.make<void>()
      let allowed = true
      yield* reaches.switchable(
        {
          // The first switch waits at the host, as one writing what it keeps does.
          set: (on) =>
            Effect.andThen(
              told.length === 0 ? Deferred.await(first) : Effect.void,
              Effect.sync(() => void told.push(on)),
            ),
          newKey: Effect.void,
        },
        { on: false, state: 'off' },
      )
      const may = Effect.sync(() => allowed)
      const one = yield* Effect.forkChild(reaches.set(true, may))
      yield* Effect.yieldNow
      const two = yield* Effect.forkChild(Effect.flip(reaches.set(false, may)))
      yield* Effect.yieldNow
      // Accounts go off while the second waits its turn.
      allowed = false
      yield* Deferred.succeed(first, undefined)
      yield* Fiber.join(one)
      assert.strictEqual((yield* Fiber.join(two)).reason, 'Forbidden')
      assert.deepStrictEqual(told, [true])
    }).pipe(Effect.provide(env)),
  )

  it.effect('keeps why it stopped and what stands in its way', () =>
    Effect.gen(function* () {
      const reaches = yield* RelayReaches
      yield* reaches.switchable(host(reaches).control, { on: true, state: 'signed_out', why: 'lapsed' })
      assert.deepStrictEqual(yield* reaches.read(), { switchable: true, on: true, state: 'signed_out', why: 'lapsed' })
      yield* reaches.stands({ on: true, state: 'connecting', problem: 'Althar’s relay can’t be reached from this network.' })
      assert.strictEqual((yield* reaches.read()).problem, 'Althar’s relay can’t be reached from this network.')
    }).pipe(Effect.provide(env)),
  )

  it.effect('says the last device that couldn’t reach the workspace from away, until the relay is on', () =>
    Effect.gen(function* () {
      const reaches = yield* RelayReaches
      const identities = yield* ClientIdentities
      yield* reaches.switchable(host(reaches).control, { on: false, state: 'off' })
      const phone = yield* identities.register({ name: 'Mara’s iPhone', publicKey: publicKey(), role: 'socket' })
      yield* reaches.missed(phone.deviceId, 1_000)
      assert.deepStrictEqual((yield* reaches.read()).missed, { deviceId: phone.deviceId, name: 'Mara’s iPhone', at: 1_000 })
      // An older try, told late, doesn't take the place of the newer one.
      yield* reaches.missed(phone.deviceId, 500)
      assert.strictEqual((yield* reaches.read()).missed?.at, 1_000)
      // A device not paired, or taken off, is said by no one.
      const gone = yield* identities.register({ name: 'Old phone', publicKey: publicKey(), role: 'socket' })
      yield* identities.revoke(gone.deviceId)
      yield* reaches.missed(gone.deviceId, 2_000)
      yield* reaches.missed('device_unknown', 3_000)
      assert.strictEqual((yield* reaches.read()).missed?.name, 'Mara’s iPhone')
      // On, it reaches the workspace now: nothing to say, and a try told while on is past.
      yield* reaches.stands({ on: true, state: 'on' })
      assert.isUndefined((yield* reaches.read()).missed)
      yield* reaches.missed(phone.deviceId, 4_000)
      yield* reaches.stands({ on: false, state: 'off' })
      assert.isUndefined((yield* reaches.read()).missed)
    }).pipe(Effect.provide(env)),
  )
})

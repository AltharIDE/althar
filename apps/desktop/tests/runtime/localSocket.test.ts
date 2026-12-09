import { existsSync, mkdirSync, mkdtempSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { API_VERSION, ApiError } from '@althar/contracts'
import type { Host } from '@althar/runtime/host'
import type { LocalApiEndpoint } from '@althar/transport-node'
import { Deferred, Effect, Fiber } from 'effect'

import { localSocket } from '../../src/runtime/localSocket'

const HOME = 'home_7d2e19b4c05a4f3e9b61a2c8d3e4f5a6'

/** A profile of the test's own, with its private API folder, as the runtime makes it. */
const profileWithApi = () => {
  const profile = mkdtempSync(join(tmpdir(), 'althar-local-socket-'))
  mkdirSync(join(profile, 'api'), { mode: 0o700 })
  return profile
}
const descriptor = (profile: string) => join(profile, 'api', 'endpoint.json')

/**
 * A host as the desktop's runtime is to its socket: each opening publishes its descriptor and takes it away as it
 * shuts, as `listenLocal` does; an opening can be made to fail, or to wait for the test.
 */
const fakeHost = () => {
  let opened = 0
  let shut = 0
  let failing = false
  let admin: boolean | undefined
  let held: { readonly entered: Deferred.Deferred<void>; readonly gate: Deferred.Deferred<void> } | undefined
  const host: Pick<Host, 'listenLocal'> = {
    listenLocal: (given, options) =>
      Effect.gen(function* () {
        admin = options?.admin
        if (held !== undefined) {
          yield* Deferred.succeed(held.entered, undefined)
          yield* Deferred.await(held.gate)
        }
        if (failing) return yield* new ApiError({ reason: 'SocketUnavailable', message: 'The API directory is not private' })
        opened += 1
        const endpoint: LocalApiEndpoint = {
          protocol: 1,
          workspaceId: HOME,
          apiVersion: API_VERSION,
          address: join(given, 'api.sock'),
          secret: 'a'.repeat(64),
        }
        writeFileSync(descriptor(given), JSON.stringify(endpoint), { mode: 0o600 })
        yield* Effect.addFinalizer(() =>
          Effect.sync(() => {
            shut += 1
            writeFileSync(descriptor(given), '')
          }),
        )
        return endpoint
      }),
  }
  return {
    host,
    opened: () => opened,
    shut: () => shut,
    /** Whether the last opening let the person's own clients make the calls whose rules say `admin`. */
    admin: () => admin,
    fail: (now: boolean) => {
      failing = now
    },
    /** The next opening waits for the test: `entered` once it is under way, and it goes on as `gate` opens. */
    hold: () =>
      Effect.gen(function* () {
        held = { entered: yield* Deferred.make<void>(), gate: yield* Deferred.make<void>() }
        return held
      }),
  }
}

describe('the command line’s socket', () => {
  it.live(
    'opens as the person lets the command line in, once however often it is said, and shuts as they turn it off or the runtime stops',
    () =>
      Effect.gen(function* () {
        const profile = profileWithApi()
        const fake = fakeHost()
        yield* Effect.scoped(
          Effect.gen(function* () {
            const change = yield* localSocket(profile, fake.host)
            yield* change(true)
            yield* change(true)
            assert.strictEqual(fake.opened(), 1)
            assert.isTrue(existsSync(descriptor(profile)))
            // Anything running as the person reaches it, so it takes no call whose rules say `admin`: pairing a device is the window's.
            assert.isFalse(fake.admin())
            yield* change(false)
            assert.strictEqual(fake.shut(), 1)
            // Let in again, it opens afresh: a socket and secret of its own.
            yield* change(true)
            assert.strictEqual(fake.opened(), 2)
          }),
        )
        // The runtime stopping shuts it too.
        assert.strictEqual(fake.shut(), 2)
      }),
  )

  it.live('leaves no descriptor while shut: one a crashed launch left goes, but never through a link', () =>
    Effect.gen(function* () {
      const profile = profileWithApi()
      writeFileSync(descriptor(profile), '{"protocol":1}', { mode: 0o600 })
      const fake = fakeHost()
      yield* Effect.scoped(
        Effect.gen(function* () {
          const change = yield* localSocket(profile, fake.host)
          yield* change(false)
          assert.isFalse(existsSync(descriptor(profile)))
          assert.strictEqual(fake.opened(), 0)
        }),
      )
      // An API folder that is a link elsewhere is left alone.
      const linked = mkdtempSync(join(tmpdir(), 'althar-local-socket-'))
      const elsewhere = profileWithApi()
      writeFileSync(descriptor(elsewhere), '{}', { mode: 0o600 })
      symlinkSync(join(elsewhere, 'api'), join(linked, 'api'))
      yield* Effect.scoped(Effect.flatMap(localSocket(linked, fakeHost().host), (change) => change(false)))
      assert.isTrue(existsSync(descriptor(elsewhere)))
    }),
  )

  it.live('stays shut where it couldn’t open, with no descriptor a crashed launch left, and opens at the next switch', () =>
    Effect.gen(function* () {
      const profile = profileWithApi()
      writeFileSync(descriptor(profile), '{"protocol":1}', { mode: 0o600 })
      const fake = fakeHost()
      yield* Effect.scoped(
        Effect.gen(function* () {
          const change = yield* localSocket(profile, fake.host)
          fake.fail(true)
          yield* change(true)
          assert.strictEqual(fake.opened(), 0)
          assert.isFalse(existsSync(descriptor(profile)))
          fake.fail(false)
          yield* change(true)
          assert.strictEqual(fake.opened(), 1)
        }),
      )
      assert.strictEqual(fake.shut(), 1)
    }),
  )

  it.live('holds to what was said last: turned off while it opens, it shuts once open', () =>
    Effect.gen(function* () {
      const profile = profileWithApi()
      const fake = fakeHost()
      yield* Effect.scoped(
        Effect.gen(function* () {
          const change = yield* localSocket(profile, fake.host)
          const { entered, gate } = yield* fake.hold()
          const opening = yield* Effect.forkChild(change(true))
          yield* Deferred.await(entered)
          // Turned off as it opens: said now, done once the opening is over.
          const closing = yield* Effect.forkChild(change(false))
          yield* Effect.yieldNow
          assert.strictEqual(fake.shut(), 0)
          yield* Deferred.succeed(gate, undefined)
          yield* Fiber.join(opening)
          yield* Fiber.join(closing)
          assert.strictEqual(fake.opened(), 1)
          assert.strictEqual(fake.shut(), 1)
        }),
      )
      assert.strictEqual(fake.shut(), 1)
    }),
  )

  it.live('stays shut once the runtime stops, whatever is said after', () =>
    Effect.gen(function* () {
      const profile = profileWithApi()
      const fake = fakeHost()
      const change = yield* Effect.scoped(localSocket(profile, fake.host))
      // Said as the runtime quits, after the socket shut: it doesn't open again, to leave a descriptor nothing is behind.
      yield* change(true)
      assert.strictEqual(fake.opened(), 0)
      assert.isFalse(existsSync(descriptor(profile)))
    }),
  )
})

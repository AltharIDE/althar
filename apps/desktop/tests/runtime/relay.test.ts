import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { waitFor } from '@althar/testing'
import type { Host } from '@althar/runtime/host'
import type { RelayLinkEvent } from '@althar/transport-node'
import { Effect, Queue, Stream } from 'effect'
import { TestClock } from 'effect/testing'

import { type CloudAnswer, readKept, type RelayCloud, relayCloudOf, relayIn, relayKeyFor, standingOn } from '../../src/runtime/relay'

type Standing = Parameters<Host['relayStands']>[0]
type Control = Parameters<Host['relay']>[0]
type Served = Parameters<Host['serveRelay']>[0]
type ServedRelay = Effect.Success<ReturnType<Host['serveRelay']>>
type Certificate = Parameters<ServedRelay['useCertificate']>[0]

const HOME = 'home_7d2e19b4c05a4f3e9b61a2c8d3e4f5a6'
const TLS = Effect.succeed({ certificate: 'CERT', key: 'KEY' })
const PASS = { pass: { v: 1, home: HOME }, sig: 'signed' }

/** A host as the desktop's runtime is to the relay: it keeps the window's control, how it stands, and each link served. */
const fakeHost = () => {
  const stands: Standing[] = []
  const served: Served[] = []
  const certificates: Certificate[] = []
  let closed = 0
  let control: Control | undefined
  const host = {
    workspaceId: HOME,
    relay: (given: Control, standing: Standing) =>
      Effect.sync(() => {
        control = given
        stands.push(standing)
      }),
    relayStands: (standing: Standing) => Effect.sync(() => void stands.push(standing)),
    serveRelay: (options: Served) =>
      Effect.gen(function* () {
        served.push(options)
        yield* Effect.addFinalizer(() => Effect.sync(() => void (closed += 1)))
        return {
          renew: () => Effect.void,
          pass: Effect.die('unused'),
          useCertificate: (renewed: Certificate) => Effect.sync(() => void certificates.push(renewed)),
        } as unknown as ServedRelay
      }),
  }
  return {
    host,
    stands,
    served,
    certificates,
    closed: () => closed,
    control: () => {
      if (control === undefined) throw new Error('no control')
      return control
    },
    last: () => stands.at(-1),
    /** The link tells what happened to it, as the relay's would. */
    tell: (event: RelayLinkEvent) => {
      const report = served.at(-1)?.report
      if (report === undefined) throw new Error('nothing served')
      return report(event)
    },
  }
}

/** The person's account in Althar Cloud, answering as the test scripts it. */
const fakeCloud = (signedIn = true) => {
  const keys: string[] = []
  const passes: CloudAnswer[] = []
  const registrations: CloudAnswer[] = []
  let who: string | null = signedIn ? 'person_ada' : null
  // Which session is kept: one more with each sign-in or sign-out, as CloudAccount counts it.
  let session = 1
  const changes = Effect.runSync(Queue.unbounded<void>())
  const told = Effect.gen(function* () {
    yield* Queue.offer(changes, undefined)
    yield* Effect.yieldNow
  })
  const cloud: RelayCloud = {
    who: Effect.sync(() => who),
    registerKey: (home, key) =>
      Effect.sync(() => {
        assert.strictEqual(home, HOME)
        keys.push(key)
        return registrations.shift() ?? { ok: true, body: null }
      }),
    pass: (home) =>
      Effect.sync(() => {
        assert.strictEqual(home, HOME)
        return passes.shift() ?? { ok: true, body: PASS }
      }),
    changes: Stream.fromQueue(changes),
    session: Effect.sync(() => session),
  }
  return {
    cloud,
    keys,
    passes,
    registrations,
    sign: (now: boolean, as = 'person_ada') =>
      Effect.suspend(() => {
        who = now ? as : null
        session += 1
        return told
      }),
    /** The person edits their profile, or their picture is fetched again: the account says it changed, still theirs. */
    edited: Effect.suspend(() => told),
    /**
     * The Accounts flag turned off or on, as CloudAccount has it: off, nobody reads as signed in, though the session kept
     * stays the same one; on, the same person, on the same session.
     */
    accounts: (on: boolean) =>
      Effect.suspend(() => {
        who = on ? 'person_ada' : null
        return told
      }),
  }
}

const profileHere = () => mkdtempSync(join(tmpdir(), 'althar-relay-'))
/** Waits for the relay's forked work to come to `check`: it reads and writes the profile's files, which take real time. */
const until = (check: () => boolean) => Effect.promise(() => waitFor(check))

describe('reaching This Mac from anywhere', () => {
  it.effect('closes a live link as Accounts go off, and links again on the same key and session as they come back on', () =>
    Effect.gen(function* () {
      const profile = profileHere()
      const fake = fakeHost()
      const cloud = fakeCloud()
      yield* relayIn(profile, fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.served.length === 1)
      yield* fake.tell({ type: 'linked', region: 'eu', node: 'eu-1', link: 'l1' })
      assert.deepStrictEqual(fake.last(), { on: true, state: 'on' })
      const key = fake.served[0]?.relayKey.publicKey

      // Off: the link closes, and nothing more is asked of the cloud; what is kept of the relay stays.
      yield* cloud.accounts(false)
      yield* until(() => fake.closed() === 1)
      assert.strictEqual(fake.last()?.state, 'signed_out')
      assert.lengthOf(fake.served, 1)
      assert.deepStrictEqual(yield* readKept(profile), { linked: true, registered: key })

      // On again, as the same person: it links again, on the key it had, registered once.
      yield* cloud.accounts(true)
      yield* until(() => fake.served.length === 2)
      assert.strictEqual(fake.served[1]?.relayKey.publicKey, key)
      assert.deepStrictEqual(cloud.keys, [key])
      yield* fake.tell({ type: 'linked', region: 'eu', node: 'eu-1', link: 'l2' })
      assert.deepStrictEqual(fake.last(), { on: true, state: 'on' })
    }).pipe(Effect.scoped),
  )

  it.effect('gives its door the phones’ certificate made again while it is served, once, and nothing once it is closed', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      const cloud = fakeCloud()
      const relay = yield* relayIn(profileHere(), fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.served.length === 1)
      // The one it opened with is the one it serves: nothing to take.
      yield* relay.serving({ name: 'studio-mac.local', certificate: 'CERT', key: 'KEY' })
      assert.lengthOf(fake.certificates, 0)
      yield* relay.serving({ name: 'studio-mac.local', certificate: 'RENEWED', key: 'KEY' })
      yield* relay.serving({ name: 'studio-mac.local', certificate: 'RENEWED', key: 'KEY' })
      assert.deepStrictEqual(
        fake.certificates.map((given) => given.certificate.toString()),
        ['RENEWED'],
      )
      yield* cloud.accounts(false)
      yield* until(() => fake.closed() === 1)
      yield* relay.serving({ name: 'studio-mac.local', certificate: 'AGAIN', key: 'KEY' })
      assert.lengthOf(fake.certificates, 1)
    }).pipe(Effect.scoped),
  )

  it.effect('offers nothing where this build has no account to ask for a pass', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      yield* relayIn(profileHere(), fake.host, undefined, TLS, 'Althar test')
      assert.lengthOf(fake.stands, 0)
    }).pipe(Effect.scoped),
  )

  it.effect('signed in, it registers this computer’s key, links with its pass and the phones’ certificate, and is on once linked', () =>
    Effect.gen(function* () {
      const profile = profileHere()
      const fake = fakeHost()
      const cloud = fakeCloud()
      yield* relayIn(profile, fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.served.length === 1)
      assert.deepStrictEqual(fake.stands.slice(-1), [{ on: true, state: 'connecting' }])
      const served = fake.served[0]
      assert.isDefined(served)
      assert.deepStrictEqual(served?.pass, PASS)
      assert.strictEqual(served?.certificate.toString(), 'CERT')
      assert.strictEqual(served?.domain, 'althar-relay.net')
      assert.strictEqual(served?.relayKey.publicKey, cloud.keys[0])
      yield* fake.tell({ type: 'linked', region: 'eu', node: 'eu-1', link: 'l1' })
      assert.deepStrictEqual(fake.last(), { on: true, state: 'on' })
      const kept = yield* readKept(profile)
      assert.deepStrictEqual(kept, { linked: true, registered: cloud.keys[0] })
      // Renewals come from the cloud.
      assert.deepStrictEqual(yield* served?.renewal ?? Effect.void, PASS)
    }).pipe(Effect.scoped),
  )

  it.effect('keeps its key across a restart, and the account isn’t asked to register it again', () =>
    Effect.gen(function* () {
      const profile = profileHere()
      const first = yield* relayKeyFor(profile)
      const again = yield* relayKeyFor(profile)
      assert.strictEqual(again.publicKey, first.publicKey)
      const cloud = fakeCloud()
      const fake = fakeHost()
      yield* relayIn(profile, fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.served.length === 1)
      yield* Effect.scoped(
        Effect.gen(function* () {
          const later = fakeHost()
          yield* relayIn(profile, later.host, cloud.cloud, TLS, 'Althar test')
          yield* until(() => later.served.length === 1)
          assert.strictEqual(later.served[0]?.relayKey.publicKey, first.publicKey)
        }),
      )
      assert.deepStrictEqual(cloud.keys, [first.publicKey])
    }).pipe(Effect.scoped),
  )

  it.effect('signed out, it says it wants a sign-in; once it had linked, that the pass lapsed with it', () =>
    Effect.gen(function* () {
      const profile = profileHere()
      const fake = fakeHost()
      const cloud = fakeCloud(false)
      yield* relayIn(profile, fake.host, cloud.cloud, TLS, 'Althar test')
      assert.deepStrictEqual(fake.last(), { on: true, state: 'signed_out' })
      // Signing in turns it on.
      yield* cloud.sign(true)
      yield* until(() => fake.served.length === 1)
      yield* fake.tell({ type: 'linked', region: 'eu', node: 'eu-1', link: 'l1' })
      assert.deepStrictEqual(fake.last(), { on: true, state: 'on' })
      // Signing out stops it, and its link with it.
      yield* cloud.sign(false)
      yield* until(() => fake.last()?.state === 'signed_out')
      assert.deepStrictEqual(fake.last(), { on: true, state: 'signed_out', why: 'lapsed' })
      assert.strictEqual(fake.closed(), 1)
    }).pipe(Effect.scoped),
  )

  it.effect('an edit to the person’s profile leaves the link, and whoever reaches this computer through it, as they were', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      const cloud = fakeCloud()
      yield* relayIn(profileHere(), fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.served.length === 1)
      yield* fake.tell({ type: 'linked', region: 'eu', node: 'eu-1', link: 'l1' })
      yield* cloud.edited
      yield* cloud.edited
      yield* TestClock.adjust('1 minute')
      assert.strictEqual(fake.closed(), 0)
      assert.lengthOf(fake.served, 1)
      assert.deepStrictEqual(fake.last(), { on: true, state: 'on' })
      // Signed in as another account, it links again, for theirs.
      yield* cloud.sign(true, 'person_grace')
      yield* until(() => fake.served.length === 2)
      assert.strictEqual(fake.closed(), 1)
    }).pipe(Effect.scoped),
  )

  it.effect('a cloud that fails or asks it to slow down is asked again, never taken for a refusal', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      const cloud = fakeCloud()
      cloud.passes.push(
        { ok: false, reason: 'status_503' },
        { ok: false, reason: 'status_429' },
        { ok: false, reason: 'unreachable' },
        // A failing cloud that gives a reason of its own is asked again by its status, as one that gives none.
        { ok: false, reason: 'service_unavailable', status: 503 },
        { ok: false, reason: 'slow_down', status: 429 },
      )
      yield* relayIn(profileHere(), fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.last()?.problem !== undefined)
      assert.strictEqual(fake.last()?.state, 'connecting')
      assert.match(fake.last()?.problem ?? '', /Althar Cloud/)
      yield* TestClock.adjust('1 hour')
      yield* until(() => fake.served.length === 1)
      assert.isFalse(fake.stands.some((standing) => standing.state === 'stopped'))
    }).pipe(Effect.scoped),
  )

  it.effect('turned off, it closes its link and stays off, through a sign-in and a restart', () =>
    Effect.gen(function* () {
      const profile = profileHere()
      const fake = fakeHost()
      const cloud = fakeCloud()
      yield* relayIn(profile, fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.served.length === 1)
      yield* fake.control().set(false)
      assert.deepStrictEqual(fake.last(), { on: false, state: 'off' })
      assert.strictEqual(fake.closed(), 1)
      const before = fake.stands.length
      yield* cloud.sign(false)
      yield* cloud.sign(true)
      yield* until(() => fake.stands.length >= before + 2)
      assert.deepStrictEqual(fake.last(), { on: false, state: 'off' })
      assert.strictEqual((yield* readKept(profile)).on, false)
      yield* fake.control().set(true)
      yield* until(() => fake.served.length === 2)
      assert.lengthOf(fake.served, 2)
    }).pipe(Effect.scoped),
  )

  it.effect('says when Althar Cloud can’t be reached, and tries again by itself', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      const cloud = fakeCloud()
      cloud.passes.push({ ok: false, reason: null })
      yield* relayIn(profileHere(), fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.last()?.problem !== undefined)
      assert.strictEqual(fake.last()?.state, 'connecting')
      assert.match(fake.last()?.problem ?? '', /couldn’t reach Althar Cloud/)
      assert.lengthOf(fake.served, 0)
      yield* TestClock.adjust('5 seconds')
      yield* until(() => fake.served.length === 1)
      assert.lengthOf(fake.served, 1)
    }).pipe(Effect.scoped),
  )

  it.effect('stopped by the cloud while still signed in here, signing in again as the same person asks for a pass again', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      const cloud = fakeCloud()
      cloud.passes.push({ ok: false, reason: 'home_removed' })
      yield* relayIn(profileHere(), fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.last()?.state === 'signed_out')
      assert.lengthOf(fake.served, 0)
      // Signed in again as the same account, the session the cloud now takes: the pass it gives links.
      yield* cloud.sign(true)
      yield* until(() => fake.served.length === 1)
      yield* fake.tell({ type: 'linked', region: 'eu', node: 'eu-1', link: 'l1' })
      yield* until(() => fake.last()?.state === 'on')
      // Linked, an edit to the profile leaves it as it is.
      yield* cloud.edited
      yield* TestClock.adjust('1 minute')
      assert.lengthOf(fake.served, 1)
      assert.strictEqual(fake.closed(), 0)
    }).pipe(Effect.scoped),
  )

  it.effect('its renewal refused while linked, a profile edit leaves the link up; a new sign-in links again', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      const cloud = fakeCloud()
      yield* relayIn(profileHere(), fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.served.length === 1)
      yield* fake.tell({ type: 'linked', region: 'eu', node: 'eu-1', link: 'l1' })
      yield* until(() => fake.last()?.state === 'on')
      // The link asks for its renewal, and the cloud says this computer was unlinked: it says so, and its link runs on
      // its pass until that ends.
      cloud.passes.push({ ok: false, reason: 'home_removed' })
      yield* Effect.exit(fake.served[0]?.renewal ?? Effect.void)
      assert.deepStrictEqual(fake.last(), { on: true, state: 'signed_out', why: 'removed' })
      // An edit to the profile, or a new picture, is no sign-in: whoever reaches this computer through the link stays.
      yield* cloud.edited
      yield* cloud.edited
      yield* TestClock.adjust('1 minute')
      assert.strictEqual(fake.closed(), 0)
      assert.lengthOf(fake.served, 1)
      // Signed in again as the same person: a pass on that session, and a link with it.
      yield* cloud.sign(true)
      yield* until(() => fake.served.length === 2)
      assert.strictEqual(fake.closed(), 1)
    }).pipe(Effect.scoped),
  )

  it.effect('a computer removed from the account stops as signed out from elsewhere; a lost key is registered again', () =>
    Effect.gen(function* () {
      const removed = fakeHost()
      const cloud = fakeCloud()
      cloud.passes.push({ ok: false, reason: 'home_removed' })
      yield* relayIn(profileHere(), removed.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => removed.last()?.state === 'signed_out')
      assert.deepStrictEqual(removed.last(), { on: true, state: 'signed_out', why: 'removed' })
      yield* Effect.scoped(
        Effect.gen(function* () {
          const lost = fakeHost()
          const again = fakeCloud()
          again.passes.push({ ok: false, reason: 'no_relay_key' })
          yield* relayIn(profileHere(), lost.host, again.cloud, TLS, 'Althar test')
          yield* until(() => lost.served.length === 1)
          assert.lengthOf(again.keys, 2)
          assert.lengthOf(lost.served, 1)
        }),
      )
    }).pipe(Effect.scoped),
  )

  it.effect('linked to another person’s account, it says so: no one else can take over that link', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      const cloud = fakeCloud()
      cloud.registrations.push({ ok: false, reason: 'not_found' })
      yield* relayIn(profileHere(), fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.last()?.state === 'stopped')
      assert.match(fake.last()?.problem ?? '', /belongs to another Althar account/)
      assert.lengthOf(fake.served, 0)
    }).pipe(Effect.scoped),
  )

  it.effect('a key the cloud says is another computer’s is made afresh and registered once', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      const cloud = fakeCloud()
      cloud.registrations.push({ ok: false, reason: 'key_used' })
      yield* relayIn(profileHere(), fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.served.length === 1)
      assert.lengthOf(cloud.keys, 2)
      assert.notStrictEqual(cloud.keys[1], cloud.keys[0])
      assert.strictEqual(fake.served[0]?.relayKey.publicKey, cloud.keys[1])
    }).pipe(Effect.scoped),
  )

  it.effect('another computer with a copy of its key stops it, until a new key shuts the copy out', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      const cloud = fakeCloud()
      yield* relayIn(profileHere(), fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.served.length === 1)
      yield* fake.tell({ type: 'linked', region: 'eu', node: 'eu-1', link: 'l1' })
      yield* fake.tell({ type: 'displaced', node: 'eu-2' })
      yield* until(() => fake.closed() === 1)
      assert.deepStrictEqual(fake.last(), { on: true, state: 'copied' })
      assert.strictEqual(fake.closed(), 1)
      yield* fake.control().newKey
      yield* until(() => fake.served.length === 2)
      assert.lengthOf(cloud.keys, 2)
      assert.notStrictEqual(cloud.keys[1], cloud.keys[0])
      assert.strictEqual(fake.served[1]?.relayKey.publicKey, cloud.keys[1])
    }).pipe(Effect.scoped),
  )

  it.effect('asks the person’s account by the cloud’s routes for their own computers', () =>
    Effect.gen(function* () {
      const asked: Array<{ path: string; method?: string; body?: unknown }> = []
      const cloud = relayCloudOf({
        who: Effect.succeed('person_ada'),
        authorized: (path, init) =>
          Effect.sync((): CloudAnswer => {
            asked.push({ path, ...init })
            return { ok: true, body: null }
          }),
        changes: Stream.empty,
        session: Effect.succeed(1),
      })
      yield* cloud.registerKey(HOME, 'KEY')
      yield* cloud.pass(HOME)
      assert.deepStrictEqual(asked, [
        { path: `/me/computers/${HOME}/relay-key`, method: 'PUT', body: { key: 'KEY' } },
        { path: `/me/computers/${HOME}/relay-pass`, method: 'POST' },
      ])
    }),
  )

  it.effect('new keys paused for a while: it keeps trying, an hour apart, and says so', () =>
    Effect.gen(function* () {
      const fake = fakeHost()
      const cloud = fakeCloud()
      cloud.registrations.push({ ok: false, reason: 'key_changes_paused' })
      yield* relayIn(profileHere(), fake.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => fake.last()?.problem !== undefined)
      assert.strictEqual(fake.last()?.state, 'connecting')
      assert.match(fake.last()?.problem ?? '', /paused for a while/)
      yield* TestClock.adjust('5 minutes')
      assert.lengthOf(fake.served, 0)
      yield* TestClock.adjust('1 hour')
      yield* until(() => fake.served.length === 1)
      assert.lengthOf(fake.served, 1)
    }).pipe(Effect.scoped),
  )

  it.effect('too many computers stops it with what to do; an account erased meanwhile is signed out', () =>
    Effect.gen(function* () {
      const many = fakeHost()
      const cloud = fakeCloud()
      cloud.registrations.push({ ok: false, reason: 'too_many_computers' })
      yield* relayIn(profileHere(), many.host, cloud.cloud, TLS, 'Althar test')
      yield* until(() => many.last()?.state === 'stopped')
      assert.match(many.last()?.problem ?? '', /20 computers/)
      yield* Effect.scoped(
        Effect.gen(function* () {
          const erased = fakeHost()
          const gone = fakeCloud()
          gone.passes.push({ ok: false, reason: 'unknown_actor' })
          yield* relayIn(profileHere(), erased.host, gone.cloud, TLS, 'Althar test')
          yield* until(() => erased.last()?.state === 'signed_out')
          assert.deepStrictEqual(erased.last(), { on: true, state: 'signed_out', why: 'removed' })
        }),
      )
    }).pipe(Effect.scoped),
  )

  it('reads a link’s events as how the relay stands', () => {
    assert.deepStrictEqual(standingOn({ type: 'lost', region: 'eu', node: 'eu-1' }), { on: true, state: 'connecting' })
    assert.deepInclude(standingOn({ type: 'unreachable' }), { on: true, state: 'connecting' })
    assert.match((standingOn({ type: 'unreachable' }) as { problem?: string }).problem ?? '', /relay can’t be reached/)
    assert.strictEqual(standingOn({ type: 'displaced', node: 'eu-2' }), 'copied')
    assert.isNull(standingOn({ type: 'expiring', notAfter: '2025-01-09T00:00:00.000Z' }))
  })
})

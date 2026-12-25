import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { writeFileSync } from 'node:fs'
import { X509Certificate } from 'node:crypto'

import { it as effect } from '@effect/vitest'
import { waitFor } from '@althar/testing'
import type { Host } from '@althar/runtime/host'
import { createServer } from 'node:https'

import { API_VERSION } from '@althar/contracts'
import {
  decodePairingCode,
  encodePairingCode,
  workspaceHttpsAgent,
  httpsJson,
  issueCertificate,
  tlsPublicKeyPin,
} from '@althar/transport-node'
import { Deferred, Effect, Fiber } from 'effect'
import { TestClock } from 'effect/testing'
import { describe, expect, it } from 'vitest'

import {
  bonjourName,
  keepSetting,
  type KeptTls,
  localName,
  phonesIn,
  phonesTls,
  savedSetting,
  served,
  tlsDue,
  tlsFor,
} from '../../src/runtime/phones'

const DAY = 24 * 60 * 60_000
const endOf = (tls: KeptTls) => Date.parse(new X509Certificate(tls.certificate).validTo)
const startOf = (tls: KeptTls) => Date.parse(new X509Certificate(tls.certificate).validFrom)

describe('This Mac letting phones in', () => {
  it('answers at the Mac’s Bonjour name', () => {
    expect(localName('Studio-Mac.local')).toBe('studio-mac.local')
    expect(localName('Balázs’s MacBook Pro')).toBe('bal-zs-s-macbook-pro.local')
    expect(localName('')).toBe('althar.local')
  })

  it.runIf(process.platform === 'darwin')('takes the name Bonjour publishes, not the configured hostname', async () => {
    const published = execFileSync('/usr/sbin/scutil', ['--get', 'LocalHostName']).toString().trim()
    expect(await bonjourName()).toBe(published)
  })

  it('keeps its key, and so every paired phone’s pin, when the Mac is renamed', async () => {
    const profile = mkdtempSync(join(tmpdir(), 'althar-phones-'))
    const first = await Effect.runPromise(tlsFor(profile, 'studio-mac.local'))
    const same = await Effect.runPromise(tlsFor(profile, 'studio-mac.local'))
    const renamed = await Effect.runPromise(tlsFor(profile, 'office-mac.local'))
    expect(same.certificate).toBe(first.certificate)
    expect(renamed.certificate).not.toBe(first.certificate)
    expect(tlsPublicKeyPin(renamed.certificate)).toBe(tlsPublicKeyPin(first.certificate))
  })

  it('keeps whether phones are let in across a restart, and says when it couldn’t', async () => {
    const profile = mkdtempSync(join(tmpdir(), 'althar-phones-'))
    await Effect.runPromise(keepSetting(profile, true))
    expect(await Effect.runPromise(savedSetting(profile))).toBe(true)
    await Effect.runPromise(keepSetting(profile, false))
    expect(await Effect.runPromise(savedSetting(profile))).toBe(false)
    const gone = join(profile, 'missing', 'deeper')
    const refused = await Effect.runPromise(Effect.flip(keepSetting(gone, false)))
    expect(refused.reason).toBe('PhonesCantReach')
  })

  effect.effect('makes its certificate again from the same key months before it ends, and not before', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-phones-'))
      yield* TestClock.setTime(Date.parse('2026-01-05T09:00:00Z'))
      const first = yield* tlsFor(profile, 'fedora.home.arpa')
      expect(endOf(first) - startOf(first)).toBeLessThanOrEqual(825 * DAY)
      // Signed by the home's own authority for clients, made with it and kept beside the key.
      const authority = new X509Certificate(first.authority?.certificate ?? '')
      expect(authority.ca).toBe(true)
      expect(authority.subject).toBe('CN=Althar workspace clients')
      expect(new X509Certificate(first.certificate).checkIssued(authority)).toBe(true)
      expect(new X509Certificate(first.certificate).verify(authority.publicKey)).toBe(true)
      // Four months and a day before it ends, it is kept.
      yield* TestClock.setTime(endOf(first) - 121 * DAY)
      expect((yield* tlsFor(profile, 'fedora.home.arpa')).certificate).toBe(first.certificate)
      // Within four months of its end, it is made again, from the same key, to run a full term from now.
      yield* TestClock.setTime(endOf(first) - 119 * DAY)
      const renewed = yield* tlsFor(profile, 'fedora.home.arpa')
      expect(renewed.certificate).not.toBe(first.certificate)
      expect(renewed.key).toBe(first.key)
      expect(tlsPublicKeyPin(renewed.certificate)).toBe(tlsPublicKeyPin(first.certificate))
      expect(endOf(renewed)).toBeGreaterThan(endOf(first) + 200 * DAY)
      // By the same authority, which a paired client took as its root.
      expect(renewed.authority).toEqual(first.authority)
      expect(new X509Certificate(renewed.certificate).verify(authority.publicKey)).toBe(true)
      // And it is what is kept, for the next start.
      expect((yield* tlsFor(profile, 'fedora.home.arpa')).certificate).toBe(renewed.certificate)
    }),
  )

  effect.effect('makes one self-signed into 2049 at a .local name and keeps it, and makes it again by its authority at any other', () =>
    Effect.gen(function* () {
      const now = Date.parse('2026-01-05T09:00:00Z')
      yield* TestClock.setTime(now)
      const made = yield* tlsFor(mkdtempSync(join(tmpdir(), 'althar-phones-')), 'studio-mac.local')
      // At a .local name, a new home's runs into 2049 too, for clients that trust it by its bytes, signed by itself.
      expect(new Date(endOf(made)).getUTCFullYear()).toBe(2049)
      expect(made.authority).toBeUndefined()
      const own = new X509Certificate(made.certificate)
      expect(own.issuer).toBe(own.subject)
      expect(own.verify(own.publicKey)).toBe(true)
      const publicKey = new X509Certificate(made.certificate).publicKey.export({ type: 'spki', format: 'der' })
      const certificate = issueCertificate({
        name: 'Althar on studio-mac.local',
        publicKey,
        use: { kind: 'server', hosts: ['studio-mac.local', 'localhost'] },
        selfKey: made.key,
        now,
        // As one made before they were short-lived: into 2049.
        until: new Date(now + 23 * 365 * DAY),
      })
      for (const [name, kept] of [
        ['studio-mac.local', true],
        ['fedora.home.arpa', false],
      ] as const) {
        const old: KeptTls = { name, certificate, key: made.key }
        expect(tlsDue(old, name, now)).toBe(!kept)
        const profile = mkdtempSync(join(tmpdir(), 'althar-phones-'))
        writeFileSync(join(profile, 'phones-tls.json'), JSON.stringify(old), { mode: 0o600 })
        const read = yield* tlsFor(profile, name)
        expect(read.certificate === certificate).toBe(kept)
        expect(read.key).toBe(made.key)
        expect(read.authority === undefined).toBe(kept)
      }
      // A short-lived certificate that signs itself, as one made before the home's authority, is made again by it too.
      const short = issueCertificate({
        name: 'Althar on fedora.home.arpa',
        publicKey,
        use: { kind: 'server', hosts: ['fedora.home.arpa', 'localhost'] },
        selfKey: made.key,
        now,
        until: new Date(now + 300 * DAY),
      })
      expect(tlsDue({ name: 'fedora.home.arpa', certificate: short, key: made.key }, 'fedora.home.arpa', now)).toBe(true)
    }),
  )

  /** Where phones reach the Mac, for this test, as the env var names it. */
  const phoneHost = (name: string) =>
    Effect.gen(function* () {
      const before = process.env.ALTHAR_PHONE_HOST
      process.env.ALTHAR_PHONE_HOST = name
      yield* Effect.addFinalizer(() =>
        Effect.sync(() => {
          if (before === undefined) delete process.env.ALTHAR_PHONE_HOST
          else process.env.ALTHAR_PHONE_HOST = before
        }),
      )
    })

  effect.effect('serves its listener the certificate made again while it runs, and takes it next time where it failed to', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-phones-'))
      yield* phoneHost('fedora.home.arpa')
      yield* TestClock.setTime(Date.parse('2026-01-05T09:00:00Z'))
      yield* keepSetting(profile, true)
      const listened: Array<{ origin: string; certificate: string; authority?: string }> = []
      const served: string[] = []
      let refusals = 1
      const host = {
        listenNetwork: (options: { origin: string; certificate: Buffer; authority?: Buffer }) =>
          Effect.sync(() => {
            listened.push({
              origin: options.origin,
              certificate: options.certificate.toString(),
              ...(options.authority === undefined ? {} : { authority: options.authority.toString() }),
            })
            return {
              port: 6769,
              useCertificate: (renewed: { certificate: Buffer }) =>
                refusals-- > 0 ? Effect.fail(new Error('refused')) : Effect.sync(() => void served.push(renewed.certificate.toString())),
            }
          }),
        phones: () => Effect.void,
      } as unknown as Host
      const tls = yield* phonesTls(profile)
      const relayed: string[] = []
      yield* tls.serving((current) => Effect.sync(() => void relayed.push(current.certificate)))
      yield* phonesIn(profile, host, tls)
      expect(listened.map((given) => given.origin)).toEqual(['https://fedora.home.arpa:6769'])
      // Its pairing codes carry the authority that signed it, as clients' root.
      expect(listened[0]?.authority).toBe((yield* tls.here).authority?.certificate)
      expect(listened[0]?.authority).toBeDefined()
      const first = listened[0]?.certificate ?? ''
      // Months on, within four of its end: the home's look, twice a day, makes it again. The listener fails to take it.
      yield* TestClock.setTime(Date.parse(new X509Certificate(first).validTo) - 100 * DAY)
      yield* Effect.promise(() => waitFor(() => relayed.length === 1 && refusals === 0))
      expect(served).toEqual([])
      const renewed = yield* tls.here
      expect(renewed.certificate).not.toBe(first)
      expect(tlsPublicKeyPin(renewed.certificate)).toBe(tlsPublicKeyPin(first))
      // The next look gives it again, and it takes it now; the one after finds it serving it already.
      yield* TestClock.adjust('12 hours')
      yield* Effect.promise(() => waitFor(() => served.length === 1 && relayed.length === 2))
      expect(served).toEqual([renewed.certificate])
      yield* TestClock.adjust('12 hours')
      yield* Effect.promise(() => waitFor(() => relayed.length === 3))
      expect(served).toHaveLength(1)
      expect(listened).toHaveLength(1)
    }).pipe(Effect.scoped),
  )

  effect.effect('keeps the listener shut where phones are let out as it opens again at a new name', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-phones-'))
      yield* phoneHost('fedora.home.arpa')
      yield* TestClock.setTime(Date.parse('2026-01-05T09:00:00Z'))
      yield* keepSetting(profile, true)
      const shutting = yield* Deferred.make<void>()
      let opened = 0
      let closed = 0
      let closing = false
      let change: ((on: boolean) => Effect.Effect<void, unknown>) | undefined
      const host = {
        listenNetwork: () =>
          Effect.gen(function* () {
            opened++
            // The first listener's shutdown waits, as a real one may on connections still open.
            const first = opened === 1
            yield* Effect.addFinalizer(() =>
              Effect.gen(function* () {
                if (first) {
                  closing = true
                  yield* Deferred.await(shutting)
                }
                closed++
              }),
            )
            return { port: 6769, useCertificate: () => Effect.void }
          }),
        phones: (given: (on: boolean) => Effect.Effect<void, unknown>) =>
          Effect.sync(() => {
            change = given
          }),
      } as unknown as Host
      const tls = yield* phonesTls(profile)
      yield* phonesIn(profile, host, tls)
      expect(opened).toBe(1)
      // The Mac renamed: the home's next look opens the listener again at the new name, and shutting the old one waits.
      process.env.ALTHAR_PHONE_HOST = 'office.home.arpa'
      yield* TestClock.adjust('12 hours')
      yield* Effect.promise(() => waitFor(() => closing))
      // The person lets phones out meanwhile.
      const off = yield* Effect.forkScoped(change?.(false) ?? Effect.void)
      yield* Deferred.succeed(shutting, undefined)
      yield* Fiber.join(off)
      expect(opened - closed).toBe(0)
      expect(yield* savedSetting(profile)).toBe(false)
    }).pipe(Effect.scoped),
  )

  effect.effect('opens the listener on a later look where it couldn’t open again at a new name', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-phones-'))
      yield* phoneHost('fedora.home.arpa')
      yield* TestClock.setTime(Date.parse('2026-01-05T09:00:00Z'))
      yield* keepSetting(profile, true)
      const origins: string[] = []
      let open = 0
      const host = {
        listenNetwork: (options: { origin: string }) =>
          Effect.gen(function* () {
            origins.push(options.origin)
            // Its port is taken the first time it opens again at the new name.
            if (origins.length === 2) return yield* Effect.fail(new Error('taken'))
            open++
            yield* Effect.addFinalizer(() => Effect.sync(() => void open--))
            return { port: 6769, useCertificate: () => Effect.void }
          }),
        phones: () => Effect.void,
      } as unknown as Host
      const tls = yield* phonesTls(profile)
      yield* phonesIn(profile, host, tls)
      process.env.ALTHAR_PHONE_HOST = 'office.home.arpa'
      yield* TestClock.adjust('12 hours')
      yield* Effect.promise(() => waitFor(() => origins.length === 2))
      expect(open).toBe(0)
      // Phones are still let in: the next look opens it.
      yield* TestClock.adjust('12 hours')
      yield* Effect.promise(() => waitFor(() => origins.length === 3 && open === 1))
      expect(origins).toEqual(['https://fedora.home.arpa:6769', 'https://office.home.arpa:6769', 'https://office.home.arpa:6769'])
      expect(yield* savedSetting(profile)).toBe(true)
    }).pipe(Effect.scoped),
  )

  /** A pairing code made of what the listener is given, as the home makes one: the decoder is what a client checks. */
  const codeOf = (kept: KeptTls) => {
    const given = served(kept)
    const der = (pem: Buffer) => new X509Certificate(pem).raw.toString('base64url')
    return encodePairingCode({
      protocol: 1,
      workspaceId: `home_${'1'.repeat(32)}`,
      apiVersion: API_VERSION,
      origin: `https://${kept.name}:6769`,
      tlsKeyPin: tlsPublicKeyPin(given.certificate),
      tlsCertificate: der(given.certificate),
      ...(given.authority === undefined ? {} : { tlsAuthority: der(given.authority) }),
      token: 'A'.repeat(43),
      expiresAt: Date.now() + 60_000,
    })
  }

  it('signs a .local certificate into 2049 by the authority an earlier name made, and codes carry it only beside one it signed', async () => {
    const profile = mkdtempSync(join(tmpdir(), 'althar-phones-'))
    const away = await Effect.runPromise(tlsFor(profile, 'fedora.home.arpa'))
    const home = await Effect.runPromise(tlsFor(profile, 'studio-mac.local'))
    expect(home.authority).toEqual(away.authority)
    const certificate = new X509Certificate(home.certificate)
    expect(certificate.verify(new X509Certificate(away.authority?.certificate ?? '').publicKey)).toBe(true)
    // As long as a .local home's always was, naming the earlier name too.
    expect(endOf(home) - startOf(home)).toBeGreaterThan(825 * DAY)
    expect(certificate.checkHost('fedora.home.arpa')).toBe('fedora.home.arpa')
    const code = decodePairingCode(codeOf(home))
    expect(code.tlsAuthority).toBe(decodePairingCode(codeOf(away)).tlsAuthority)
    expect(code.tlsKeyPin).toBe(tlsPublicKeyPin(away.certificate))
    // A self-signed one kept beside an authority (as an earlier build made it) is served, and its codes made, without it.
    const own = issueCertificate({
      name: 'Althar on studio-mac.local',
      publicKey: certificate.publicKey.export({ type: 'spki', format: 'der' }),
      use: { kind: 'server', hosts: ['studio-mac.local', 'localhost'] },
      selfKey: home.key,
      now: Date.now(),
    })
    const kept: KeptTls = { ...home, certificate: own }
    expect(served(kept).authority).toBeUndefined()
    expect(decodePairingCode(codeOf(kept)).tlsAuthority).toBeUndefined()
  })

  /** A home serving a kept certificate on this computer, reached through a relay's name as a client paired by `code` would. */
  const serving = (kept: KeptTls) =>
    Effect.gen(function* () {
      const server = createServer({ cert: kept.certificate, key: kept.key, minVersion: 'TLSv1.2' }, (_request, response) => {
        response.writeHead(200, { 'content-type': 'application/json' })
        response.end('{"ok":true}')
      })
      yield* Effect.promise(() => new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve)))
      yield* Effect.addFinalizer(() => Effect.sync(() => void server.close()))
      const address = server.address()
      if (address === null || typeof address === 'string') throw new Error('No port')
      const relayed = 'https://h1234.relay.example'
      // Checked for `workspaceName`, the host it was paired at.
      return (code: Parameters<typeof workspaceHttpsAgent>[1], workspaceName: string) =>
        Effect.flatMap(workspaceHttpsAgent(relayed, code, { host: '127.0.0.1', port: address.port, workspaceName }), (agent) =>
          httpsJson(relayed, '/v1/info', agent),
        )
    })

  for (const next of ['office.home.arpa', 'studio-mac.local'])
    effect.live(`still verifies, for a client paired at its old name, through the relay after the home is renamed ${next}`, () =>
      Effect.scoped(
        Effect.gen(function* () {
          const profile = mkdtempSync(join(tmpdir(), 'althar-phones-'))
          const first = yield* tlsFor(profile, 'fedora.home.arpa')
          const paired = decodePairingCode(codeOf(first))
          const renamed = yield* tlsFor(profile, next)
          expect(renamed.names).toEqual(['fedora.home.arpa'])
          const certificate = new X509Certificate(renamed.certificate)
          expect(certificate.checkHost(next)).toBe(next)
          expect(certificate.checkHost('fedora.home.arpa')).toBe('fedora.home.arpa')
          const reaches = yield* serving(renamed)
          expect(yield* reaches(paired, 'fedora.home.arpa')).toEqual({ ok: true })
          // A client paired at the new name now, and one that trusts its certificate by its bytes, as one released before does.
          const fresh = decodePairingCode(codeOf(renamed))
          expect(yield* reaches(fresh, next)).toEqual({ ok: true })
          const byBytes = { tlsKeyPin: fresh.tlsKeyPin, tlsCertificate: fresh.tlsCertificate }
          expect(yield* reaches(byBytes, next)).toEqual({ ok: true })
          // A name the home was never made for is still turned away.
          yield* Effect.flip(reaches(paired, 'elsewhere.home.arpa'))
        }),
      ),
    )
})

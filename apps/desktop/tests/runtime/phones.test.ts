import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { writeFileSync } from 'node:fs'
import { X509Certificate } from 'node:crypto'

import { it as effect } from '@effect/vitest'
import { waitFor } from '@althar/testing'
import type { Host } from '@althar/runtime/host'
import { issueCertificate, tlsPublicKeyPin } from '@althar/transport-node'
import { Effect } from 'effect'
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
      // And it is what is kept, for the next start.
      expect((yield* tlsFor(profile, 'fedora.home.arpa')).certificate).toBe(renewed.certificate)
    }),
  )

  effect.effect('makes one into 2049 again at a name that isn’t .local, and keeps it at a .local name', () =>
    Effect.gen(function* () {
      const now = Date.parse('2026-01-05T09:00:00Z')
      yield* TestClock.setTime(now)
      const made = yield* tlsFor(mkdtempSync(join(tmpdir(), 'althar-phones-')), 'studio-mac.local')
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
      }
    }),
  )

  effect.effect('serves its listener the certificate made again while it runs, from the same key', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-phones-'))
      const before = process.env.ALTHAR_PHONE_HOST
      process.env.ALTHAR_PHONE_HOST = 'fedora.home.arpa'
      yield* Effect.addFinalizer(() =>
        Effect.sync(() => {
          if (before === undefined) delete process.env.ALTHAR_PHONE_HOST
          else process.env.ALTHAR_PHONE_HOST = before
        }),
      )
      yield* TestClock.setTime(Date.parse('2026-01-05T09:00:00Z'))
      yield* keepSetting(profile, true)
      const listened: Array<{ origin: string; certificate: string }> = []
      const served: string[] = []
      const host = {
        listenNetwork: (options: { origin: string; certificate: Buffer }) =>
          Effect.sync(() => {
            listened.push({ origin: options.origin, certificate: options.certificate.toString() })
            return {
              port: 6769,
              useCertificate: (renewed: { certificate: Buffer }) => Effect.sync(() => void served.push(renewed.certificate.toString())),
            }
          }),
        phones: () => Effect.void,
      } as unknown as Host
      const tls = yield* phonesTls(profile)
      const relayed: string[] = []
      yield* tls.renewed((renewed) => Effect.sync(() => void relayed.push(renewed.certificate)))
      yield* phonesIn(profile, host, tls)
      expect(listened.map((given) => given.origin)).toEqual(['https://fedora.home.arpa:6769'])
      const first = listened[0]?.certificate ?? ''
      // Months on, within four of its end: the home's look, twice a day, makes it again and serves it at once.
      yield* TestClock.setTime(Date.parse(new X509Certificate(first).validTo) - 100 * DAY)
      yield* Effect.promise(() => waitFor(() => served.length === 1 && relayed.length === 1))
      const renewed = yield* tls.here
      expect(renewed.certificate).not.toBe(first)
      expect(tlsPublicKeyPin(renewed.certificate)).toBe(tlsPublicKeyPin(first))
      expect(served).toEqual([renewed.certificate])
      expect(relayed).toEqual([renewed.certificate])
      // Looked at again, with nothing due, nothing more is told.
      yield* TestClock.adjust('12 hours')
      yield* tls.here
      expect(served).toHaveLength(1)
    }).pipe(Effect.scoped),
  )
})

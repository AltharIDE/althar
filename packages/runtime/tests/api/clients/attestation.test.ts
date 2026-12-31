import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'

import { assert, describe, it } from '@effect/vitest'
import { Context, Effect, Layer } from 'effect'
import { TestClock } from 'effect/testing'

import { chainOf, googleRoots } from '../../../src/api/clients/androidAttestation'
import { appleRoot, verifyAppAttest } from '../../../src/api/clients/appAttest'
import { type AttestationInput, type AttestationOptions, AttestationVerifier } from '../../../src/api/clients/attestation'
import { settle } from '../../support/support'
import { androidChain, appAttestation, approvalKey, clientDataOf, type Described, NOW, root, SIGNER } from '@althar/testing/attestations'

/*
 * What a phone's attestation proves of its approval key (ADR-119): Android's key attestation to Google's roots, and
 * Apple's App Attest to Apple's, each checked here against roots the test makes and pins in their place, and each way
 * one is refused. Then genuine ones, made by phones and published, against the real roots.
 */

const testRoot = root('Test attestation root')
const testAppleRoot = root('Test App Attestation Root')

/** Verifies one attestation as a workspace would at `at`, with the roots it pins. */
const verifyingAs = (input: AttestationInput, options: AttestationOptions, at = NOW) =>
  Effect.scoped(
    Effect.gen(function* () {
      yield* TestClock.setTime(at)
      return yield* (yield* AttestationVerifier).verify(input)
    }).pipe(Effect.provide(AttestationVerifier.phones(options))),
  )
/** The same, with the test's roots pinned unless said. */
const verifying = (input: AttestationInput, options: AttestationOptions = {}, at = NOW) =>
  verifyingAs(input, { roots: { android: [testRoot.der], apple: testAppleRoot.der }, ...options }, at)
const refusal = <A, R>(effect: Effect.Effect<A, { readonly why: string }, R>) => Effect.map(Effect.flip(effect), (error) => error.why)

/** An Android enrollment: a new key, its nonce, and its chain as the phone's Keystore would make it, each part said otherwise. */
const android = (described: Partial<Described> = {}, chain: Partial<Parameters<typeof androidChain>[0]> = {}) => {
  const key = approvalKey()
  const nonce = Buffer.from(Array.from({ length: 32 }, (_, i) => i))
  const made = androidChain({ key: key.publicKey, described: { challenge: nonce, ...described }, root: testRoot, ...chain })
  const input: AttestationInput = {
    platform: 'android',
    attestation: made.chain,
    publicKey: key.base64url,
    nonce: nonce.toString('base64url'),
  }
  return { input, made }
}

/** An iPhone enrollment: a new key, its nonce, and App Attest's attestation over both, each part said otherwise. */
const ios = (attesting: Partial<Parameters<typeof appAttestation>[0]> = {}) => {
  const key = approvalKey()
  const nonce = Buffer.from(Array.from({ length: 32 }, (_, i) => 255 - i)).toString('base64url')
  const { attestation } = appAttestation({ clientDataHash: clientDataOf(key.base64url, nonce), root: testAppleRoot, ...attesting })
  const input: AttestationInput = { platform: 'ios', attestation, publicKey: key.base64url, nonce, unlock: 'biometric' }
  return input
}

describe("Android's key attestation", () => {
  it.effect('takes a StrongBox key a face or finger unlocks for each signature, made by Althar’s app on a locked phone', () =>
    Effect.gen(function* () {
      const attested = yield* verifying(android().input)
      assert.strictEqual(attested.protection, 'strongbox')
      assert.strictEqual(attested.unlock, 'biometric')
      assert.deepInclude(attested.summary, {
        platform: 'android',
        provisioning: 'remote',
        package: 'dev.althar.mobile',
        revocationsReadAt: null,
      })
    }),
  )

  it.effect('takes a TEE key the screen lock unlocks, as one the passcode does', () =>
    Effect.gen(function* () {
      const attested = yield* verifying(android({ securityLevel: 1, authType: 1 }).input)
      assert.strictEqual(attested.protection, 'tee')
      assert.strictEqual(attested.unlock, 'passcode')
      // A key a face, finger or the screen lock unlocks is as strong as the screen lock.
      assert.strictEqual((yield* verifying(android({ authType: 3 }).input)).unlock, 'passcode')
    }),
  )

  it.effect('takes a chain its phone’s maker provisioned past its dates, and refuses an expired one Google provisioned', () =>
    Effect.gen(function* () {
      const factory = yield* verifying(android({}, { factory: true, authorityUntil: NOW - 1000 }).input)
      assert.strictEqual(factory.summary['provisioning'], 'factory')
      assert.strictEqual(yield* refusal(verifying(android({}, { authorityUntil: NOW - 1000 }).input)), 'invalid')
    }),
  )

  it.effect('takes only the Android app signed with a certificate it pins, where it pins one', () =>
    Effect.gen(function* () {
      const signed = {
        androidSigners: [
          SIGNER.toString('hex')
            .toUpperCase()
            .replace(/(..)(?=.)/g, '$1:'),
        ],
      }
      assert.strictEqual((yield* verifying(android().input, signed)).protection, 'strongbox')
      const other = { androidSigners: [createHash('sha256').update('another').digest('hex')] }
      assert.strictEqual(yield* refusal(verifying(android().input, other)), 'invalid')
    }),
  )

  it.effect('refuses a chain that doesn’t verify, or proves something else', () =>
    Effect.gen(function* () {
      const refused = (made: ReturnType<typeof android>) => refusal(verifying(made.input))
      // Another root's: Google's own aren't pinned here, the test's are.
      assert.strictEqual(yield* refused(android({}, { root: root('Another root') })), 'invalid')
      assert.strictEqual(yield* refusal(verifying(android().input, { roots: {} })), 'invalid')
      assert.strictEqual(yield* refused(android({}, { brokenAt: 'leaf' })), 'invalid')
      assert.strictEqual(yield* refused(android({}, { brokenAt: 'authority' })), 'invalid')
      assert.strictEqual(yield* refused(android({}, { describedAbove: true })), 'invalid')
      assert.strictEqual(yield* refused(android({ challenge: Buffer.alloc(32, 7) })), 'invalid')
      assert.strictEqual(yield* refused(android({ package: 'dev.someone.else' })), 'invalid')
      assert.strictEqual(yield* refused(android({ algorithm: 1 })), 'invalid')
      const { input } = android()
      assert.strictEqual(yield* refusal(verifying({ ...input, publicKey: approvalKey().base64url })), 'invalid')
      assert.strictEqual(
        yield* refusal(verifying({ ...input, attestation: [...input.attestation.slice(0, 2), 'AAAA', ...input.attestation.slice(3)] })),
        'invalid',
      )
      assert.strictEqual(yield* refusal(verifying({ ...input, attestation: input.attestation.slice(0, 2) })), 'invalid')
    }),
  )

  it.effect('refuses a key it doesn’t take: in software, imported, unlocked for a while or not at all, or on an unlocked phone', () =>
    Effect.gen(function* () {
      const weak = (described: Partial<Described>) => refusal(verifying(android(described).input))
      assert.strictEqual(yield* weak({ securityLevel: 0 }), 'weak')
      assert.strictEqual(yield* weak({ origin: 2 }), 'weak')
      assert.strictEqual(yield* weak({ noAuthRequired: true, authType: null }), 'weak')
      assert.strictEqual(yield* weak({ authType: null }), 'weak')
      assert.strictEqual(yield* weak({ authTimeout: 30 }), 'weak')
      assert.strictEqual(yield* weak({ bootState: 2 }), 'weak')
      assert.strictEqual(yield* weak({ deviceLocked: false }), 'weak')
    }),
  )

  it.effect('refuses a chain Google’s revocation list names, read when an enrollment begins, and never waits for it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(NOW)
        const first = android()
        const second = android()
        let answer: () => Promise<Response> = () => Promise.reject(new Error('offline'))
        const asked: Array<string> = []
        const fetch = (url: string) => {
          asked.push(url)
          return answer()
        }
        const verifier = Context.get(
          yield* Layer.build(AttestationVerifier.phones({ roots: { android: [testRoot.der] }, fetch })),
          AttestationVerifier,
        )
        const verify = (input: AttestationInput) => verifier.verify(input)
        const { freshen } = verifier
        // Offline: no list, and the key is taken all the same.
        yield* freshen
        yield* settle()
        assert.deepStrictEqual(asked, ['https://android.googleapis.com/attestation/status'])
        assert.strictEqual((yield* verify(first.input)).protection, 'strongbox')
        // Online, the list names the second chain's attestation key: its chain is refused, the first's still taken.
        answer = () =>
          Promise.resolve(
            Response.json(
              { entries: { [second.made.attestationKey.serial]: { status: 'REVOKED', reason: 'KEY_COMPROMISE' } } },
              { headers: { 'cache-control': 'public, max-age=86400' } },
            ),
          )
        yield* freshen
        yield* settle()
        assert.strictEqual(yield* refusal(verify(second.input)), 'invalid')
        const taken = yield* verify(first.input)
        assert.strictEqual(taken.summary['revocationsReadAt'], new Date(NOW).toISOString())
        // Read once a day, as its Cache-Control says.
        yield* freshen
        yield* settle()
        assert.strictEqual(asked.length, 2)
      }),
    ),
  )
})

describe("Apple's App Attest", () => {
  it.effect('takes Althar’s app from the App Store, attesting this key and enrollment, as the app says it unlocks', () =>
    Effect.gen(function* () {
      const attested = yield* verifying(ios())
      assert.strictEqual(attested.protection, 'secure_enclave')
      assert.strictEqual(attested.unlock, 'biometric')
      assert.deepInclude(attested.summary, { platform: 'ios', appAttest: 'production', keyAttested: false })
      // Where the app says nothing of what unlocks the key, it is taken as the passcode.
      const { unlock: _, ...unsaid } = ios()
      assert.strictEqual((yield* verifying(unsaid)).unlock, 'passcode')
    }),
  )

  it.effect('takes a development build only where the workspace runs as development', () =>
    Effect.gen(function* () {
      assert.strictEqual(yield* refusal(verifying(ios({ aaguid: 'development' }))), 'weak')
      const attested = yield* verifying(ios({ aaguid: 'development' }), { development: true })
      assert.strictEqual(attested.summary['appAttest'], 'development')
    }),
  )

  it.effect('refuses an attestation that doesn’t verify, or is of another app, key or enrollment', () =>
    Effect.gen(function* () {
      const refused = (input: AttestationInput, options?: AttestationOptions) => refusal(verifying(input, options))
      assert.strictEqual(yield* refused(ios({ root: root('Another root') })), 'invalid')
      assert.strictEqual(yield* refused(ios(), { roots: { android: [testRoot.der] } }), 'invalid')
      assert.strictEqual(yield* refused(ios({ brokenAt: 'credential' })), 'invalid')
      assert.strictEqual(yield* refused(ios({ appId: '59A9XM7G7P.dev.someone.else' })), 'invalid')
      assert.strictEqual(yield* refused(ios({ counter: 1 })), 'invalid')
      assert.strictEqual(yield* refused(ios({ keyId: Buffer.alloc(32, 1) })), 'invalid')
      // Attested over another key, or another enrollment: the nonce isn't this one's.
      assert.strictEqual(yield* refused({ ...ios(), publicKey: approvalKey().base64url }), 'invalid')
      assert.strictEqual(yield* refused({ ...ios(), nonce: Buffer.alloc(32, 9).toString('base64url') }), 'invalid')
      // Past the credential's dates.
      assert.strictEqual(yield* refusal(verifying(ios(), {}, NOW + 3 * 24 * 60 * 60_000)), 'invalid')
      const input = ios()
      assert.strictEqual(yield* refused({ ...input, attestation: [input.attestation[0]!] }), 'invalid')
      assert.strictEqual(yield* refused({ ...input, attestation: [input.attestation[0]!, 'oA'] }), 'invalid')
    }),
  )
})

/*
 * Genuine attestations, made by phones and published, against the roots the workspace pins. From Google's key
 * attestation verifier's test data (github.com/android/keyattestation, testdata/frankel/sdk37/TEE_EC_2026.pem and
 * testdata/walleye/sdk27/TEE_EC_NONE.pem, Apache 2.0), and an App Attest attestation from github.com/bas-d/appattest
 * (attestation/attestation_test.go, BSD 3-Clause). Their keys need no unlock and were made by other apps, so the
 * workspace takes none of them: each is read through, and refused for that.
 */
const fixture = (file: string) => readFileSync(new URL(`../../support/fixtures/attestations/${file}`, import.meta.url), 'utf8')
const chainIn = (pem: string) =>
  (pem.match(/-----BEGIN CERTIFICATE-----[\s\S]*?-----END CERTIFICATE-----/g) ?? []).map((one) =>
    Buffer.from(one.replace(/-----[A-Z ]+-----|\s/g, ''), 'base64').toString('base64url'),
  )

describe('genuine attestations', () => {
  it.effect(
    'read a phone’s chain Google provisioned, to its ECDSA root, and a Pixel 2’s its maker did, to its RSA root, past its dates',
    () =>
      Effect.gen(function* () {
        for (const [file, at, challenge] of [
          ['provisionedChain.pem', Date.UTC(2026, 10, 15), '146aaf16-7814-4e44-acdb-e5d652a7b602'],
          ['factoryChain.pem', NOW, '912895e0-3e19-4327-a0fb-91e2f3f46cdb'],
        ] as const) {
          const chain = chainIn(fixture(file))
          const read = chainOf(chain, googleRoots, at)
          assert.isFalse('refused' in read, file)
          if ('refused' in read) continue
          assert.strictEqual(Buffer.from(read.description.attestationChallenge).toString(), challenge)
          assert.strictEqual(read.description.attestationSecurityLevel, 1)
          // Through the verifier: Google's chain, read through to a key that needs no unlock, so not one it takes.
          const input: AttestationInput = {
            platform: 'android',
            attestation: chain,
            publicKey: Buffer.from(read.certificates[0]!.publicKey).toString('base64url'),
            nonce: Buffer.from(challenge).toString('base64url'),
          }
          const theirs = { androidPackage: 'com.google.android.attestation' }
          assert.strictEqual(yield* refusal(verifyingAs(input, theirs, at)), 'weak')
          // Nor Althar's app; and not to a root it pins where it pins others.
          assert.strictEqual(yield* refusal(verifyingAs(input, {}, at)), 'invalid')
          assert.strictEqual(yield* refusal(verifying(input, theirs, at)), 'invalid')
        }
        // Google's provisioned chains are kept to their dates.
        assert.isTrue('refused' in chainOf(chainIn(fixture('provisionedChain.pem')), googleRoots, NOW))
      }),
  )

  it('reads an App Attest attestation to Apple’s root, from a development build', () => {
    const sample = JSON.parse(fixture('appAttest.json')) as { attestationObject: string; keyID: string; clientData: string }
    const given = {
      keyId: Buffer.from(sample.keyID, 'base64'),
      object: Buffer.from(sample.attestationObject, 'base64url'),
      clientDataHash: createHash('sha256').update(Buffer.from(sample.clientData, 'base64url')).digest(),
      now: Date.UTC(2021, 3, 14, 9, 55, 20),
    }
    const expected = { appId: '35MFYY2JY5.co.chiff.attestation-test', development: true, root: appleRoot }
    assert.deepInclude(verifyAppAttest(given, expected), { environment: 'development' })
    assert.deepInclude(verifyAppAttest(given, { ...expected, development: false }), { refused: 'weak' })
    assert.deepInclude(verifyAppAttest(given, { ...expected, appId: '59A9XM7G7P.dev.althar.mobile' }), { refused: 'invalid' })
    assert.deepInclude(verifyAppAttest(given, { ...expected, root: testAppleRoot.der }), { refused: 'invalid' })
    assert.deepInclude(verifyAppAttest({ ...given, now: NOW }, expected), { refused: 'invalid' })
  })
})

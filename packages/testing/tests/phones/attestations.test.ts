import { X509Certificate } from 'node:crypto'

import { assert, describe, it } from 'vitest'

import { androidChain, appAttestation, approvalKey, clientDataOf, NOW, root } from '../../src/phones/attestations'

/** What a phone's keystore proves of its key, made for the runtimes' tests: certificates any reader takes, or broken where asked. */
const certificates = (chain: ReadonlyArray<string>) => chain.map((one) => new X509Certificate(Buffer.from(one, 'base64url')))
const holds = (chain: ReadonlyArray<X509Certificate>) =>
  chain.slice(0, -1).map((certificate, at) => certificate.verify(chain[at + 1]!.publicKey))

describe('attestations made for a test', () => {
  const key = approvalKey()
  const challenge = Buffer.alloc(32, 7)
  const top = root('A made-up root')

  it('are a chain from the key to the root, each certificate signed by the next', () => {
    const { chain } = androidChain({ key: key.publicKey, described: { challenge }, root: top })
    const read = certificates(chain)
    assert.deepStrictEqual(holds(read), [true, true, true])
    assert.deepStrictEqual(read[0]?.publicKey.export({ format: 'der', type: 'spki' }), key.publicKey)
    assert.isAbove(Date.parse(read[1]!.validTo), NOW)
  })

  it('are broken where a test asks, and dated from when it says', () => {
    const made = (options: object) =>
      certificates(androidChain({ key: key.publicKey, described: { challenge }, root: top, ...options }).chain)
    assert.deepStrictEqual(holds(made({ brokenAt: 'leaf' })), [false, true, true])
    assert.deepStrictEqual(holds(made({ brokenAt: 'authority', describedAbove: true })), [true, true, false])
    const at = Date.UTC(2020, 0, 1)
    const factory = made({ at, factory: true, authorityUntil: at })
    assert.isBelow(Date.parse(factory[1]!.validTo), at)
    assert.strictEqual(Date.parse(factory[2]!.validTo), at)
  })

  it('are an App Attest key’s id and its object, over what the app asked', () => {
    const clientDataHash = clientDataOf(key.base64url, challenge.toString('base64url'))
    for (const aaguid of ['production', 'development'] as const) {
      const { attestation } = appAttestation({ clientDataHash, root: top, aaguid, counter: 1, brokenAt: 'credential' })
      const [keyId = '', object = ''] = attestation
      assert.lengthOf(Buffer.from(keyId, 'base64url'), 32)
      assert.include(Buffer.from(object, 'base64url').toString('latin1'), aaguid === 'production' ? 'appattest\0' : 'appattestdevelop')
    }
  })
})

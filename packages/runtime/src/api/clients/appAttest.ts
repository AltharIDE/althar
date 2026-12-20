import { createHash } from 'node:crypto'

import { type Cbor, mapOf, readCbor } from '../../kit/encoding/cbor'
import { childrenOf, DerError, octetsOf, sequenceOf } from '../../kit/encoding/der'
import { certificateOf, extensionOf, publicKeyOf, sameBytes, signedWith } from '../../kit/encoding/x509'

/*
 * Apple's App Attest attestation of the app that enrolls an approval key on an iPhone (ADR-119), checked as Apple's
 * "Validating apps that connect to your server" says: the attestation object's certificates to Apple's App Attestation
 * root, its nonce over what the app was asked to attest, the App Attest key's id, Althar's App ID, a counter at zero, and
 * whether it was made by a build from the App Store or a development one.
 *
 * What it proves is narrower than Android's chain: that a genuine copy of Althar's app, on a genuine Apple device, asked
 * for this enrollment and named this approval key. App Attest's key is its own, not the approval key, and iOS attests
 * nothing of a Secure Enclave key's storage or access control: that the approval key is in the Secure Enclave, and what
 * unlocks it, is the app's word.
 */

/**
 * Apple's App Attestation Root CA, pinned: from https://www.apple.com/certificateauthority/Apple_App_Attestation_Root_CA.pem
 * (Apple PKI, www.apple.com/certificateauthority), read on 20 Dec 2026; P-384, valid from 2020 to 2045.
 */
const APPLE_ROOT = `MIICITCCAaegAwIBAgIQC/O+DvHN0uD7jG5yH2IXmDAKBggqhkjOPQQDAzBSMSYwJAYDVQQDDB1BcHBsZSBBcHAgQXR0ZXN0YXRpb24gUm9vdCBDQTETMBEGA1UECgwK
QXBwbGUgSW5jLjETMBEGA1UECAwKQ2FsaWZvcm5pYTAeFw0yMDAzMTgxODMyNTNaFw00NTAzMTUwMDAwMDBaMFIxJjAkBgNVBAMMHUFwcGxlIEFwcCBBdHRlc3RhdGlv
biBSb290IENBMRMwEQYDVQQKDApBcHBsZSBJbmMuMRMwEQYDVQQIDApDYWxpZm9ybmlhMHYwEAYHKoZIzj0CAQYFK4EEACIDYgAERTHhmLW07ATaFQIEVwTtT4dyctdh
NbJhFs/Ii2FdCgAHGbpphY3+d8qjuDngIN3WVhQUBHAoMeQ/cLiP1sOUtgjqK9auYen1mMEvRq9Sk3Jm5X8U62H+xTD3FE9TgS41o0IwQDAPBgNVHRMBAf8EBTADAQH/
MB0GA1UdDgQWBBSskRBTM72+aEH/pwyp5frq5eWKoTAOBgNVHQ8BAf8EBAMCAQYwCgYIKoZIzj0EAwMDaAAwZQIwQgFGnByvsiVbpTKwSga0kP0e8EeDS4+sQmTvb7vn
53O5+FRXgeLhpJ06ysC5PrOyAjEAp5U4xDgEgllF7En3VcE3iexZZtKeYnpqtijVoyFraWVIyd/dganmrduC1bmTBGwD`

/** The root a credential's chain must end in: Apple's, unless a test pins its own (its DER). */
export const appleRoot: Uint8Array = Buffer.from(APPLE_ROOT.replace(/\s/g, ''), 'base64')

/** The credential certificate's extension that holds the attestation's nonce. */
const NONCE = '1.2.840.113635.100.8.2'
/** Who made the attestation: App Attest in production, padded to 16 bytes, or in development. */
const PRODUCTION = Buffer.concat([Buffer.from('appattest', 'ascii'), Buffer.alloc(7)])
const DEVELOPMENT = Buffer.from('appattestdevelop', 'ascii')

const sha256 = (...parts: ReadonlyArray<Uint8Array>) => {
  const hash = createHash('sha256')
  for (const part of parts) hash.update(part)
  return new Uint8Array(hash.digest())
}

/**
 * What the app has App Attest attest over when it enrolls an approval key, its client data hash: SHA-256 of the key's
 * SubjectPublicKeyInfo (DER) and then the enrollment's nonce, its bytes. So the attestation names this key and this
 * enrollment, as althar-mobile's `attestationHash` makes it.
 */
export const appAttestClientData = (publicKey: Uint8Array, nonce: Uint8Array): Uint8Array => sha256(publicKey, nonce)

/** Why an attestation isn't taken, and in what words a log says so. */
export interface AppAttestRefusal {
  readonly refused: 'invalid' | 'weak'
  readonly because: string
}

/** What the workspace expects: Althar's App ID (`<team>.<bundle id>`), whether a development build's is taken, and the root. */
export interface AppAttestExpected {
  readonly appId: string
  readonly development: boolean
  readonly root: Uint8Array
}

export interface AppAttested {
  readonly environment: 'production' | 'development'
  /** The credential certificate's serial number. */
  readonly serial: string
}

const bytesIn = (value: Cbor | undefined): Uint8Array => {
  if (!(value instanceof Uint8Array)) throw new DerError('Not bytes where bytes are')
  return value
}

/**
 * Checks an App Attest attestation (`object`, the CBOR the app was given) of the App Attest key `keyId` (its 32 bytes)
 * over `clientDataHash`: whose it is, or why it isn't taken. Fails with `DerError` or `CborError` where what the phone
 * sent doesn't read.
 */
export const verifyAppAttest = (
  given: { readonly keyId: Uint8Array; readonly object: Uint8Array; readonly clientDataHash: Uint8Array; readonly now: number },
  expected: AppAttestExpected,
): AppAttested | AppAttestRefusal => {
  const object = mapOf(readCbor(given.object))
  if (object.get('fmt') !== 'apple-appattest') return { refused: 'invalid', because: 'Not an App Attest attestation' }
  const statement = mapOf(object.get('attStmt'))
  const x5c = statement.get('x5c')
  if (!Array.isArray(x5c) || x5c.length < 2 || x5c.length > 4) return { refused: 'invalid', because: 'No certificates' }
  const authData = bytesIn(object.get('authData'))
  // 1. The credential certificate, signed by each next one, the last by Apple's root; each in its dates.
  const certificates = [...x5c.map((one) => certificateOf(bytesIn(one))), certificateOf(expected.root)]
  for (let i = 0; i < certificates.length; i++) {
    const issuer = publicKeyOf(certificates[Math.min(i + 1, certificates.length - 1)]!.publicKey)
    if (issuer === undefined || !signedWith(certificates[i]!, issuer)) return { refused: 'invalid', because: 'The chain is broken' }
    if (given.now < certificates[i]!.notBefore || given.now > certificates[i]!.notAfter)
      return { refused: 'invalid', because: 'A certificate of the chain is out of its dates' }
  }
  const credential = certificates[0]!
  // 2–4. Its nonce is SHA-256 of the authenticator data and then the client data hash.
  const extension = extensionOf(credential, NONCE)
  const [tagged, ...more] = extension === undefined ? [] : sequenceOf(extension)
  if (tagged === undefined || more.length > 0 || tagged.tagClass !== 2 || tagged.tag !== 1)
    return { refused: 'invalid', because: 'No nonce' }
  const [nonce] = childrenOf(tagged)
  if (!sameBytes(octetsOf(nonce), sha256(authData, given.clientDataHash)))
    return { refused: 'invalid', because: 'The nonce is another attestation’s' }
  // 5. The key's id is SHA-256 of the credential's public key, its EC point.
  if (!sameBytes(sha256(credential.keyBits), given.keyId)) return { refused: 'invalid', because: 'The attestation is of another key' }
  // The authenticator data: the App ID's hash, flags, a counter, who made it, and the key's id.
  if (authData.length < 55) return { refused: 'invalid', because: 'The authenticator data is too short' }
  const view = Buffer.from(authData)
  // 6. Althar's App ID.
  if (!sameBytes(view.subarray(0, 32), sha256(Buffer.from(expected.appId, 'utf8')))) return { refused: 'invalid', because: 'Another app' }
  // 7. A new key's counter is zero.
  if (view.readUInt32BE(33) !== 0) return { refused: 'invalid', because: 'The key has been used' }
  // 8. Made by App Attest in production, or in development where the workspace runs as development.
  const aaguid = view.subarray(37, 53)
  const environment = sameBytes(aaguid, PRODUCTION) ? 'production' : sameBytes(aaguid, DEVELOPMENT) ? 'development' : undefined
  if (environment === undefined) return { refused: 'invalid', because: 'Not made by App Attest' }
  if (environment === 'development' && !expected.development) return { refused: 'weak', because: 'A development build' }
  // 9. The credential's id is the key's.
  const length = view.readUInt16BE(53)
  if (authData.length < 55 + length || !sameBytes(view.subarray(55, 55 + length), given.keyId))
    return { refused: 'invalid', because: 'The credential is another key’s' }
  return { environment, serial: credential.serial }
}

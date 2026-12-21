import { createPublicKey, type KeyObject, verify } from 'node:crypto'

import { bigIntegerOf, bitsOf, booleanOf, type Der, DerError, explicitOf, octetsOf, oidOf, readDer, sequenceOf, setOf, timeOf } from './der'

/*
 * An X.509 certificate as a phone's attestation carries it (RFC 5280), read from its DER: what it says, and whether a
 * key signed it. Only what checking an attestation needs: no path building, policies or names beyond their attributes'
 * types. Node's own X509Certificate isn't used, so a phone's certificate that OpenSSL would read otherwise, or not at
 * all, reads here the one way, and a signature is checked over the very bytes it covers.
 */

export interface Certificate {
  /** The certificate's DER. */
  readonly bytes: Uint8Array
  /** Its serial number, as Google's revocation list keys it: lowercase hex, leading zeros dropped. */
  readonly serial: string
  readonly notBefore: number
  readonly notAfter: number
  /** The types of its subject's attributes, each an object identifier, such as 2.5.4.5 for a serial number. */
  readonly subjectAttributes: ReadonlySet<string>
  /** Its key's SubjectPublicKeyInfo, DER. */
  readonly publicKey: Uint8Array
  /** Its key's own bits, as the SubjectPublicKeyInfo's BIT STRING holds them: an EC key's point. */
  readonly keyBits: Uint8Array
  /** Its extensions, by object identifier: each one's value, the DER inside its OCTET STRING. */
  readonly extensions: ReadonlyMap<string, Uint8Array>
  /** The bytes it is signed over, how, and the signature. */
  readonly signed: { readonly tbs: Uint8Array; readonly algorithm: string; readonly signature: Uint8Array }
}

/** The signature algorithms a certificate here may be signed with: ECDSA and RSA's PKCS #1 v1.5, by their hash. */
const ALGORITHMS = new Map([
  ['1.2.840.10045.4.3.2', 'sha256'],
  ['1.2.840.10045.4.3.3', 'sha384'],
  ['1.2.840.10045.4.3.4', 'sha512'],
  ['1.2.840.113549.1.1.11', 'sha256'],
  ['1.2.840.113549.1.1.12', 'sha384'],
  ['1.2.840.113549.1.1.13', 'sha512'],
])

/** A certificate read from its DER; fails with `DerError` where it isn't one. */
export const certificateOf = (bytes: Uint8Array): Certificate => {
  const [tbs, algorithm, signature, ...rest] = sequenceOf(readDer(bytes))
  if (tbs === undefined || algorithm === undefined || rest.length > 0) throw new DerError('Not a certificate')
  const fields = sequenceOf(tbs)
  // Version 3 alone carries extensions, and every certificate an attestation needs has them.
  const [version, serial, inner, , validity, subject, spki, ...optional] = fields
  if (version === undefined || inner === undefined || Number(bigIntegerOf(explicitOf(version, 0))) !== 2)
    throw new DerError('Not a version 3 certificate')
  // What it says it is signed with, inside what is signed, is what it is signed with.
  if (!sameBytes(inner.bytes, algorithm.bytes)) throw new DerError('The signature algorithm differs from what was signed')
  const [notBefore, notAfter, ...after] = sequenceOf(validity)
  if (after.length > 0) throw new DerError('A validity of more than two times')
  const [keyAlgorithm, key, ...more] = sequenceOf(spki)
  if (spki === undefined || keyAlgorithm === undefined || more.length > 0) throw new DerError('Not a public key')
  const extensions = new Map<string, Uint8Array>()
  for (const field of optional) {
    if (field.tagClass !== 2) throw new DerError('A field of a certificate out of place')
    if (field.tag !== 3) continue
    for (const extension of sequenceOf(explicitOf(field, 3))) {
      const parts = sequenceOf(extension)
      const id = oidOf(parts[0])
      if (parts.length === 3) booleanOf(parts[1])
      else if (parts.length !== 2) throw new DerError('Not an extension')
      if (extensions.has(id)) throw new DerError('An extension comes twice')
      extensions.set(id, octetsOf(parts[parts.length - 1]))
    }
  }
  const subjectAttributes = new Set<string>()
  for (const relative of sequenceOf(subject))
    for (const attribute of setOf(relative)) subjectAttributes.add(oidOf(sequenceOf(attribute)[0]))
  const number = bigIntegerOf(serial)
  return {
    bytes,
    serial: number < 0n ? `-${(-number).toString(16)}` : number.toString(16),
    notBefore: timeOf(notBefore),
    notAfter: timeOf(notAfter),
    subjectAttributes,
    publicKey: spki.bytes,
    keyBits: bitsOf(key),
    extensions,
    signed: { tbs: tbs.bytes, algorithm: oidOf(sequenceOf(algorithm)[0]), signature: bitsOf(signature) },
  }
}

/** A key from its SubjectPublicKeyInfo, or none where it isn't one Node can use. */
export const publicKeyOf = (spki: Uint8Array): KeyObject | undefined => {
  try {
    return createPublicKey({ key: Buffer.from(spki), format: 'der', type: 'spki' })
  } catch {
    return undefined
  }
}

/** Whether `key` signed the certificate, with an algorithm read here: its issuer's key, or its own for a root. */
export const signedWith = (certificate: Certificate, key: KeyObject): boolean => {
  const hash = ALGORITHMS.get(certificate.signed.algorithm)
  if (hash === undefined) return false
  // An ECDSA signature is said only of an EC key, and RSA's only of an RSA key.
  const ecdsa = certificate.signed.algorithm.startsWith('1.2.840.10045.')
  if (key.asymmetricKeyType !== (ecdsa ? 'ec' : 'rsa')) return false
  try {
    return verify(hash, certificate.signed.tbs, ecdsa ? { key, dsaEncoding: 'der' } : key, certificate.signed.signature)
  } catch {
    return false
  }
}

export const sameBytes = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((byte, i) => byte === b[i])

/** The element an extension's value holds, read. */
export const extensionOf = (certificate: Certificate, id: string): Der | undefined => {
  const value = certificate.extensions.get(id)
  return value === undefined ? undefined : readDer(value)
}

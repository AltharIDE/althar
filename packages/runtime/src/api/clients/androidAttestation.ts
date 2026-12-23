import {
  booleanOf,
  childrenOf,
  type Der,
  DerError,
  ENUMERATED,
  expect,
  integerOf,
  NULL,
  octetsOf,
  readDer,
  sequenceOf,
  setOf,
} from '../../kit/encoding/der'
import { type Certificate, certificateOf, extensionOf, publicKeyOf, sameBytes, signedWith } from '../../kit/encoding/x509'
import type { Attested } from './attestation'

/*
 * Android's key attestation of a phone's approval key (ADR-119), checked as Google's guide says
 * (developer.android.com/privacy-and-security/security-key-attestation): the chain the Keystore gave with the key, leaf
 * first, each certificate signed by the next, the last one Google's root; then what the leaf's KeyDescription says of the
 * key, read from what the secure hardware enforces. The workspace reads the key's policy from the chain, never from the
 * app: where it lives, that every signature needs the person's face, finger or screen lock, that it was made there for
 * this enrollment, by Althar's app, on a phone whose bootloader is locked and whose system verified.
 */

/**
 * Google's hardware attestation roots, pinned: their keys, as only the key is what a chain must end in. As listed on
 * 20 Dec 2026 under "Root certificates" in the guide above, and at https://android.googleapis.com/attestation/root.
 * The RSA root (subject serialNumber f92009e853b6b045, issued 2022) has the key of every RSA root Google has issued
 * since 2016, so chains to the older ones end in it too. The ECDSA P-384 root (Key Attestation CA1, 2025) signs newer
 * phones' chains. Google's third, an ML-DSA-87 root, signs chains of post-quantum keys alone, never a P-256 key's, so
 * it isn't one an approval key can end in.
 */
const GOOGLE_ROOTS = [
  `MIIFHDCCAwSgAwIBAgIJAPHBcqaZ6vUdMA0GCSqGSIb3DQEBCwUAMBsxGTAXBgNVBAUTEGY5MjAwOWU4NTNiNmIwNDUwHhcNMjIwMzIwMTgwNzQ4WhcNNDIwMzE1MTgw
NzQ4WjAbMRkwFwYDVQQFExBmOTIwMDllODUzYjZiMDQ1MIICIjANBgkqhkiG9w0BAQEFAAOCAg8AMIICCgKCAgEAr7bHgiuxpwHsK7Qui8xUFmOr75gvMsd/dTEDDJdS
Sxtf6An7xyqpRR90PL2abxM1dEqlXnf2tqw1Ne4Xwl5jlRfdnJLmN0pTy/4lj4/7tv0Sk3iiKkypnEUtR6WfMgH0QZfKHM1+di+y9TFRtv6y//0rb+T+W8a9nsNL/ggj
nar86461qO0rOs2cXjp3kOG1FEJ5MVmFmBGtnrKpa73XpXyTqRxB/M0n1n/W9nGqC4FSYa04T6N5RIZGBN2z2MT5IKGbFlbC8UrW0DxW7AYImQQcHtGl/m00QLVWutHQ
oVJYnFPlXTcHYvASLu+RhhsbDmxMgJJ0mcDpvsC4PjvB+TxywElgS70vE0XmLD+OJtvsBslHZvPBKCOdT0MS+tgSOIfga+z1Z1g7+DVagf7quvmag8jfPioyKvxnK/Eg
sTUVi2ghzq8wm27ud/mIM7AY2qEORR8Go3TVB4HzWQgpZrt3i5MIlCaY504LzSRiigHCzAPlHws+W0rB5N+er5/2pJKnfBSDiCiFAVtCLOZ7gLiMm0jhO2B6tUXHI/+M
RPjy02i59lINMRRev56GKtcd9qO/0kUJWdZTdA2XoS82ixPvZtXQpUpuL12ab+9EaDK8Z4RHJYYfCT3Q5vNAXaiWQ+8PTWm2QgBR/bkwSWc+NpUFgNPN9PvQi8WEg5Um
AGMCAwEAAaNjMGEwHQYDVR0OBBYEFDZh4QB8iAUJUYtEbEf/GkzJ6k8SMB8GA1UdIwQYMBaAFDZh4QB8iAUJUYtEbEf/GkzJ6k8SMA8GA1UdEwEB/wQFMAMBAf8wDgYD
VR0PAQH/BAQDAgIEMA0GCSqGSIb3DQEBCwUAA4ICAQB8cMqTllHc8U+qCrOlg3H7174lmaCsbo/bJ0C17JEgMLb4kvrqsXZs01U3mB/qABg/1t5Pd5AORHARs1hhqGIC
W/nKMav574f9rZN4PC2ZlufGXb7sIdJpGiO9ctRhiLuYuly10JccUZGEHpHSYM2GtkgYbZba6lsCPYAAP83cyDV+1aOkTf1RCp/lM0PKvmxYN10RYsK631jrleGdcdkx
oSK//mSQbgcWnmAEZrzHoF1/0gso1HZgIn0YLzVhLSA/iXCX4QT2h3J5z3znluKG1nv8NQdxei2DIIhASWfu804CA96cQKTTlaae2fweqXjdN1/v2nqOhngNyz1361mF
mr4XmaKH/ItTwOe72NI9ZcwS1lVaCvsIkTDCEXdm9rCNPAY10iTunIHFXRh+7KPzlHGewCq/8TOohBRn0/NNfh7uRslOSZ/xKbN9tMBtw37Z8d2vvnXq/YWdsm1+JLVw
n6yYD/yacNJBlwpddla8eaVMjsF6nBnIgQOf9zKSe06nSTqvgwUHosgOECZJZ1EuzbH4yswbt02tKtKEFhx+v+OTge/06V+jGsqTWLsfrOCNLuA8H++z+pUENmpqnnHo
vaI47gC+TNpkgYGkkBT6B/m/U01BuOBBTzhIlMEZq9qkDWuM2cA5kW5V3FJUcfHnw1IdYIg2Wxg7yHcQZemFQg==`,
  `MIICIjCCAaigAwIBAgIRAISp0Cl7DrWK5/8OgN52BgUwCgYIKoZIzj0EAwMwUjEcMBoGA1UEAwwTS2V5IEF0dGVzdGF0aW9uIENBMTEQMA4GA1UECwwHQW5kcm9pZDET
MBEGA1UECgwKR29vZ2xlIExMQzELMAkGA1UEBhMCVVMwHhcNMjUwNzE3MjIzMjE4WhcNMzUwNzE1MjIzMjE4WjBSMRwwGgYDVQQDDBNLZXkgQXR0ZXN0YXRpb24gQ0Ex
MRAwDgYDVQQLDAdBbmRyb2lkMRMwEQYDVQQKDApHb29nbGUgTExDMQswCQYDVQQGEwJVUzB2MBAGByqGSM49AgEGBSuBBAAiA2IABCPaI3FO3z5bBQo8cuiEas4HjqCt
G/mLFfRT0MsIssPBEEU5Cfbt6sH5yOAxqEi5QagpU1yX4HwnGb7OtBYpDTB57uH5Eczm34A5FNijV3s0/f0UPl7zbJcTx6xwqMIRq6NCMEAwDwYDVR0TAQH/BAUwAwEB
/zAOBgNVHQ8BAf8EBAMCAQYwHQYDVR0OBBYEFFIyuyz7RkOb3NaBqQ5lZuA0QepAMAoGCCqGSM49BAMDA2gAMGUCMETfjPO/HwqReR2CS7p0ZWoD/LHs6hDi422opifH
EUaYLxwGlT9SLdjkVpz0UUOR5wIxAIoGyxGKRHVTpqpGRFiJtQEOOTp/+s1GcxeYuR2zh/80lQyu9vAFCj6E4AXc+osmRg==`,
].map((base64) => Buffer.from(base64.replace(/\s/g, ''), 'base64'))

/** The keys a chain may end in: Google's roots', unless a test pins its own. */
export const googleRoots: ReadonlyArray<Uint8Array> = GOOGLE_ROOTS.map((root) => certificateOf(root).publicKey)

/** The KeyDescription extension, on the key's own certificate alone. */
const KEY_DESCRIPTION = '1.3.6.1.4.1.11129.2.1.17'
/** A subject's serial number attribute, which names a chain's certificates where the phone's maker provisioned them. */
const SERIAL_NUMBER = '2.5.4.5'

/** The tags of an authorization list read here (the guide's schema, and KeyMint's Tag.aidl). */
const TAG = {
  purpose: 1,
  algorithm: 2,
  keySize: 3,
  ecCurve: 10,
  noAuthRequired: 503,
  userAuthType: 504,
  authTimeout: 505,
  unlockedDeviceRequired: 509,
  origin: 702,
  rootOfTrust: 704,
  osVersion: 705,
  osPatchLevel: 706,
  attestationApplicationId: 709,
} as const

const SIGN = 2
const EC = 3
const P_256 = 1
const GENERATED = 0
/** HardwareAuthenticatorType's bits: the screen lock's PIN, pattern or password, and a class 3 face or finger. */
const PASSWORD = 1
const BIOMETRIC = 2
const VERIFIED = 0

/** Why a chain isn't taken, and in what words a log says so. */
export interface AndroidRefusal {
  readonly refused: 'invalid' | 'weak'
  readonly because: string
}

/** What the workspace expects of an approval key's attestation: Althar's app, signed as it is, and the roots it ends in. */
export interface AndroidExpected {
  /** The app's package name. */
  readonly package: string
  /** SHA-256 digests, lowercase hex, of a certificate that signs the app; any, where none is given. */
  readonly signers: ReadonlyArray<string>
  readonly roots: ReadonlyArray<Uint8Array>
}

/** What a chain proved, and the serial numbers of its certificates, which Google's revocation list is keyed by. */
export interface AndroidAttested extends Attested {
  readonly serials: ReadonlyArray<string>
}

/** One authorization list, its values by tag. */
type Authorizations = ReadonlyMap<number, Der>

const authorizationsOf = (der: Der | undefined): Authorizations => {
  const list = new Map<number, Der>()
  for (const entry of sequenceOf(der)) {
    // Each is `[tag] EXPLICIT`, and none comes twice: a second one could say otherwise of the same thing.
    if (entry.tagClass !== 2 || !entry.constructed) throw new DerError('An authorization that is not tagged')
    if (list.has(entry.tag)) throw new DerError('An authorization comes twice')
    const [inner, ...more] = childrenOf(entry)
    if (inner === undefined || more.length > 0) throw new DerError('An authorization of other than one value')
    list.set(entry.tag, inner)
  }
  return list
}

/** What a KeyDescription says, as read here. */
export interface KeyDescription {
  readonly attestationVersion: number
  /** 0 Software, 1 TrustedEnvironment, 2 StrongBox: where the attestation was made, and where the key lives. */
  readonly attestationSecurityLevel: number
  readonly keyMintVersion: number
  readonly keyMintSecurityLevel: number
  readonly attestationChallenge: Uint8Array
  readonly softwareEnforced: Authorizations
  readonly hardwareEnforced: Authorizations
}

export const keyDescriptionOf = (der: Der): KeyDescription => {
  // Its first eight fields, in every version since the first; a later one may add more after them.
  const [version, attestationLevel, keyMintVersion, keyMintLevel, challenge, , software, hardware] = sequenceOf(der)
  return {
    attestationVersion: integerOf(version),
    attestationSecurityLevel: integerOf(attestationLevel, ENUMERATED),
    keyMintVersion: integerOf(keyMintVersion),
    keyMintSecurityLevel: integerOf(keyMintLevel, ENUMERATED),
    attestationChallenge: octetsOf(challenge),
    softwareEnforced: authorizationsOf(software),
    hardwareEnforced: authorizationsOf(hardware),
  }
}

/** The app that asked for the key: its packages, and the digests of the certificates it is signed with. */
export const applicationOf = (der: Der): { readonly packages: ReadonlyArray<string>; readonly signers: ReadonlyArray<string> } => {
  const [packages, signatures] = sequenceOf(readDer(octetsOf(der)))
  return {
    packages: setOf(packages).map((info) => new TextDecoder('utf-8', { fatal: true }).decode(octetsOf(sequenceOf(info)[0]))),
    signers: setOf(signatures).map((digest) => Buffer.from(octetsOf(digest)).toString('hex')),
  }
}

/** Whether two SubjectPublicKeyInfos are one key, however each was written. */
const sameKey = (a: Uint8Array, b: Uint8Array) => {
  const [one, other] = [publicKeyOf(a), publicKeyOf(b)]
  return one !== undefined && other !== undefined && one.equals(other)
}
const integersOf = (der: Der | undefined) => (der === undefined ? [] : setOf(der).map((value) => integerOf(value)))
const has = (list: Authorizations, tag: number) => {
  const value = list.get(tag)
  if (value !== undefined) expect(value, NULL)
  return value !== undefined
}

/** A chain as the phone sent it: the certificates read, each signed by the next, the last ending in a root given. */
export const chainOf = (
  chain: ReadonlyArray<string>,
  roots: ReadonlyArray<Uint8Array>,
  now: number,
): { readonly certificates: ReadonlyArray<Certificate>; readonly description: KeyDescription } | AndroidRefusal => {
  // The key's, its attestation key's, at least one authority's, and the root.
  if (chain.length < 3) return { refused: 'invalid', because: 'The chain is too short' }
  const certificates = chain.map((one) => certificateOf(Buffer.from(one, 'base64url')))
  const root = certificates[certificates.length - 1]!
  const rootKey = publicKeyOf(root.publicKey)
  if (rootKey === undefined || !roots.some((pinned) => sameBytes(pinned, root.publicKey)) || !signedWith(root, rootKey))
    return { refused: 'invalid', because: 'The chain does not end in a root of Google’s' }
  for (let i = 0; i < certificates.length - 1; i++) {
    const issuer = publicKeyOf(certificates[i + 1]!.publicKey)
    if (issuer === undefined || !signedWith(certificates[i]!, issuer)) return { refused: 'invalid', because: 'The chain is broken' }
  }
  // The phone's maker provisioned it where the certificate under the root names a serial number; else Google did, over
  // the network (Remote Key Provisioning). A maker's can't be replaced on the phone, so Google trusts them past their
  // dates, unless revoked; a provisioned one's dates are short on purpose, and are kept to. The key's own certificate's
  // dates are the phone's to write, so they say nothing (as Google's own verifier reads them).
  const factory = certificates[certificates.length - 2]!.subjectAttributes.has(SERIAL_NUMBER)
  for (const certificate of certificates.slice(1, -1)) {
    if (now < certificate.notBefore) return { refused: 'invalid', because: 'A certificate of the chain is not valid yet' }
    if (now > certificate.notAfter && !factory) return { refused: 'invalid', because: 'A certificate of the chain has expired' }
  }
  // Only the first KeyDescription from the root down is the hardware's: one anywhere else is someone extending the chain.
  const [leaf, ...above] = certificates
  const extension = extensionOf(leaf!, KEY_DESCRIPTION)
  if (extension === undefined || above.some((certificate) => certificate.extensions.has(KEY_DESCRIPTION)))
    return { refused: 'invalid', because: 'The key’s certificate is not where its description is' }
  return { certificates, description: keyDescriptionOf(extension) }
}

/**
 * Checks a phone's chain for its approval key (`publicKey`, SPKI DER) made for an enrollment (`nonce`'s bytes, its
 * attestation challenge): what it proves of the key, or why it isn't taken. Throws where what the phone sent doesn't
 * read.
 */
export const verifyAndroidAttestation = (
  given: { readonly chain: ReadonlyArray<string>; readonly publicKey: Uint8Array; readonly nonce: Uint8Array; readonly now: number },
  expected: AndroidExpected,
): AndroidAttested | AndroidRefusal => {
  const read = chainOf(given.chain, expected.roots, given.now)
  if ('refused' in read) return read
  const { certificates, description } = read
  if (!sameKey(certificates[0]!.publicKey, given.publicKey)) return { refused: 'invalid', because: 'The chain attests another key' }
  if (!sameBytes(description.attestationChallenge, given.nonce))
    return { refused: 'invalid', because: 'The chain answers another enrollment' }
  const hardware = description.hardwareEnforced
  const software = description.softwareEnforced
  // The keystore names the app that asked for the key; the system, verified as it booted, vouches for it.
  const named = hardware.get(TAG.attestationApplicationId) ?? software.get(TAG.attestationApplicationId)
  if (named === undefined) return { refused: 'invalid', because: 'The chain names no app' }
  const application = applicationOf(named)
  if (application.packages.length !== 1 || application.packages[0] !== expected.package)
    return { refused: 'invalid', because: 'Another app made the key' }
  if (expected.signers.length > 0 && !application.signers.some((signer) => expected.signers.includes(signer)))
    return { refused: 'invalid', because: 'The app is not signed as Althar’s is' }
  const levels = [description.attestationSecurityLevel, description.keyMintSecurityLevel]
  if (levels.some((level) => level < 0 || level > 2)) return { refused: 'invalid', because: 'An unknown security level' }
  if (levels.includes(0)) return { refused: 'weak', because: 'The key is in software' }
  // What the hardware enforces alone counts: a P-256 key that signs, made in it, never imported.
  const curve = hardware.get(TAG.ecCurve)
  if (
    hardware.get(TAG.algorithm) === undefined ||
    integerOf(hardware.get(TAG.algorithm)) !== EC ||
    (curve === undefined
      ? hardware.get(TAG.keySize) === undefined || integerOf(hardware.get(TAG.keySize)) !== 256
      : integerOf(curve) !== P_256) ||
    !integersOf(hardware.get(TAG.purpose)).includes(SIGN)
  )
    return { refused: 'invalid', because: 'Not a P-256 signing key' }
  const origin = hardware.get(TAG.origin)
  if (origin === undefined || integerOf(origin) !== GENERATED) return { refused: 'weak', because: 'The key was not made in the hardware' }
  // Every signature needs the person: no key usable without them, and none for a while after an unlock.
  if (has(hardware, TAG.noAuthRequired) || has(software, TAG.noAuthRequired)) return { refused: 'weak', because: 'The key needs no unlock' }
  const authType = hardware.get(TAG.userAuthType)
  const timeout = hardware.get(TAG.authTimeout)
  if (authType === undefined) return { refused: 'weak', because: 'The hardware enforces no unlock' }
  if (timeout !== undefined && integerOf(timeout) > 0) return { refused: 'weak', because: 'An unlock lasts for more than one signature' }
  const types = integerOf(authType)
  // A key the screen lock unlocks is as strong as the screen lock, whether or not a face or finger also does.
  const unlock = (types & PASSWORD) !== 0 ? 'passcode' : (types & BIOMETRIC) !== 0 ? 'biometric' : undefined
  if (unlock === undefined) return { refused: 'weak', because: 'An unlock of an unknown kind' }
  const rootOfTrust = hardware.get(TAG.rootOfTrust)
  if (rootOfTrust === undefined) return { refused: 'weak', because: 'The chain says nothing of how the phone booted' }
  const [bootKey, locked, bootState] = sequenceOf(rootOfTrust)
  if (!booleanOf(locked) || integerOf(bootState, ENUMERATED) !== VERIFIED)
    return { refused: 'weak', because: 'The phone’s bootloader is unlocked, or its system unverified' }
  const protection = levels.every((level) => level === 2) ? 'strongbox' : 'tee'
  const osVersion = hardware.get(TAG.osVersion)
  const osPatchLevel = hardware.get(TAG.osPatchLevel)
  return {
    protection,
    unlock,
    serials: certificates.map((certificate) => certificate.serial),
    summary: {
      attestationVersion: description.attestationVersion,
      keyMintVersion: description.keyMintVersion,
      securityLevel: protection,
      provisioning: certificates[certificates.length - 2]!.subjectAttributes.has(SERIAL_NUMBER) ? 'factory' : 'remote',
      verifiedBootKey: Buffer.from(octetsOf(bootKey)).toString('hex'),
      ...(osVersion === undefined ? {} : { osVersion: integerOf(osVersion) }),
      ...(osPatchLevel === undefined ? {} : { osPatchLevel: integerOf(osPatchLevel) }),
      unlockedDeviceRequired: has(hardware, TAG.unlockedDeviceRequired) || has(software, TAG.unlockedDeviceRequired),
      package: expected.package,
      signers: application.signers,
    },
  }
}

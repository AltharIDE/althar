import { Context, Effect, Layer, Schema } from 'effect'

/*
 * What a phone's attestation proves of its approval key (ADR-119, "The approval key on each phone"): where the key
 * lives and what unlocks each signature. A port: Android's key attestation, checked to Google's roots, and Apple's App
 * Attest, checked to Apple's, each with their roots pinned in the workspace, are its verifiers. Until they are built a
 * workspace verifies none, so it enrolls no approval key (`unavailable`); a test gives one of its own.
 */

/** Where an approval key lives, as its attestation shows it. */
export type ApprovalKeyProtection = 'strongbox' | 'tee' | 'secure_enclave' | 'software'

/** What a phone's attestation says of its approval key: where it lives, what unlocks it, and what was read, to keep. */
export interface Attested {
  readonly protection: ApprovalKeyProtection
  readonly unlock: 'biometric' | 'passcode'
  readonly summary: Readonly<Record<string, unknown>>
}

/**
 * What a verifier is given: the phone's platform, its attestation as the phone sent it, the key it attests (P-256,
 * SubjectPublicKeyInfo in DER, base64url), and the enrollment it answers: its nonce, which Android's key attestation
 * carries as its challenge, and the message the new key signed, whose SHA-256 is App Attest's client data hash.
 */
export interface AttestationInput {
  readonly platform: 'ios' | 'android'
  readonly attestation: ReadonlyArray<string>
  readonly publicKey: string
  readonly challenge: { readonly nonce: string; readonly message: string }
}

/**
 * Why an attestation isn't taken: it doesn't verify (`invalid`), it shows a key the workspace doesn't take, as one in
 * software, an unlocked bootloader or a development build on a production workspace (`weak`), or the workspace can't
 * verify one of its platform (`unavailable`).
 */
export class AttestationRefused extends Schema.TaggedError<AttestationRefused>()('AttestationRefused', {
  why: Schema.Literals(['invalid', 'weak', 'unavailable']),
}) {}

export class AttestationVerifier extends Context.Service<
  AttestationVerifier,
  { verify(input: AttestationInput): Effect.Effect<Attested, AttestationRefused> }
>()('@althar/runtime/AttestationVerifier') {
  /** A workspace that verifies no attestation yet: it enrolls no approval key, and says why. */
  static readonly unavailable: Layer.Layer<AttestationVerifier> = Layer.succeed(
    AttestationVerifier,
    AttestationVerifier.of({ verify: () => Effect.fail(new AttestationRefused({ why: 'unavailable' })) }),
  )
}

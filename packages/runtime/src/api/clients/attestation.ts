import type { Fetch } from '@althar/connectors'
import { Clock, Context, Effect, Layer, Schema } from 'effect'

import { Background } from '../../kit/background/background'
import { CborError } from '../../kit/encoding/cbor'
import { DerError } from '../../kit/encoding/der'
import { certificateOf } from '../../kit/encoding/x509'
import { googleRoots, verifyAndroidAttestation } from './androidAttestation'
import { type Revocations, revocationsOf } from './androidRevocations'
import { appAttestClientData, appleRoot, verifyAppAttest } from './appAttest'

/*
 * What a phone's attestation proves of its approval key (ADR-119, "The approval key on each phone"): where the key
 * lives and what unlocks each signature. A port, whose verifier is each platform's, with its roots pinned in the
 * workspace so enrollment works offline: Android's key attestation, checked to Google's roots (androidAttestation.ts),
 * and Apple's App Attest, checked to Apple's (appAttest.ts). A test gives one of its own, or its own roots.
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
 * SubjectPublicKeyInfo in DER, base64url), the enrollment's nonce it answers (base64url), and what the phone says
 * unlocks the key. Android's key attestation carries the nonce's bytes as its challenge; iOS's App Attest attests over
 * SHA-256 of the key and then the nonce's bytes (`appAttestClientData`).
 */
export interface AttestationInput {
  readonly platform: 'ios' | 'android'
  readonly attestation: ReadonlyArray<string>
  readonly publicKey: string
  readonly nonce: string
  readonly unlock?: 'biometric' | 'passcode'
}

/**
 * Why an attestation isn't taken: it doesn't verify (`invalid`), it shows a key the workspace doesn't take, as one in
 * software, an unlocked bootloader or a development build on a production workspace (`weak`), or the workspace can't
 * verify one of its platform (`unavailable`).
 */
export class AttestationRefused extends Schema.TaggedError<AttestationRefused>()('AttestationRefused', {
  why: Schema.Literals(['invalid', 'weak', 'unavailable']),
}) {}

/** What the workspace takes an attestation of: Althar's phone app, as each platform names it, and the roots it pins. */
export interface AttestationOptions {
  /** The iPhone app's App ID, its Apple team and then its bundle ID: Althar's, `59A9XM7G7P.dev.althar.mobile`, unless said. */
  readonly appleAppId?: string
  /** The Android app's package: Althar's, `dev.althar.mobile`, unless said. */
  readonly androidPackage?: string
  /** SHA-256 digests, hex, of the certificates the Android app may be signed with: any, unless said. */
  readonly androidSigners?: ReadonlyArray<string>
  /** Whether a development build's App Attest attestation is taken: only by a workspace that runs as development. */
  readonly development?: boolean
  /** How Google's revocation list of Android's attestation keys is read; without it, it isn't (androidRevocations.ts). */
  readonly fetch?: Fetch
  /** The roots chains end in, each a certificate's DER: Google's and Apple's, unless a test gives its own. */
  readonly roots?: { readonly android?: ReadonlyArray<Uint8Array>; readonly apple?: Uint8Array }
}

export const ALTHAR_APPLE_APP_ID = '59A9XM7G7P.dev.althar.mobile'
export const ALTHAR_ANDROID_PACKAGE = 'dev.althar.mobile'

/** The nonce's bytes, as long as it is base64url said the one way it can be. */
const bytesOf = (base64url: string) => {
  const bytes = Buffer.from(base64url, 'base64url')
  return bytes.toString('base64url') === base64url ? bytes : undefined
}

export class AttestationVerifier extends Context.Service<
  AttestationVerifier,
  {
    verify(input: AttestationInput): Effect.Effect<Attested, AttestationRefused>
    /** An enrollment is coming: whatever the verifier reads from the network beside its roots, read again where it is old, unwaited. */
    readonly freshen: Effect.Effect<void>
  }
>()('@althar/runtime/AttestationVerifier') {
  /** A workspace that verifies no attestation: it enrolls no approval key, and says why. */
  static readonly unavailable: Layer.Layer<AttestationVerifier> = Layer.succeed(
    AttestationVerifier,
    AttestationVerifier.of({ verify: () => Effect.fail(new AttestationRefused({ why: 'unavailable' })), freshen: Effect.void }),
  )

  /** The workspace's own: Android's key attestation and Apple's App Attest, each checked to its roots. */
  static readonly phones = (options: AttestationOptions = {}): Layer.Layer<AttestationVerifier> =>
    Layer.effect(
      AttestationVerifier,
      Effect.gen(function* () {
        const scope = yield* Effect.scope
        const background = yield* Background
        const revocations: Revocations | undefined =
          options.fetch === undefined ? undefined : revocationsOf(options.fetch, background, scope)
        const android = {
          package: options.androidPackage ?? ALTHAR_ANDROID_PACKAGE,
          signers: (options.androidSigners ?? []).map((digest) => digest.toLowerCase().replace(/:/g, '')),
          roots: options.roots?.android?.map((root) => certificateOf(root).publicKey) ?? googleRoots,
        }
        const apple = {
          appId: options.appleAppId ?? ALTHAR_APPLE_APP_ID,
          development: options.development ?? false,
          root: options.roots?.apple ?? appleRoot,
        }

        const refuse = (why: 'invalid' | 'weak', because: string, platform: string) =>
          Effect.andThen(
            Effect.logWarning('An approval key’s attestation was refused', { platform, why, because }),
            Effect.fail(new AttestationRefused({ why })),
          )

        const verify = (input: AttestationInput) =>
          Effect.gen(function* () {
            const now = yield* Clock.currentTimeMillis
            const publicKey = bytesOf(input.publicKey)
            const nonce = bytesOf(input.nonce)
            if (publicKey === undefined || nonce === undefined) return yield* refuse('invalid', 'Not a key, or not a nonce', input.platform)
            const checked = yield* Effect.try({
              try: () => {
                if (input.platform === 'android')
                  return verifyAndroidAttestation({ chain: input.attestation, publicKey, nonce, now }, android)
                // The App Attest key's id, and its attestation object (contracts: `appAttestation`).
                const [keyId, object, ...more] = input.attestation
                if (keyId === undefined || object === undefined || more.length > 0)
                  return { refused: 'invalid', because: 'Not an App Attest key and its attestation' } as const
                return verifyAppAttest(
                  {
                    keyId: Buffer.from(keyId, 'base64url'),
                    object: Buffer.from(object, 'base64url'),
                    clientDataHash: appAttestClientData(publicKey, nonce),
                    now,
                  },
                  apple,
                )
              },
              catch: (error) => error,
            }).pipe(
              Effect.catch((error) =>
                error instanceof DerError || error instanceof CborError
                  ? Effect.succeed({ refused: 'invalid', because: `It doesn’t read: ${error.message}` } as const)
                  : Effect.die(error),
              ),
            )
            if ('refused' in checked) return yield* refuse(checked.refused, checked.because, input.platform)
            if ('serials' in checked) {
              const { protection, unlock, serials, summary } = checked
              // Google's list, as last read: a chain of a key Google no longer vouches for is no proof.
              const listed = revocations?.revoked(serials) ?? { revoked: [], readAt: null }
              if (listed.revoked.length > 0) return yield* refuse('invalid', `Google revoked ${listed.revoked.join(', ')}`, input.platform)
              return {
                protection,
                unlock,
                summary: {
                  platform: 'android',
                  ...summary,
                  revocationsReadAt: listed.readAt === null ? null : new Date(listed.readAt).toISOString(),
                },
              } satisfies Attested
            }
            // App Attest vouches for the app alone: where the key is, and what unlocks it, is the app's word. Where the
            // app says nothing of what unlocks it, it is taken as the weaker, the passcode.
            return {
              protection: 'secure_enclave',
              unlock: input.unlock ?? 'passcode',
              summary: { platform: 'ios', appAttest: checked.environment, credential: checked.serial, keyAttested: false },
            } satisfies Attested
          })

        return AttestationVerifier.of({ verify, freshen: revocations?.freshen ?? Effect.void })
      }),
    )
}

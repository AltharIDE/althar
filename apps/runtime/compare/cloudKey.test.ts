import { createPrivateKey, createPublicKey, generateKeyPairSync, sign } from 'node:crypto'
import { join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'

/*
 * This computer's device key at Althar Cloud, kept and signed with as `packages/runtime/src/connections/cloudAccount.ts` does
 * through Node, held where the Rust does it (`apps/runtime/crates/place/src/cloud/key.rs`). Each key is one byte over and over: no
 * one's.
 */

const at = join(import.meta.dirname, '../crates/place/tests/vectors/cloudKey.json')
const signed = (key: string, message: string) =>
  sign(null, Buffer.from(message), createPrivateKey({ key: Buffer.from(key, 'base64url'), format: 'der', type: 'pkcs8' })).toString(
    'base64url',
  )
/** What comes before the 32 bytes of a key as Node exports one. */
const before = generateKeyPairSync('ed25519').privateKey.export({ format: 'der', type: 'pkcs8' }).subarray(0, 16)

describe('This computer’s key at Althar Cloud, kept as vectors for the Rust', () => {
  it('signs a poll and a renewal', () => {
    const { vector, kept } = vectors(at)
    for (const index of [1, 2, 3]) {
      const input = {
        kept: Buffer.concat([before, Buffer.alloc(32, index)]).toString('base64url'),
        code: `made-up-code-${index}`,
        token: `made-up-token é ${index}`,
      }
      const key = createPrivateKey({ key: Buffer.from(input.kept, 'base64url'), format: 'der', type: 'pkcs8' })
      vector(`key ${index}`, input, {
        public: createPublicKey(key).export({ format: 'jwk' }).x,
        polls: signed(input.kept, `althar.cloud.device.v1\n${input.code}`),
        renews: signed(input.kept, `althar.cloud.refresh.v1\n${input.token}`),
      })
    }
    kept()
  })
})

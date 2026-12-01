import { SecureRandom } from 'effect/crypto'

/** Secure randomness from the platform's Web Crypto, for tests. */
export const WebCrypto = SecureRandom.layerWebCrypto

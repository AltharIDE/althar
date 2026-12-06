import { SecureRandom } from 'effect/crypto'

import * as Database from '../src/database/database'

/** Secure randomness from the platform's Web Crypto, for tests. */
export const WebCrypto = SecureRandom.layerWebCrypto

/** A fresh, fully migrated database in memory. */
export const InMemory = Database.layer({ filename: ':memory:' })

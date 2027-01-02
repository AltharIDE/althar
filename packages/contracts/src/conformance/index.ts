/*
 * The protocol's conformance cases (`@althar/contracts/conformance`; shape plan, 1.4): what any server of the API holds
 * to, said over the wire alone, through clients of the contract. A server runs them through an adapter of its own
 * (`Server`), which connects clients and does the little the wire can't. The runtime runs them in its unit tests
 * against a runtime in process; Althar Cloud's sync service will run the same.
 */

import { commands } from './commands'
import { liveLane } from './liveLane'
import { objects } from './objects'
import { restarts } from './restarts'
import type { Case } from './server'
import { subscribing } from './subscribing'

export { type Case, type Client, type Server, type Who, commandId } from './server'
export { hearing, keptAfter, Unconformed } from './hearing'

/** Every case, by what it is of: subscribing, a log read again, commands, objects, and the live lane. */
export const conformance: ReadonlyArray<Case> = [...subscribing, ...restarts, ...commands, ...objects, ...liveLane]

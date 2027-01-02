import type { Fetch } from '@althar/connectors'
import type { PortLike } from '@althar/contracts'

import { electronParent, type ParentPort } from './electronParent'
import { pipeHere, pipeOn, pipeParent } from './pipeParent'

/** A client's connection to the API, handed over by the parent: a window's, or the parent's own (`internal`). */
export interface ParentClient {
  readonly port: PortLike
  readonly role: 'window' | 'internal'
  /** Who a harness has the connection served as, as it said it: read only in a build with the test hooks (testing/testControl.ts). */
  readonly as?: unknown
}

/** What the runtime does with what its parent says: hears it, and serves each client it hands over. */
export interface Hearing {
  readonly said: (message: unknown) => void
  readonly client: (client: ParentClient) => void
}

/**
 * What started the runtime and keeps it: Electron's main process, over the utility process's parent port
 * (electronParent.ts), or the native app, over the one pipe it starts the runtime with, which carries its windows'
 * connections too (pipeParent.ts). Both say the same messages, with the same shapes (docs/plans/native/main.md, 1.2);
 * only how a client's connection is handed over, and the network code hosts are called over, differ, and each parent
 * says those its own way.
 */
export interface Parent {
  /** Tells the parent something: a stage of starting, an ask, an answer. */
  readonly post: (message: unknown) => void
  /** Hears the parent, once: each message, and each client it hands over. A parent that goes is heard as a `shutdown`. */
  readonly listen: (hearing: Hearing) => void
  /** Code hosts and trackers are called over this, once the first screen is drawn (runtime.ts). */
  readonly fetch: Fetch
}

/**
 * The parent this process has: Electron's main process where the runtime is in Electron's utility process, which alone has
 * a parent port; else the native app, which says so as it starts it on the Node the app ships, with its end of their
 * pipe on fd 3 (`pipeHere`).
 */
export const parentHere = (): Parent => {
  const port = (process as { readonly parentPort?: ParentPort }).parentPort
  return port === undefined ? pipeParent(pipeOn(pipeHere())) : electronParent(port)
}

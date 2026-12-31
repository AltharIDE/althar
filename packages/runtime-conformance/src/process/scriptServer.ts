import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type Script, scriptSocket, serveScript } from '@althar/provider-adapters/testing'
import { Effect } from 'effect'

/**
 * A script (`script({ … })`) served to a runtime's fake agents, each a process of its own whichever runtime started it,
 * until the scope closes: the socket they take it from, what they received beside their turns, how many of them now wait for
 * words in one (`steered`), and a hold on their sessions as they start.
 */
export const scriptServer = (script: Script) =>
  Effect.gen(function* () {
    // A folder of its own directly in the temporary one: a socket's path is short.
    const folder = yield* Effect.acquireRelease(
      Effect.sync(() => mkdtempSync(join(tmpdir(), 'althar-script-'))),
      (made) => Effect.sync(() => rmSync(made, { recursive: true, force: true })),
    )
    const path = scriptSocket(folder)
    const served = yield* Effect.acquireRelease(
      Effect.promise(() => serveScript(script, path)),
      ({ close }) => Effect.promise(close),
    )
    const { close: _close, ...rest } = served
    return { path, ...rest }
  })

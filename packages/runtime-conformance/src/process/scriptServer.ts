import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type Script, serveScript } from '@althar/provider-adapters/testing'
import { Effect } from 'effect'

/**
 * A script (`script({ … })`) served to a runtime's fake agents, each a process of its own whichever runtime started it,
 * until the scope closes: the socket they take it from, and what they received beside their turns.
 */
export const scriptServer = (script: Script) =>
  Effect.gen(function* () {
    // A folder of its own directly in the temporary one: a socket's path is short.
    const folder = yield* Effect.acquireRelease(
      Effect.sync(() => mkdtempSync(join(tmpdir(), 'althar-script-'))),
      (made) => Effect.sync(() => rmSync(made, { recursive: true, force: true })),
    )
    const path = process.platform === 'win32' ? `\\\\.\\pipe\\${folder.replaceAll(/[\\/:]/g, '-')}` : join(folder, 's')
    const served = yield* Effect.acquireRelease(
      Effect.promise(() => serveScript(script, path)),
      ({ close }) => Effect.promise(close),
    )
    return { path, received: served.received }
  })

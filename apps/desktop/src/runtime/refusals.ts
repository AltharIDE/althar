import { readFileSync } from 'node:fs'

import type { PortLike } from '@althar/contracts'

/*
 * The calls an end-to-end test has the runtime refuse (e2e/driver/refusals.ts), by their names in the file ALTHAR_REFUSES names:
 * answered as the workspace answers what it can't do, and never handled. Loaded only by a build with the tests' hooks.
 */

/** What each refused call says. */
export const REFUSED = 'The test’s workspace refused it.'

const refusedIn = (file: string): ReadonlyArray<unknown> => {
  try {
    const named: unknown = JSON.parse(readFileSync(file, 'utf8'))
    return Array.isArray(named) ? named : []
  } catch {
    // None written yet, or one being written: nothing is refused.
    return []
  }
}

/** The id of the call `data` asks, where it is one `refused` names. */
const refusedCall = (data: unknown, refused: () => ReadonlyArray<unknown>) => {
  const message: unknown = Array.isArray(data) && data[0] === 0 ? data[1] : null
  if (typeof message !== 'object' || message === null) return undefined
  const { _tag, id, tag } = message as { readonly _tag?: unknown; readonly id?: unknown; readonly tag?: unknown }
  return _tag === 'Request' && refused().includes(tag) ? id : undefined
}

/** `port`, its calls named in `file` as they come refused. */
export const refusing = (port: PortLike, file: string): PortLike => ({
  post: (message) => port.post(message),
  ...(port.close === undefined ? {} : { close: () => port.close?.() }),
  ...(port.closed === undefined ? {} : { closed: (handler) => port.closed?.(handler) ?? (() => undefined) }),
  listen: (handler) =>
    port.listen((data) => {
      const id = refusedCall(data, () => refusedIn(file))
      if (id === undefined) return handler(data)
      const error = { _tag: 'ApiError', reason: 'RequestFailed', message: REFUSED }
      port.post([1, { _tag: 'Exit', requestId: id, exit: { _tag: 'Failure', cause: [{ _tag: 'Fail', error }] } }])
    }),
})

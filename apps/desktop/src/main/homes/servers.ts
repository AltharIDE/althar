import { randomUUID } from 'node:crypto'

import { clientProtocol, emitterPort, type NewServer, type SyncedAgent, ToolsApi, untraced } from '@althar/contracts'
import { Cause, Effect, Exit, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'

import type { ServerHere } from '../../homes'

/*
 * This computer's own MCP servers, added to the home a window is on
 * (features/settings/FromThisComputer.tsx). What their settings write out,
 * tokens included, never reaches a window: this computer's own window sees
 * them masked, and a window on a home draws what the home sends. Main reads
 * the servers from this computer's runtime, asks the person in a dialog of
 * the system's own, which no page can press, and adds those they chose
 * through a connection of its own to the home. A window is told only each
 * server's name and the variables it reads, so it can say which the home
 * needs set too.
 */

/** A variable read where the server runs: `${NAME}`, or OpenCode's `{env:NAME}`. */
const VARIABLE = /\$\{([A-Za-z_][A-Za-z0-9_]*)\}|\{env:([A-Za-z_][A-Za-z0-9_]*)\}/g

/** The variables a server reads from where it runs, in its variables, its headers, its arguments or its address, each once. */
export const variablesOf = (server: NewServer): ReadonlyArray<string> => {
  const values = [
    ...Object.values(server.env ?? {}),
    ...Object.values(server.headers ?? {}),
    ...(server.args ?? []),
    ...(server.url === undefined ? [] : [server.url]),
  ]
  return [...new Set(values.flatMap((value) => [...value.matchAll(VARIABLE)].map((found) => found[1] ?? found[2] ?? '')))].filter(
    (name) => name !== '',
  )
}

export const shownOf = (servers: ReadonlyArray<NewServer>): ReadonlyArray<ServerHere> =>
  servers.map((server) => ({ name: server.name, reads: variablesOf(server) }))

/** The dialog's words: what goes where, and that what their settings write out goes with them. */
export const askText = (names: ReadonlyArray<string>, home: string) => ({
  message: names.length === 1 ? `Add ${names[0] ?? ''} to ${home}?` : `Add ${names.length} MCP servers to ${home}?`,
  detail: `${names.length === 1 ? 'It goes' : `${names.join(', ')} go`} into ${home}’s agents’ settings as your agents keep ${names.length === 1 ? 'it' : 'them'} here, with any tokens written out in ${names.length === 1 ? 'its' : 'their'} settings.`,
  add: 'Add',
  cancel: 'Cancel',
})

/** The button that adds them, in the dialog's answer. */
export const ADD = 0

/**
 * The dialog of the system's main asks the person in, before their servers' settings go to the home: Cancel is its
 * default, so a window on the home that raises it, a page main doesn't trust, can't have Enter or Space say yes.
 */
export const askDialog = (names: ReadonlyArray<string>, home: string) => {
  const words = askText(names, home)
  return {
    type: 'question' as const,
    message: words.message,
    detail: words.detail,
    buttons: [words.add, words.cancel],
    defaultId: 1,
    cancelId: 1,
  }
}

/** What went wrong, in the home's words. */
const said = (cause: Cause.Cause<unknown>) => {
  const error = Cause.squash(cause)
  return typeof error === 'object' && error !== null && 'message' in error && typeof error.message === 'string'
    ? error.message
    : 'The home didn’t take it.'
}

/** Adds each server to the home in turn, through the port given, to the agents given: what went wrong with any, in words. */
export const addThrough = (port: Electron.MessagePortMain, servers: ReadonlyArray<NewServer>, agents: ReadonlyArray<SyncedAgent>) =>
  Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        yield* Effect.addFinalizer(() => Effect.sync(() => port.close()))
        const protocol = yield* Layer.build(clientProtocol(emitterPort(port)))
        const client = yield* RpcClient.make(ToolsApi, untraced).pipe(Effect.provideContext(protocol))
        const failed: Array<string> = []
        for (const server of servers) {
          const added = yield* Effect.exit(
            client.AddServer({ commandId: `cmd_${randomUUID().replaceAll('-', '')}`, server, agents: [...agents] }),
          )
          if (Exit.isFailure(added)) failed.push(said(added.cause))
        }
        return failed
      }),
    ),
  )

import { randomUUID } from 'node:crypto'

import { clientProtocol, emitterPort, type NewServer, type SyncedAgent, ToolsApi, untraced } from '@althar/contracts'
import { Cause, Duration, Effect, Exit, Layer, Option, Schema } from 'effect'
import { RpcClient } from 'effect/rpc'

import type { OwnSkill, ServerHere } from '../../workspaces/workspaces'

/*
 * This computer's own MCP servers, added to the workspace a window is on
 * (features/settings/agents/FromThisComputer.tsx). What their settings write out,
 * tokens included, never reaches a window: this computer's own window sees
 * them masked, and a window on a workspace draws what the workspace sends. Main reads
 * the servers from this computer's runtime, asks the person in a dialog of
 * the system's own, which no page can press, and adds those they chose
 * through a connection of its own to the workspace. A window is told only each
 * server's name and the variables it reads, so it can say which the workspace
 * needs set too. A workspace that doesn't answer in time, or whose window or
 * connection goes meanwhile, is given up on, and the window says so. The
 * skills the person added here from GitHub reach a window only as the
 * runtime says them, each by its name, where it came from, its commit and
 * the hash of its files; a list of anything else reaches none.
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
export const askText = (names: ReadonlyArray<string>, workspace: string) => ({
  message: names.length === 1 ? `Add ${names[0] ?? ''} to ${workspace}?` : `Add ${names.length} MCP servers to ${workspace}?`,
  detail: `${names.length === 1 ? 'It goes' : `${names.join(', ')} go`} into ${workspace}’s agents’ settings as your agents keep ${names.length === 1 ? 'it' : 'them'} here, with any tokens written out in ${names.length === 1 ? 'its' : 'their'} settings.`,
  add: 'Add',
  cancel: 'Cancel',
})

/** The button that adds them, in the dialog's answer. */
export const ADD = 0

/**
 * The dialog of the system's main asks the person in, before their servers' settings go to the workspace: Cancel is its
 * default, so a window on the workspace that raises it, a page main doesn't trust, can't have Enter or Space say yes.
 */
export const askDialog = (names: ReadonlyArray<string>, workspace: string) => {
  const words = askText(names, workspace)
  return {
    type: 'question' as const,
    message: words.message,
    detail: words.detail,
    buttons: [words.add, words.cancel],
    defaultId: 1,
    cancelId: 1,
  }
}

/** A skill the person added here from GitHub, as this computer's runtime says it (`Host.ownSkills`). */
const OwnSkillSaid = Schema.Struct({
  name: Schema.String.check(Schema.isNonEmpty(), Schema.isMaxLength(200)),
  repo: Schema.String.check(Schema.isPattern(/^[\w.-]+\/[\w.-]+$/)),
  subpath: Schema.String.check(Schema.isMaxLength(1024)),
  sha: Schema.String.check(Schema.isPattern(/^[0-9a-f]{40}$/)),
  treeHash: Schema.String.check(Schema.isPattern(/^[0-9a-f]{64}$/)),
})

/** The skills as the runtime said them; null where what it said isn't that list, which offers none. */
export const ownSkillsIn = (said: unknown): ReadonlyArray<OwnSkill> | null =>
  Schema.decodeUnknownOption(Schema.Array(OwnSkillSaid))(said).pipe(Option.getOrNull)

/** What the window is told where the workspace didn't open a connection in time, or its window or connection went meanwhile: nothing was sent. */
export const WORKSPACE_SILENT = 'The workspace didn’t answer, so nothing was added. Try again once it’s connected.'

/**
 * What the window is told where the workspace took a server but didn't answer in time: it may have been added there all the
 * same, as the workspace may still be at it; nothing after it was sent.
 */
export const workspaceSilentOn = (name: string) =>
  `The workspace didn’t answer about ${name}: it may have been added or not, and nothing after it was sent. Look at the home’s list before you add it again.`

/** Why an add was given up where the person pressed Add again: the new press says what came of it, the first nothing more. */
export const PRESSED_AGAIN = Symbol('pressed again')

/**
 * How long a workspace has to open a connection for the servers, and to take each of them: each of its agents' own
 * commands has a minute (the runtime's `runIn`), and a server goes to as many as three.
 */
export const ADD_WITHIN = { open: 30_000, each: 200_000 }

/** What went wrong, in the workspace's words. */
const said = (cause: Cause.Cause<unknown>) => {
  const error = Cause.squash(cause)
  return typeof error === 'object' && error !== null && 'message' in error && typeof error.message === 'string'
    ? error.message
    : 'The workspace didn’t take it.'
}

/** Waits until `signal` is aborted. */
const abortedBy = (signal: AbortSignal) =>
  Effect.callback<void>((resume) => {
    if (signal.aborted) return resume(Effect.void)
    const heard = () => resume(Effect.void)
    signal.addEventListener('abort', heard, { once: true })
    return Effect.sync(() => signal.removeEventListener('abort', heard))
  })

/**
 * Adds each server to the workspace in turn, through the port given, to the agents given: what went wrong with any, in words.
 * One the workspace doesn't answer within `each` milliseconds, or answers after `signal` is aborted, ends it: the rest aren't
 * sent, and it says the workspace didn't answer about that one, which may have been added all the same; unless the person
 * pressed Add again (`PRESSED_AGAIN`), whose press says what came of it.
 */
export const addThrough = (
  port: Electron.MessagePortMain,
  servers: ReadonlyArray<NewServer>,
  agents: ReadonlyArray<SyncedAgent>,
  signal: AbortSignal = new AbortController().signal,
  each: number = ADD_WITHIN.each,
) =>
  Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        yield* Effect.addFinalizer(() => Effect.sync(() => port.close()))
        const protocol = yield* Layer.build(clientProtocol(emitterPort(port)))
        const client = yield* RpcClient.make(ToolsApi, untraced).pipe(Effect.provideContext(protocol))
        const failed: Array<string> = []
        for (const server of servers) {
          const added = yield* Effect.exit(
            Effect.raceFirst(
              client
                .AddServer({ commandId: `cmd_${randomUUID().replaceAll('-', '')}`, server, agents: [...agents] })
                .pipe(Effect.timeoutOption(Duration.millis(each))),
              Effect.as(abortedBy(signal), Option.none()),
            ),
          )
          if (Exit.isFailure(added)) failed.push(said(added.cause))
          else if (Option.isNone(added.value)) return signal.reason === PRESSED_AGAIN ? failed : [...failed, workspaceSilentOn(server.name)]
        }
        return failed
      }),
    ),
  )

/**
 * Opens a connection to the workspace, within `within.open` milliseconds, and adds the servers through it (`addThrough`):
 * what went wrong, in words, and that the workspace didn't answer where it didn't, or `signal` was aborted meanwhile, as its
 * window or its connection going aborts it. Only the opening is given up by its own signal: the connection, once open,
 * goes as the adding ends.
 */
export const addTo = async (
  open: (signal: AbortSignal) => Promise<Electron.MessagePortMain>,
  servers: ReadonlyArray<NewServer>,
  agents: ReadonlyArray<SyncedAgent>,
  signal: AbortSignal,
  within: typeof ADD_WITHIN = ADD_WITHIN,
): Promise<ReadonlyArray<string>> => {
  const opening = new AbortController()
  const giveUp = () => opening.abort(new Error(WORKSPACE_SILENT))
  const timer = setTimeout(giveUp, within.open)
  signal.addEventListener('abort', giveUp, { once: true })
  if (signal.aborted) giveUp()
  // Given up, it is given up at once, whether or not opening heeds its signal; one that opens after is closed.
  const opened = open(opening.signal)
  const givenUp = new Promise<never>((_, reject) =>
    opening.signal.addEventListener('abort', () => reject(opening.signal.reason), { once: true }),
  )
  let port: Electron.MessagePortMain
  try {
    port = await Promise.race([opened, givenUp])
  } catch (error) {
    if (!opening.signal.aborted) return [error instanceof Error ? error.message : 'The workspace didn’t take it.']
    void opened.then(
      (late) => late.close(),
      () => undefined,
    )
    return signal.reason === PRESSED_AGAIN ? [] : [WORKSPACE_SILENT]
  } finally {
    clearTimeout(timer)
    signal.removeEventListener('abort', giveUp)
  }
  return addThrough(port, servers, agents, signal, within.each)
}

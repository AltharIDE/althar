import { words } from '@althar/words'
import { Schema } from 'effect'
import type { DeviceKey } from '@althar/transport-node'
import { HttpsWorkspaceTarget } from '@althar/contracts'
import { Effect, Option } from 'effect'

import type { RemoteWorkspace, SetupTarget } from '../../workspaces/workspaces'
import type { HostStatus } from './controller'

export interface WorkspaceProcess {
  postMessage(message: unknown, ports?: ReadonlyArray<unknown>): void
  on(event: 'message' | 'exit', listener: (...args: ReadonlyArray<unknown>) => void): unknown
  kill(): boolean
}
export type ForkWorkspaceProcess = () => WorkspaceProcess
const closedProblem = () => words.main.app.workspaceProcess.closed

/**
 * A workspace as it is dialed: through Althar's relay too, by the relay names kept with it, only where `relayed`, the person's
 * Althar account being on (its feature flag, main/preferences/featureFlags.ts). Off, it's reached at its own address
 * alone, as before the relay; its names stay kept, for when it is on again.
 */
export const dialed = (workspace: RemoteWorkspace, relayed: boolean): RemoteWorkspace => {
  if (relayed || workspace.https?.relays === undefined) return workspace
  const { relays: _kept, ...https } = workspace.https
  return { id: workspace.id, name: workspace.name, workspaceId: workspace.workspaceId, https }
}

/**
 * The windows whose workspace was last dialed through Althar's relay too, by their web contents' id: those to dial again,
 * at the workspace's own address alone, as Accounts go off, so neither a connection under way nor one made through the relay
 * goes on reaching it.
 */
export const relayedDials = () => {
  const ids = new Set<number>()
  return {
    /** A window's workspace dialed as given: through the relay too where it went with relay names. */
    dialed: (id: number, workspace: RemoteWorkspace) => {
      if ((workspace.https?.relays?.length ?? 0) > 0) ids.add(id)
      else ids.delete(id)
    },
    /** Every window dialed through the relay too, each once: they're dialed again. */
    take: (): ReadonlyArray<number> => {
      const all = [...ids]
      ids.clear()
      return all
    },
  }
}

/**
 * One process owner per window, over SSH, the network or WSL, independent of the local runtime's lifecycle. Over SSH, given
 * the window's device and key as its workspace's owner, it signs in as the person, and as the SSH account's socket where
 * the workspace no longer takes them (connection/bridge.ts).
 */
export const connectWorkspaceProcess = (
  fork: ForkWorkspaceProcess,
  workspace: RemoteWorkspace,
  port: unknown,
  events: { connected: (identity: unknown) => void; disconnected: (problem: string) => void },
  key?: DeviceKey,
  owner?: { readonly deviceId: string; readonly key: DeviceKey },
) => {
  const child = fork()
  let stopping = false
  let reported = false
  let ended = false
  let connected = false
  let finish = () => {}
  const closed = new Promise<void>((resolve) => {
    finish = resolve
  })
  const disconnected = (problem: string) => {
    if (!reported && !stopping) {
      reported = true
      events.disconnected(problem)
    }
  }
  child.on('exit', () => {
    ended = true
    disconnected(closedProblem())
    finish()
  })
  child.on('message', (message) => {
    if (stopping || reported || typeof message !== 'object' || message === null || !('type' in message)) return
    if (message.type === 'connected' && 'identity' in message) {
      if (connected) return
      connected = true
      try {
        events.connected(message.identity)
      } catch {
        disconnected(words.main.app.workspaceProcess.unexpectedIdentity)
        try {
          child.postMessage({ type: 'disconnect' })
        } catch {
          child.kill()
        }
      }
    }
    if (message.type === 'disconnected')
      disconnected(
        'problem' in message && typeof message.problem === 'string' && message.problem.length <= 1024 ? message.problem : closedProblem(),
      )
  })
  child.postMessage({ type: 'connect', workspace, ...(key === undefined ? {} : { key }), ...(owner === undefined ? {} : { owner }) }, [
    port,
  ])
  return {
    stop: Effect.gen(function* () {
      if (ended) return
      if (!stopping) {
        stopping = true
        try {
          child.postMessage({ type: 'disconnect' })
        } catch {
          child.kill()
        }
      }
      const graceful = yield* Effect.promise(() => closed).pipe(Effect.timeoutOption('12 seconds'))
      if (Option.isNone(graceful) && !ended) child.kill()
    }),
  }
}

/** Discovery uses the same isolated utility entry, with no RPC port or database. Abort tears down its SSH scope. */
const requestWorkspaceProcess = <A>(
  fork: ForkWorkspaceProcess,
  request: unknown,
  read: (message: Record<string, unknown>) => A | undefined,
  signal: AbortSignal,
): Promise<A> =>
  new Promise((resolve, reject) => {
    if (signal.aborted) {
      reject(new Error(words.main.app.workspaceProcess.cancelled))
      return
    }
    const child = fork()
    let finished = false
    let force: ReturnType<typeof setTimeout> | undefined
    const deadline = setTimeout(() => cancel(words.main.app.workspaceProcess.noAnswer), 45_000)
    const finish = (status?: A, problem = words.main.app.workspaceProcess.noAnswer) => {
      if (finished) return
      finished = true
      clearTimeout(deadline)
      signal.removeEventListener('abort', abort)
      if (status === undefined) reject(new Error(problem))
      else resolve(status)
    }
    const cancel = (problem: string) => {
      if (finished) return
      try {
        child.postMessage({ type: 'disconnect' })
      } catch {
        child.kill()
      }
      force = setTimeout(() => child.kill(), 12_000)
      finish(undefined, problem)
    }
    const abort = () => cancel(words.main.app.workspaceProcess.cancelled)
    signal.addEventListener('abort', abort, { once: true })
    child.on('exit', () => {
      clearTimeout(force)
      finish()
    })
    child.on('message', (message) => {
      if (typeof message !== 'object' || message === null || !('type' in message)) return
      try {
        const value = read({ ...message })
        if (value !== undefined) finish(value)
      } catch {
        cancel(words.main.app.workspaceProcess.invalid)
      }
      if (message.type === 'disconnected')
        finish(
          undefined,
          'problem' in message && typeof message.problem === 'string' && message.problem.length <= 1024 ? message.problem : undefined,
        )
    })
    try {
      child.postMessage(request)
    } catch {
      cancel(words.main.app.workspaceProcess.couldNotStart)
    }
  })

export const inspectWorkspaceProcess = (fork: ForkWorkspaceProcess, target: SetupTarget, signal: AbortSignal): Promise<HostStatus> =>
  requestWorkspaceProcess(
    fork,
    { type: 'inspect', target },
    (message) => (message.type === 'inspected' ? (message.status as HostStatus) : undefined),
    signal,
  )

export const pairWorkspaceProcess = (
  fork: ForkWorkspaceProcess,
  code: string,
  key: DeviceKey,
  name: string,
  signal: AbortSignal,
): Promise<HttpsWorkspaceTarget> =>
  requestWorkspaceProcess(
    fork,
    { type: 'pair', code, key, name },
    (message) => (message.type === 'paired' ? Schema.decodeUnknownSync(Schema.toType(HttpsWorkspaceTarget))(message.target) : undefined),
    signal,
  )

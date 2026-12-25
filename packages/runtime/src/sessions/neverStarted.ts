import { Cause, Effect, type Scope } from 'effect'
import { SqlClient } from 'effect/sql'

import type { BackgroundService } from '../kit/background/background'
import { outOfRoom } from '../kit/errors/diskFull'
import { moveSession } from '../policy/permissions/permissions'
import { FULL_WORDS, type Reserve } from '../store/instance/reserve'
import { timestamp } from '../store/records/records'
import { addItem } from '../store/threads/threads'
import type { SessionConnectionsDependencies } from './sessionConnections'
import type { ThreadContext } from './state'

/** A session a start made, which hasn't taken its thread, and what it was asked to start on. */
export interface Unstarted {
  readonly thread: ThreadContext
  readonly sessionId: string
  readonly agent: { readonly id: string; readonly name: string }
  readonly model: string | undefined
  readonly effort: string | undefined
}

interface Dependencies {
  readonly background: BackgroundService
  readonly reserve: Reserve['Service']
  readonly sessionFact: SessionConnectionsDependencies['sessionFact']
  readonly sessionsScope: Scope.Scope
  /** The session that has a thread now, if one does. */
  readonly holds: (threadId: string) => string | undefined
}

/**
 * Ends a session whose start failed and couldn't write that it did, as with the disk full: it would read as starting, and the
 * thread as waiting on it, until Althar is opened again. Written by a fiber of its own, as there may be no room for a while,
 * and the start's caller is told now. Nothing is left to do where the start said it itself.
 */
export const makeNeverStarted =
  ({ background, reserve, sessionFact, sessionsScope, holds }: Dependencies) =>
  ({ thread, sessionId, agent, model, effort }: Unstarted, cause: Cause.Cause<unknown>) =>
    Effect.asVoid(
      background.fork(
        'Sessions.neverStarted',
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* reserve.kept(
            sql.withTransaction(
              Effect.gen(function* () {
                const [session] = yield* sql<{ state: string }>`SELECT state FROM provider_sessions WHERE id = ${sessionId}`
                if (holds(thread.threadId) === sessionId) return
                const state = session?.state === 'starting' ? 'failed' : session?.state === 'active' ? 'lost' : undefined
                if (state === undefined) return
                const revision = yield* moveSession(sessionId, state, { endedAt: yield* timestamp })
                yield* sessionFact(thread, sessionId, revision, `provider_session.${state}`, { reason: Cause.pretty(cause) })
                yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
                  source: 'runtime',
                  severity: 'error',
                  title: `${agent.name} couldn't start.`,
                  ...(outOfRoom(cause) ? { description: FULL_WORDS.start } : {}),
                  startFailed: { agentId: agent.id, model: model ?? null, effort: effort ?? null },
                })
              }),
            ),
          )
        }).pipe(Effect.catchCause((left) => Effect.logWarning('Could not record a start that failed', left))),
        sessionsScope,
      ),
    )

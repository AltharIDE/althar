import { Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ProjectId } from '@althar/domain'

import { Accounts } from '../agents/accounts/accounts'
import { Limits } from '../agents/accounts/limits'
import { addItem } from '../store/threads/threads'
import type { Running, Store } from './state'

/*
 * What an account the person paused (DEV-327) means for a session: one starting elsewhere because of it says so in its
 * thread, and one running on it moves on to the agent's next allowed account once its turn is over, saying both.
 */

/** Where a session on a paused account goes: the same model, on another account of its agent. */
export interface PausedMove {
  readonly threadId: string
  readonly agentId: string
  readonly accountId: string
  readonly model?: string
  readonly effort?: string
  /** It carries on as the lead it stood in for, if it did, and with the effort it had. */
  readonly keepStandIn: true
  readonly said: string
}

/**
 * Where a session starts on another account because one is paused, the thread says so, once: the one its last session was
 * on, or, where the project stays on the agent's first account, that one, as the next one allowed counts as the first. A
 * thread already on the account it starts on says nothing.
 */
export const saySkipped = (
  thread: { readonly projectId: ProjectId; readonly threadId: string },
  sessionId: string,
  agentId: string,
  account: { readonly id: string },
  model: string | undefined,
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const limits = yield* Limits
    const [before] = yield* sql<{ accountId: string | null }>`
      SELECT account_id FROM provider_sessions
      WHERE thread_id = ${thread.threadId} AND agent_id = ${agentId} AND id != ${sessionId}
      ORDER BY started_at DESC, rowid DESC LIMIT 1`
    if (before?.accountId === account.id) return
    const left = before?.accountId != null && (yield* limits.pausedAccount(before.accountId)) ? before.accountId : undefined
    const first =
      left !== undefined || (yield* limits.rotates(thread.projectId))
        ? undefined
        : Option.getOrUndefined(yield* limits.first(agentId, thread.projectId))
    const paused = left ?? (first?.paused === true ? first.id : undefined)
    if (paused === undefined) return
    const from = yield* limits.named(agentId, model ?? null, paused)
    const to = yield* limits.named(agentId, model ?? null, account.id)
    yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
      source: 'runtime',
      severity: 'info',
      title: `${from.agent} is paused, so ${to.agent} takes ${left === undefined ? 'the work as the first account' : 'over'}.`,
    })
  }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not say a paused account was skipped', cause)))

/**
 * Where a live session on a paused account moves to: none where its account isn't paused, and `held` where it is and no other
 * account can take the session's model, so its turn is never sent to the one the person paused.
 */
const moveOf = (running: Running) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const accounts = yield* Accounts
    const limits = yield* Limits
    const agentId = running.entry.definition.id
    const held = yield* accounts.get(running.account.id).pipe(Effect.catchTag('NotFound', () => Effect.succeed(undefined)))
    if (held === undefined || !held.paused) return undefined
    const [now] = yield* sql<{ model: string | null; effort: string | null }>`
      SELECT model, effort FROM provider_sessions WHERE id = ${running.sessionId}`
    const model = now?.model ?? undefined
    const next = yield* limits
      .pick({
        agentId,
        projectId: running.thread.projectId,
        threadId: running.thread.threadId,
        ...(model === undefined ? {} : { model }),
      })
      .pipe(Effect.catchTag('NotFound', () => Effect.succeed(undefined)))
    if (next === undefined || next.id === held.id || next.paused) return 'held' as const
    const from = yield* limits.named(agentId, model ?? null, held.id)
    const to = yield* limits.named(agentId, model ?? null, next.id)
    const move: PausedMove = {
      threadId: running.thread.threadId,
      agentId,
      accountId: next.id,
      ...(model === undefined ? {} : { model }),
      ...(now?.effort == null ? {} : { effort: now.effort }),
      keepStandIn: true,
      said: `${from.agent} is paused, so ${to.agent} takes over.`,
    }
    return move
  })

/**
 * A live session on a paused account, its turn over: what waits is handed, from its next turn, to the agent's next allowed
 * account on the same model, in a new session from a brief as when an account runs out (`move`, Sessions' switch). Where no
 * other account of the agent is open, nothing moves (its agent, with every account paused, is off, which Sessions' leaving
 * handles). The move to run, where there is one, or `held`: paused, and nowhere to go. `current`: whether this is still the thread's session, as a move that
 * failed leaves it ready for its next turn.
 */
export const leavePaused = <A, E>(running: Running, move: (to: PausedMove) => Effect.Effect<A, E, Store>, current: () => boolean) =>
  moveOf(running).pipe(
    Effect.map((to) =>
      to === undefined || to === 'held'
        ? to
        : move(to).pipe(
            Effect.catchCause((cause) =>
              Effect.suspend(() => {
                if (current()) running.handover = 'none'
                return Effect.logWarning('Could not move a session off a paused account', cause)
              }),
            ),
            Effect.asVoid,
          ),
    ),
    // Unreadable: held, as paused is the safe side to be on.
    Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not move a session off a paused account', cause), 'held' as const)),
  )

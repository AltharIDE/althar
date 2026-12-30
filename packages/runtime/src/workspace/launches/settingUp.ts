import { Deferred, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { makeKeyedLock } from '../../kit/background/keyedLock'

/*
 * One thing at a time in a task's folder that gets it ready or takes it
 * away: its setup, or its going, torn down first (teardowns.ts). As it
 * goes, or its task settles, the setup under way is stopped and waited for,
 * with those that wait to run after it, so nothing they start comes up
 * once the folder is torn down. One asked for meanwhile waits, and finds
 * the folder gone, or sets it up again where it stayed.
 */

/** A setup asked for: `stop` stops it, or keeps it from beginning. */
interface Asked {
  readonly stop: Deferred.Deferred<void>
  stopped: boolean
  underWay: boolean
}

const locks = makeKeyedLock()

/** The setups asked for and not over, by their folders. */
const asked = new Map<string, Set<Asked>>()

const underWay = (folderId: string) => [...(asked.get(folderId) ?? [])].find((one) => one.underWay)

/** Whether a folder's setup is under way now. */
export const isSettingUp = (folderId: string) => underWay(folderId) !== undefined

/** Whether a folder's setup under way is being stopped, rather than Althar. */
export const isStoppingSetup = (folderId: string) => underWay(folderId)?.stopped === true

/** Runs a folder's setup once no other of it runs. None where it was stopped, or never began, as the folder goes or its task settled. */
export const settingUp = <A, E, R>(folderId: string, setup: Effect.Effect<A, E, R>): Effect.Effect<Option.Option<A>, E, R> =>
  Effect.acquireUseRelease(
    Effect.sync(() => {
      const one: Asked = { stop: Deferred.makeUnsafe<void>(), stopped: false, underWay: false }
      asked.set(folderId, (asked.get(folderId) ?? new Set()).add(one))
      return one
    }),
    (one) =>
      locks.withLock(
        folderId,
        Effect.gen(function* () {
          if (one.stopped) return Option.none()
          one.underWay = true
          const over = yield* Deferred.make<void>()
          return yield* Effect.raceFirst(
            Effect.asSome(setup).pipe(Effect.ensuring(Deferred.succeed(over, undefined))),
            // Stopped, it is over only once what it had started is.
            Effect.as(Deferred.await(one.stop), Option.none()),
          ).pipe(Effect.tap((ran) => (Option.isNone(ran) ? Deferred.await(over) : Effect.void)))
        }),
      ),
    (one) =>
      Effect.sync(() => {
        const left = asked.get(folderId)
        left?.delete(one)
        if (left?.size === 0) asked.delete(folderId)
      }),
  )

/** Runs `work`, which takes a folder away, once its setup is stopped, with none beginning meanwhile. */
export const whileItGoes = <A, E, R>(folderId: string, work: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> =>
  Effect.suspend(() => {
    for (const one of asked.get(folderId) ?? []) {
      one.stopped = true
      Deferred.doneUnsafe(one.stop, Effect.void)
    }
    return locks.withLock(folderId, work)
  })

/** Stops the setups of a task's folders as it settles, or a project's as it is removed, and waits for them. Never fails. */
export const stopSetups = (of: { readonly taskId: string } | { readonly projectId: string }) =>
  Effect.gen(function* () {
    if (asked.size === 0) return
    const sql = yield* SqlClient.SqlClient
    const theirs = 'taskId' in of ? sql`task_id = ${of.taskId}` : sql`project_id = ${of.projectId}`
    const folders = yield* sql<{ id: string }>`SELECT id FROM folders WHERE ${theirs}`
    yield* Effect.forEach(folders, ({ id }) => whileItGoes(id, Effect.void), { concurrency: 'unbounded', discard: true })
  }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not stop the setups of what is over', cause)))

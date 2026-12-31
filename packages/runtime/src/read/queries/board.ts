import type { BoardSnapshot } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { boardRows } from './boardProjections'
import { settledDrafts } from '../../workspace/tasks/settledDrafts'
import type { Queries } from './queries'
import { callsIn } from './calls'
import type { Cards } from './cards'
import { AT_ONCE, type QueriesKit, SETTLED_SHOWN } from './kit'

/** A project's board: its tasks, each as its card, and the calls that wait on the person; and its settled tasks, a page at a time. */
export const boardReads = (
  { run, onReaders, sharing, instance, cursor, readAt, forget, settledCards }: QueriesKit,
  { getProjected, onBoard }: Cards,
) => {
  /** A project's board: its tasks, each as its card, and every call that waits on the person. */
  const board = (projectId: string, cached = false) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const at = yield* cached ? cursor : readAt
      const rows = yield* boardRows(projectId, instance.deviceId, SETTLED_SHOWN, cached)
      const [counted] = yield* sql<{
        total: number
      }>`SELECT COUNT(*) AS total FROM tasks WHERE project_id = ${projectId} AND state IN ('done', 'abandoned')`
      const tasks = yield* Effect.forEach(rows, cached ? (row) => getProjected(row) : onBoard, { concurrency: AT_ONCE })
      // Only what the board still shows is kept.
      const shown = new Set(rows.map((row) => `${row.id}:${row.settledAt}`))
      for (const key of settledCards.keys()) if (!shown.has(key)) settledCards.delete(key)
      const onIt = new Set(rows.map((row) => row.id))
      forget((owner) => owner.projectId === projectId && !onIt.has(owner.taskId))
      const calls = yield* callsIn(projectId)
      const cards = tasks.flat()
      const drafts = yield* settledDrafts(projectId)
      return {
        cursor: at,
        tasks: cards,
        calls: calls.map((one) => one.call),
        settledTotal: counted?.total ?? 0,
        ...(drafts.length === 0 ? {} : { drafts }),
      } satisfies BoardSnapshot
    })

  /** The next page of a project's settled tasks, older than the one settled at `before` (`taskId` breaking a tie), most recent first. */
  const olderSettled = (projectId: string, before: string, taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const rows = yield* sql<{
        id: string
        state: string
        createdAt: string
        settledAt: string | null
      }>`
        SELECT id, state, created_at, settled_at FROM tasks
        WHERE project_id = ${projectId} AND state IN ('done', 'abandoned')
          AND (settled_at < ${before} OR (settled_at = ${before} AND id < ${taskId}))
        ORDER BY settled_at DESC, id DESC LIMIT ${SETTLED_SHOWN}`
      const tasks = yield* Effect.forEach(rows, onBoard, { concurrency: AT_ONCE })
      return tasks.flat()
    })

  const boards = sharing<Effect.Success<ReturnType<typeof board>>, Effect.Error<ReturnType<typeof board>>>()

  return {
    board: (projectId, cached = false) => run(onReaders(boards(`${projectId} ${cached}`, board(projectId, cached)))),
    olderSettled: (projectId, before, taskId) => run(onReaders(olderSettled(projectId, before, taskId))),
  } satisfies Partial<Queries['Service']>
}

import type { TaskSummary } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { issueCardsWaiting } from '../../workspace/tasks/kinds'
import { NotFound } from '../../kit/errors/errors'
import type { Queries } from './queries'
import { type QueriesKit, SHOWN_BRANCH } from './kit'

/** A project's tasks, and one task, as a list names them. */
export const taskReads = ({ run, onReaders, instance, cursor, live }: QueriesKit) => {
  const taskRows = (where: { readonly projectId?: string; readonly taskId?: string }) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<TaskSummary>`
        SELECT k.id, k.project_id, k.title, k.slug, t.id AS thread_id, k.state, ${sql.unsafe(SHOWN_BRANCH)},
          (SELECT s.agent_id FROM provider_sessions s WHERE s.thread_id = t.id AND s.state IN (${sql.unsafe(live)})
            ORDER BY s.started_at DESC LIMIT 1) AS agent_id,
          (SELECT count(*) FROM attention_requests a WHERE a.task_id = k.id AND a.state = 'open') + ${sql.unsafe(issueCardsWaiting('k'))} AS waiting,
          k.created_at
        FROM tasks k
        JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        LEFT JOIN workspaces w ON w.id = (SELECT f.id FROM workspaces f JOIN repository_bindings fb ON fb.id = f.binding_id WHERE f.task_id = k.id AND f.device_id = ${instance.deviceId} ORDER BY fb.created_at, fb.rowid LIMIT 1)
        WHERE ${where.taskId === undefined ? sql`k.project_id = ${where.projectId ?? ''}` : sql`k.id = ${where.taskId}`}
        ORDER BY k.created_at DESC, k.id DESC`
    })

  return {
    tasks: (projectId) =>
      run(
        onReaders(
          Effect.gen(function* () {
            const at = yield* cursor
            return { cursor: at, tasks: yield* taskRows({ projectId }) }
          }),
        ),
      ),
    task: (taskId) =>
      run(
        onReaders(
          Effect.flatMap(taskRows({ taskId }), ([row]) =>
            row === undefined ? Effect.fail(new NotFound({ kind: 'task', id: taskId })) : Effect.succeed(row),
          ),
        ),
      ),
  } satisfies Partial<Queries['Service']>
}

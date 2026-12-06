import type { ApiHandlers } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { Effect } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { Agents } from '../store/instance/config'
import { modelNamer } from '../sessions/briefs/coordinatorNews'
import { teamChanges, teamLine } from '../workflow/plans/teamWords'
import { addItem } from '../store/threads/threads'
import type { Instance } from '../store/instance/instance'
import { Models } from '../agents/models/models'
import { Queries } from '../read/queries/queries'
import { TaskActions } from '../coordinator/taskActions'
import { Helpers } from '../coordinator/helpers'
import { Runs } from '../workflow/runs/runs'
import { Sessions } from '../sessions/sessions'
import { stopWaiting } from '../workspace/tasks/waits'
import type { ApiKit } from './kit'

/**
 * The coordinator's own thread and the team on a task: its thread, forgetting its conversation, the cards it asks the person.
 * Who leads and reviews, helpers, a task waiting for another, and the branch a task works toward.
 */
export const coordinatorHandlers = ({ actorId, api, envelope, identity }: ApiKit) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const queries = yield* Queries
    const models = yield* Models
    const helpers = yield* Helpers
    const runs = yield* Runs
    const sql = yield* SqlClient.SqlClient
    // What bringing a task's removed folder back needs (ADR-056).
    const folderStore = yield* Effect.context<SqlClient.SqlClient | Ledger | Instance | SecureRandom.SecureRandom>()
    const agents = yield* Agents
    const taskActions = yield* TaskActions
    return {
      AnswerTaskAsk: ({ itemId, yes }) => api(taskActions.answer(itemId, yes, actorId)),
      ForgetConversation: ({ commandId, threadId }) =>
        api(
          Effect.flatMap(envelope('thread.forget_conversation', { threadId }, commandId), (made) =>
            sessions.forget({ envelope: made, threadId }),
          ),
        ),
      GetCoordinator: ({ projectId, before, limit }) =>
        api(queries.coordinator(projectId, { ...(before === undefined ? {} : { before }), ...(limit === undefined ? {} : { limit }) })),
      // Its plan, waiting for nothing else now, starts as planned: the countdown hears the record change.
      StopWaiting: ({ taskId, on }) => api(Effect.asVoid(Effect.provideContext(stopWaiting({ taskId, on, actorId }), folderStore))),
      ChangeTeam: ({ taskId, steps }) =>
        api(
          Effect.gen(function* () {
            // A socket may change a task's team, but not take off a review under way or the one after its merge: the person's word.
            const changed = yield* runs.changeTeam({ taskId, steps, actorId: actorId, word: identity.role !== 'socket' })
            const named = yield* modelNamer.pipe(Effect.provideService(Agents, agents), Effect.provideService(Models, models))
            const [thread] = yield* sql<{ id: string; projectId: ProjectId }>`
                SELECT id, project_id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
            if (thread === undefined) return
            // Each change, said in the task's thread as the person made it.
            for (const line of teamChanges(changed, named))
              yield* Effect.provideContext(
                addItem({ projectId: thread.projectId, threadId: thread.id }, 'notice', {
                  source: 'runtime',
                  severity: 'info',
                  title: `You ${teamLine(line)}`,
                }),
                folderStore,
              )
          }),
        ),
      WorkToward: ({ taskId, toward }) => api(runs.workToward({ taskId, toward })),
      StopHelper: ({ taskId, helper }) => api(Effect.asVoid(helpers.stop({ taskId, helper, by: 'person' }))),
    } satisfies Partial<ApiHandlers>
  })

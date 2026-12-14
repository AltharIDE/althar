import type { ApiHandlers } from '@althar/contracts'
import { Effect } from 'effect'

import { Queries } from '../read/queries/queries'
import { findTasks } from '../workspace/tasks/search'
import { searchDocuments } from '../read/finder/searchDocuments'
import { findDocuments } from '../read/finder/finderIndex'
import { searchFiles } from '../read/finder/searchFiles'
import { Sessions } from '../sessions/sessions'
import { seeTaskDiff } from '../workspace/tasks/diffSeen'
import type { ApiKit } from './kit'

/**
 * Finding and reading what work touched: searching tasks, documents and files, and the code a thread names.
 * A task's diff, its review findings and the line comments on it.
 */
export const searchHandlers = ({ api }: ApiKit) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const queries = yield* Queries
    return {
      GetSearchDocuments: ({ after, search }) =>
        api(
          Effect.gen(function* () {
            const working = new Set((yield* sessions.onTasks).flatMap((one) => (one.turnRunning ? [one.taskId] : [])))
            return yield* search === undefined ? searchDocuments(after, working) : findDocuments(search, working)
          }),
        ),
      GetSearchFiles: ({ threadId }) => api(Effect.flatMap(queries.codeRoots(threadId), searchFiles)),
      SearchTasks: ({ projectId, text, limit }) =>
        api(
          Effect.gen(function* () {
            const working = new Set((yield* sessions.onTasks).flatMap((session) => (session.turnRunning ? [session.taskId] : [])))
            const input = { text, ...(projectId === undefined ? {} : { projectId }), ...(limit === undefined ? {} : { limit }) }
            return { tasks: yield* findTasks(input, working) }
          }),
        ),
      FindCode: ({ threadId, messages }) => api(queries.findCode(threadId, messages)),
      ReadCode: ({ threadId, path, commit, line, image }) =>
        api(image === true ? queries.readCodeImage(threadId, path) : queries.readCode(threadId, path, commit, line)),
      GetFileDiff: ({ taskId, path, untouched, from }) =>
        api(
          from === undefined || from.kind === 'base' || untouched === true
            ? queries.fileDiff(taskId, path, untouched === true)
            : queries.fileSince(taskId, path, from),
        ),
      GetChangedFiles: ({ taskId, from }) => api(queries.changedSince(taskId, from)),
      GetDiffRanges: ({ taskId, opened }) => api(queries.diffRanges(taskId, opened === true)),
      // The person's look, kept as they open the diff: a command's, not a screen's.
      SeeTaskDiff: ({ taskId }) => api(seeTaskDiff(taskId)),
      GetTaskFindings: ({ taskId, review }) => api(queries.findings(taskId, review)),
      GetLineComments: ({ taskId }) => api(queries.lineComments(taskId)),
    } satisfies Partial<ApiHandlers>
  })

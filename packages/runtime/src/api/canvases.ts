import type { ApiHandlers } from '@althar/contracts'
import { Ledger } from '@althar/persistence-sqlite'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Canvases, deleteCanvas, seeCanvas } from '../coordinator/canvases/canvases'
import { CanvasSaves } from '../coordinator/canvases/canvasSaves'
import { Sessions } from '../sessions/sessions'
import { Tasks } from '../workflow/tasks/tasks'
import type { ApiKit } from './kit'

/**
 * A project's canvases and artifacts: listing, reading and drawing them.
 * Where they're saved to a repository, and saving or not.
 */
export const canvasesHandlers = ({ api, envelope }: ApiKit) =>
  Effect.gen(function* () {
    const canvases = yield* Canvases
    const canvasSaves = yield* CanvasSaves
    const sql = yield* SqlClient.SqlClient
    const sessions = yield* Sessions
    const tasks = yield* Tasks
    const ledger = yield* Ledger
    return {
      ListCanvases: ({ projectId, archived }) => api(canvases.list(projectId, archived === true)),
      // Artifacts whose own chat draws their first version (ADR-104, "Talking to an artifact"), newest first: each shows among
      // the project's artifacts from the moment it starts, until its first canvas.
      ListArtifactsDrawing: ({ projectId }) =>
        api(
          Effect.gen(function* () {
            // At work: mid-turn, a session starting, or first words that no session has taken up yet.
            const turning = new Set((yield* sessions.onTasks).flatMap((one) => (one.turnRunning ? [one.taskId] : [])))
            const rows = yield* sql<{
              taskId: string
              threadId: string
              projectId: string
              title: string
              startedAt: string
              starting: number
            }>`
              SELECT k.id AS task_id, t.id AS thread_id, k.project_id, k.title, k.created_at AS started_at,
                (EXISTS (SELECT 1 FROM provider_sessions s WHERE s.thread_id = t.id AND s.state = 'starting')
                  OR (NOT EXISTS (SELECT 1 FROM provider_sessions s WHERE s.thread_id = t.id)
                    AND EXISTS (SELECT 1 FROM user_inputs i WHERE i.thread_id = t.id AND i.state = 'queued'))) AS starting
              FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
              WHERE k.project_id = ${projectId} AND k.artifact_chat = 1 AND k.artifact_canvas_id IS NULL
                AND k.state IN ('open', 'draft')
              ORDER BY k.created_at DESC, k.id DESC`
            return rows.map(({ starting, ...row }) => ({ ...row, working: starting === 1 || turning.has(row.taskId) }))
          }),
        ),
      GetCanvas: ({ canvasId }) => api(canvases.get(canvasId)),
      GetArtifactsPlace: ({ projectId }) => api(canvasSaves.place(projectId)),
      ListRepositoryFolders: ({ projectId, repositoryId }) => api(canvasSaves.folders(projectId, repositoryId)),
      ReadCanvasText: ({ canvasId, version }) => api(canvases.text(canvasId, version)),
      SetArtifactsHome: ({ projectId, home }) => api(canvasSaves.setHome(projectId, home)),
      SaveCanvas: ({ commandId: _commandId, ...asked }) => api(canvasSaves.save(asked)),
      StopSavingCanvas: ({ canvasId }) => api(canvasSaves.stop(canvasId)),
      DeleteCanvas: ({ commandId, canvasId }) =>
        api(
          Effect.gen(function* () {
            // Its own chat stops first, so it can't publish it again, and doesn't linger as one still drawing.
            const chats = yield* sql<{ id: string }>`
              SELECT id FROM tasks WHERE artifact_chat = 1 AND artifact_canvas_id = ${canvasId} AND state IN ('open', 'draft')`
            for (const chat of chats) {
              const said = yield* envelope('task.abandon', { taskId: chat.id }, commandId)
              yield* tasks.abandon({ envelope: said, taskId: chat.id })
            }
            yield* Effect.provideService(deleteCanvas(canvasId), Ledger, ledger)
          }),
        ),
      SeeCanvas: ({ canvasId, version }) => api(Effect.provideService(seeCanvas(canvasId, version), Ledger, ledger)),
    } satisfies Partial<ApiHandlers>
  })

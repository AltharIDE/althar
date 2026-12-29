import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { Database, taskOfChange } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { postCard } from '../../../src/store/threads/cards'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { touchQuestion } from '../../../src/policy/permissions/questions'
import * as Runtime from '../../../src/runtime'
import { retitleTask } from '../../../src/store/threads/taskTitle'
import { repository, runtime, tick } from '../../support/support'

/*
 * A store the release before this made, read by this one: its keys kept only
 * in JSON, which migration 0110 moves to columns as it opens, its items read
 * through their kinds' schemas (store/threads/itemContent.ts), and its feed's changes with
 * no task or thread kept, which this fills in the background, and a link's
 * state and a step result's step only in JSON, which 0112 moves to columns.
 */

/**
 * What 0110 and those after it added, taken away again, as the store stood before 0110 ran: the migrator applies only
 * what comes after the last it finds, so each later one is undone too, newest first.
 */
const BEFORE_0110 = [
  'DROP INDEX provider_sessions_by_account',
  'DROP INDEX principals_by_subscription',
  'DROP INDEX principals_by_account',
  'ALTER TABLE principals DROP COLUMN signed_in_at',
  'ALTER TABLE principals DROP COLUMN subscription',
  'ALTER TABLE provider_sessions DROP COLUMN worker_id',
  'ALTER TABLE account_statuses DROP COLUMN worker_id',
  'ALTER TABLE account_statuses DROP COLUMN pool',
  'ALTER TABLE account_statuses DROP COLUMN provider',
  'DELETE FROM schema_migrations WHERE migration_id = 131',
  'DROP TABLE board_cards_as_of',
  'DELETE FROM schema_migrations WHERE migration_id = 130',
  'DROP INDEX record_events_no_report',
  'DROP INDEX thread_items_pictures',
  'DROP INDEX observations_bots',
  'DROP TRIGGER tool_call_stop_gone',
  'DROP TRIGGER tool_call_stopped_later',
  'DROP TRIGGER tool_call_stopped',
  'DROP TABLE tool_call_stops',
  'DELETE FROM schema_migrations WHERE migration_id = 129',
  'DROP TABLE approvers',
  'DELETE FROM schema_migrations WHERE migration_id = 128',
  'ALTER TABLE automation_occurrences DROP COLUMN head',
  'DROP TABLE automation_seen',
  'DELETE FROM schema_migrations WHERE migration_id = 127',
  'ALTER TABLE api_commands RENAME COLUMN workspace_id TO home_id',
  'ALTER TABLE runtime_workspaces RENAME TO runtime_homes',
  "UPDATE runs SET parameters = json_remove(json_set(parameters, '$.homeOnly', json(CASE json_type(parameters, '$.workspaceOnly') WHEN 'true' THEN 'true' ELSE 'false' END)), '$.workspaceOnly') WHERE json_type(parameters, '$.workspaceOnly') IN ('true', 'false')",
  "UPDATE task_plans SET parameters = json_remove(json_set(parameters, '$.homeOnly', json(CASE json_type(parameters, '$.workspaceOnly') WHEN 'true' THEN 'true' ELSE 'false' END)), '$.workspaceOnly') WHERE json_type(parameters, '$.workspaceOnly') IN ('true', 'false')",
  "UPDATE runs SET parameters = json_set(parameters, '$.movingTo.why', replace(json_extract(parameters, '$.movingTo.why'), 'this workspace', 'this home')) WHERE json_extract(parameters, '$.movingTo.why') LIKE '%this workspace%'",
  "UPDATE task_plans SET parameters = json_set(parameters, '$.movingTo.why', replace(json_extract(parameters, '$.movingTo.why'), 'this workspace', 'this home')) WHERE json_extract(parameters, '$.movingTo.why') LIKE '%this workspace%'",
  "UPDATE runs SET parameters = json_set(parameters, '$.movingTo.to', 'home') WHERE json_extract(parameters, '$.movingTo.to') = 'workspace'",
  "UPDATE task_plans SET parameters = json_set(parameters, '$.movingTo.to', 'home') WHERE json_extract(parameters, '$.movingTo.to') = 'workspace'",
  "UPDATE record_events SET payload = json_set(payload, '$.signature', replace(json_extract(payload, '$.signature'), '\"folder\":', '\"workspace\":')) WHERE aggregate_type = 'project' AND type = 'project.preset_offered' AND json_extract(payload, '$.signature') LIKE '%\"folder\":%'",
  "UPDATE presets SET parts = json_remove(json_set(parts, '$.workspace', json_extract(parts, '$.folder')), '$.folder') WHERE json_type(parts, '$.folder') IS NOT NULL",
  "INSERT INTO vocab_aggregate_type (word) VALUES ('workspace')",
  "UPDATE change_log SET aggregate_type = 'workspace' WHERE aggregate_type = 'folder'",
  "UPDATE record_events SET type = 'workspace.' || substr(type, length('folder.') + 1) WHERE type GLOB 'folder.*'",
  "UPDATE record_events SET aggregate_type = 'workspace' WHERE aggregate_type = 'folder'",
  "DELETE FROM vocab_aggregate_type WHERE word = 'folder'",
  'DROP INDEX folder_snapshots_by_folder',
  'CREATE INDEX workspace_snapshots_by_workspace ON folder_snapshots (folder_id, taken_at)',
  'DROP INDEX folder_snapshots_by_attempt',
  'CREATE INDEX workspace_snapshots_by_attempt ON folder_snapshots (node_attempt_id)',
  'DROP INDEX folders_one_per_review',
  'CREATE UNIQUE INDEX workspaces_one_per_review ON folders (task_id, binding_id, device_id, reviewing) WHERE reviewing IS NOT NULL',
  'DROP INDEX folders_one_per_branch',
  'CREATE UNIQUE INDEX workspaces_one_per_branch ON folders (task_id, binding_id, device_id, branch) WHERE reviewing IS NULL',
  'DROP INDEX folders_by_task',
  'CREATE INDEX workspaces_by_task ON folders (task_id)',
  'ALTER TABLE repository_changes RENAME COLUMN folder_id TO workspace_id',
  'ALTER TABLE helpers RENAME COLUMN folder_id TO workspace_id',
  'ALTER TABLE folder_snapshots RENAME COLUMN folder_id TO workspace_id',
  'ALTER TABLE folder_snapshots RENAME TO workspace_snapshots',
  'ALTER TABLE folders RENAME TO workspaces',
  'ALTER TABLE vocab_folder_kind RENAME TO vocab_workspace_kind',
  'ALTER TABLE vocab_folder_state RENAME TO vocab_workspace_state',
  'DELETE FROM schema_migrations WHERE migration_id = 126',
  'DROP INDEX change_log_of_thread',
  'DELETE FROM schema_migrations WHERE migration_id = 125',
  'DROP TABLE change_log_causes',
  "DELETE FROM vocab_aggregate_type WHERE word IN ('model_preference', 'preset', 'client_device')",
  'DELETE FROM schema_migrations WHERE migration_id = 124',
  'DROP TRIGGER change_log_place',
  'DROP TABLE change_log_places',
  'DELETE FROM schema_migrations WHERE migration_id = 123',
  'DROP INDEX pins_latest',
  'DROP TABLE pins',
  'DROP VIEW finder_conversation_source',
  `CREATE VIEW finder_conversation_source AS SELECT t.id AS source_id, t.project_id, t.id AS thread_id, NULL AS task_id, NULL AS item_id,
      p.name || '’s conversation' AS title, '' AS body, '' AS ref, NULL AS url, t.created_at AS changed_at, '' AS state
    FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.kind = 'coordinator'`,
  'DROP INDEX projects_computer',
  'ALTER TABLE projects DROP COLUMN device_id',
  'ALTER TABLE projects DROP COLUMN kind',
  'DELETE FROM schema_migrations WHERE migration_id = 122',
  'ALTER TABLE workspaces DROP COLUMN toward_opening',
  'ALTER TABLE workspaces DROP COLUMN toward_asked_id',
  'ALTER TABLE workspaces DROP COLUMN toward_asked',
  'DELETE FROM schema_migrations WHERE migration_id = 121',
  'DROP TABLE instructions',
  'DELETE FROM schema_migrations WHERE migration_id = 120',
  'ALTER TABLE helpers DROP COLUMN unanswered',
  'ALTER TABLE helpers DROP COLUMN let_go_at',
  'ALTER TABLE helpers DROP COLUMN asked_at',
  'ALTER TABLE helpers DROP COLUMN asks',
  'DELETE FROM schema_migrations WHERE migration_id = 119',
  'ALTER TABLE decisions DROP COLUMN sender_device_id',
  'ALTER TABLE decisions DROP COLUMN sender_kind',
  'DELETE FROM schema_migrations WHERE migration_id = 118',
  'ALTER TABLE review_drafts DROP COLUMN instructions',
  'DELETE FROM schema_migrations WHERE migration_id = 117',
  'DROP INDEX thread_items_merge_lines',
  'DELETE FROM schema_migrations WHERE migration_id = 116',
  'DROP TABLE agent_blocks',
  'DELETE FROM schema_migrations WHERE migration_id = 115',
  'ALTER TABLE threads DROP COLUMN worker_mcp_missing',
  'DELETE FROM schema_migrations WHERE migration_id = 114',
  'ALTER TABLE user_inputs DROP COLUMN held_for_person',
  'DELETE FROM schema_migrations WHERE migration_id = 113',
  'DROP INDEX thread_items_steps',
  'ALTER TABLE thread_items DROP COLUMN step',
  'DROP INDEX external_links_by_state',
  'ALTER TABLE external_links DROP COLUMN state',
  'DROP TABLE change_log_history',
  'DROP TABLE change_log_of',
  'DELETE FROM schema_migrations WHERE migration_id = 112',
  'ALTER TABLE thread_goals DROP COLUMN set_by',
  'DELETE FROM schema_migrations WHERE migration_id = 111',
  'DROP INDEX thread_items_by_subject',
  'ALTER TABLE thread_items DROP COLUMN subject_id',
  "CREATE INDEX thread_items_task_cards ON thread_items (json_extract(content, '$.taskId')) WHERE kind = 'task'",
  'DROP INDEX attention_requests_by_thread',
  'DROP INDEX attention_requests_by_session',
  'ALTER TABLE attention_requests DROP COLUMN thread_id',
  'ALTER TABLE attention_requests DROP COLUMN provider_session_id',
  'DELETE FROM schema_migrations WHERE migration_id = 110',
  // The earlier release kept no record of a successful foreign key check.
  'PRAGMA user_version = 0',
]

describe('a store the release before made', () => {
  it.live('reads its task’s card, the questions in the coordinator’s thread, the call waiting, its links and its feed', () =>
    Effect.acquireUseRelease(
      Effect.sync(() => mkdtempSync(join(tmpdir(), 'althar-before-'))),
      (directory) =>
        Effect.gen(function* () {
          const database = join(directory, 'profile.sqlite')
          const layer = () => Queries.layer.pipe(Layer.provideMerge(runtime(database, {}, { countdown: Duration.hours(1) })))
          // A project, its coordinator's thread and a draft, whose card the thread shows.
          const made = yield* Effect.gen(function* () {
            const projects = yield* Projects
            const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
            const threadId = yield* (yield* Coordinator).thread(project.projectId)
            const task = yield* projects.createTask({
              envelope: yield* Runtime.envelope('task.create', {}),
              projectId: project.projectId,
              title: 'Retry checkout',
              draft: true,
            })
            yield* postCard(project.projectId as ProjectId, task.taskId)
            return { projectId: project.projectId, threadId, taskId: task.taskId }
          }).pipe(Effect.provide(Layer.fresh(layer())))

          // As the release before kept it: the card's task, and a question's call, thread and session, only in their JSON.
          const attentionId = `attn_${'a'.repeat(32)}`
          const answeredId = `attn_${'e'.repeat(32)}`
          yield* Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            for (const statement of BEFORE_0110) yield* sql.unsafe(statement)
            const [last] = yield* sql<{ sequence: number; createdAt: string }>`
              SELECT max(sequence) AS sequence, max(created_at) AS created_at FROM thread_items WHERE thread_id = ${made.threadId}`
            const createdAt = last?.createdAt ?? '2026-11-30T10:00:00.000Z'
            const fields = [{ id: 'region', question: 'Which region?', type: 'text', options: [], multiple: false, required: true }]
            const itemId = `item_${'b'.repeat(32)}`
            yield* sql`INSERT INTO thread_items ${sql.insert({
              id: itemId,
              projectId: made.projectId,
              threadId: made.threadId,
              sequence: (last?.sequence ?? 0) + 1,
              kind: 'question',
              // A field it kept of another shape is read as absent, not as a broken question.
              content: JSON.stringify({ attentionId, message: 'Where should it run?', toolCallId: 7, fields }),
              createdAt,
            })}`
            yield* sql`INSERT INTO attention_requests ${sql.insert({
              id: attentionId,
              projectId: made.projectId,
              kind: 'question',
              payload: JSON.stringify({
                threadId: made.threadId,
                sessionId: '',
                itemId,
                toolCallId: null,
                message: 'Where should it run?',
                fields,
              }),
              state: 'open',
              createdAt,
            })}`
            // A question the person answered, whose decision kept no more than who answered it.
            const [home] = yield* sql<{ personId: string }>`SELECT person_id FROM runtime_homes`
            const answeredItem = `item_${'e'.repeat(32)}`
            yield* sql`INSERT INTO thread_items ${sql.insert({
              id: answeredItem,
              projectId: made.projectId,
              threadId: made.threadId,
              sequence: (last?.sequence ?? 0) + 2,
              kind: 'question',
              content: JSON.stringify({ attentionId: answeredId, message: 'Which region did it run in?', toolCallId: null, fields }),
              createdAt,
            })}`
            yield* sql`INSERT INTO attention_requests ${sql.insert({
              id: answeredId,
              projectId: made.projectId,
              kind: 'question',
              payload: JSON.stringify({
                threadId: made.threadId,
                sessionId: '',
                itemId: answeredItem,
                toolCallId: null,
                message: 'Which region did it run in?',
                fields,
                answers: { region: { values: [], words: 'eu-west' } },
              }),
              state: 'answered',
              createdAt,
              answeredAt: createdAt,
            })}`
            yield* sql`INSERT INTO decisions ${sql.insert({
              id: `dec_${'f'.repeat(32)}`,
              projectId: made.projectId,
              attentionRequestId: answeredId,
              outcome: 'answer',
              reason: 'eu-west',
              decidedByActorId: home?.personId ?? '',
              decidedAt: createdAt,
            })}`
            // Its task's lead's report, its step only in its JSON.
            const [own] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${made.taskId} AND kind = 'task'`
            yield* sql`INSERT INTO thread_items ${sql.insert({
              id: `item_${'d'.repeat(32)}`,
              projectId: made.projectId,
              threadId: own?.id ?? '',
              sequence: 1000,
              kind: 'step_result',
              content: JSON.stringify({ step: 'implement', round: 1, summary: 'Retried the checkout.' }),
              createdAt,
            })}`
            // Its task's pull request, its state only in what was last seen of it.
            yield* sql`INSERT INTO external_links ${sql.insert({
              id: `xlink_${'c'.repeat(32)}`,
              projectId: made.projectId,
              taskId: made.taskId,
              product: 'github',
              kind: 'change',
              externalId: '12',
              ref: 'meridian/api#12',
              key: '#12',
              url: 'https://github.test/meridian/api/pull/12',
              snapshot: JSON.stringify({ number: 12, state: 'merged', url: 'https://github.test/meridian/api/pull/12' }),
              createdAt,
              updatedAt: createdAt,
            })}`
          }).pipe(Effect.provide(Layer.fresh(Database.layer({ filename: database }))))

          // This release opens it, and reads what it finds by the columns the keys moved to.
          yield* Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const queries = yield* Queries
            const [card] = yield* sql<{ subjectId: string | null }>`
              SELECT subject_id FROM thread_items WHERE thread_id = ${made.threadId} AND kind = 'task'`
            assert.strictEqual(card?.subjectId, made.taskId)
            const { items } = yield* queries.coordinator(made.projectId)
            const shown = items.flatMap((item): ReadonlyArray<Readonly<Record<string, unknown>>> =>
              item.kind === 'task'
                ? [{ kind: item.kind, taskId: item.content.taskId }]
                : item.kind === 'question'
                  ? [{ kind: item.kind, state: item.content.state, message: item.content.message, toolCallId: item.content.toolCallId }]
                  : [],
            )
            assert.deepStrictEqual(shown, [
              { kind: 'task', taskId: made.taskId },
              { kind: 'question', state: 'open', message: 'Where should it run?', toolCallId: null },
              { kind: 'question', state: 'answered', message: 'Which region did it run in?', toolCallId: null },
            ])
            // The answer given before decisions kept where says nothing of where, and its decision keeps neither.
            const answered = items.find((item) => item.kind === 'question' && item.content.attentionId === answeredId)
            assert.notProperty(answered?.content ?? {}, 'answeredFrom')
            assert.deepStrictEqual(
              yield* sql`SELECT sender_kind, sender_device_id FROM decisions WHERE attention_request_id = ${answeredId}`,
              [{ senderKind: null, senderDeviceId: null }],
            )
            const { calls } = yield* queries.waiting
            assert.deepInclude(
              calls.map((call) => ({ id: call.id, threadId: call.threadId })),
              { id: attentionId, threadId: made.threadId },
            )
            // Written again as its call moves on, it keeps what it kept of another shape.
            yield* touchQuestion(attentionId)
            const [question] = yield* sql<{ revision: number; toolCallId: unknown }>`
              SELECT revision, json_extract(content, '$.toolCallId') AS tool_call_id FROM thread_items WHERE id = ${`item_${'b'.repeat(32)}`}`
            assert.deepStrictEqual(question, { revision: 2, toolCallId: 7 })
            // Its pull request is read by the state it moved to, kept in its snapshot too.
            const [link] = yield* sql<{ state: string | null; kept: string | null }>`
                SELECT state, json_extract(snapshot, '$.state') AS kept FROM external_links WHERE task_id = ${made.taskId}`
            assert.deepStrictEqual(link, { state: 'merged', kept: 'merged' })
            // Its lead's report is found by its step.
            const [report] = yield* sql<{ step: string | null }>`SELECT step FROM thread_items WHERE id = ${`item_${'d'.repeat(32)}`}`
            assert.deepStrictEqual(report, { step: 'implement' })

            // Its feed reads the same before its history is filled in the background and after, the thread of each
            // change as a window follows it and the task as the card watcher does.
            const [{ unfilledBefore } = { unfilledBefore: 0 }] = yield* sql<{ unfilledBefore: number }>`
              SELECT unfilled_before FROM change_log_history`
            assert.isAbove(unfilledBefore, 1)
            const feed = Effect.gen(function* () {
              const changes = yield* queries.changesSince(0, 1000)
              assert.strictEqual(new Set(changes.map((change) => change.cursor)).size, changes.length)
              const tasks = yield* sql<{ cursor: number; taskId: string | null }>`
                SELECT c.cursor, ${sql.unsafe(taskOfChange)} AS task_id FROM change_log c ORDER BY c.cursor`
              return changes.map((change, n) => ({
                cursor: change.cursor,
                threadId: change.threadId,
                taskId: tasks[n]?.cursor === change.cursor ? tasks[n]?.taskId : 'not read',
              }))
            })
            const [own] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${made.taskId} AND kind = 'task'`
            const before = yield* feed
            const history = before.filter((change) => change.cursor < unfilledBefore)
            assert.includeDeepMembers(
              history.map((change) => ({ taskId: change.taskId, threadId: change.threadId })),
              [
                // The project: no task's and in no thread.
                { taskId: null, threadId: null },
                // The task, in its own thread.
                { taskId: made.taskId, threadId: own?.id ?? 'none' },
                // Its card, in the coordinator's thread.
                { taskId: made.taskId, threadId: made.threadId },
              ],
            )
            yield* tick('Feed.history')
            assert.deepStrictEqual(yield* feed, before)
            const filled = yield* sql<{ cursor: number; taskId: string | null; threadId: string | null }>`
              SELECT cursor, task_id, thread_id FROM change_log_of WHERE cursor < ${unfilledBefore} ORDER BY cursor`
            assert.deepStrictEqual(filled, history)
            assert.deepStrictEqual(yield* sql`SELECT * FROM change_log_history`, [])

            // A change made now carries its task and thread as it is added.
            yield* retitleTask({
              envelope: yield* Runtime.envelope('task.retitle', {}),
              taskId: made.taskId,
              title: 'Retry checkout twice',
            })
            const [latest] = yield* sql<{ aggregateType: string; taskId: string | null; threadId: string | null }>`
              SELECT c.aggregate_type, o.task_id, o.thread_id FROM change_log c JOIN change_log_of o ON o.cursor = c.cursor
              WHERE c.aggregate_type = 'task' ORDER BY c.cursor DESC LIMIT 1`
            assert.deepStrictEqual(latest, { aggregateType: 'task', taskId: made.taskId, threadId: own?.id ?? null })
          }).pipe(Effect.provide(Layer.fresh(layer())))
        }),
      (directory) => Effect.sync(() => rmSync(directory, { recursive: true, force: true })),
    ),
  )
})

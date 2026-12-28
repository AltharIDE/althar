import { execFileSync } from 'node:child_process'
import { join } from 'node:path'
import { backup, DatabaseSync } from 'node:sqlite'
import { setTimeout as sleep } from 'node:timers/promises'

import { Ids, newId, type ProjectId } from '@althar/domain'
import { Database, Ledger } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { backgroundLayer } from '../../../packages/runtime/src/kit/background/background'
import { RuntimeConfig, WebCrypto } from '../../../packages/runtime/src/store/instance/config'
import { Instance } from '../../../packages/runtime/src/store/instance/instance'
import { FollowUps } from '../../../packages/runtime/src/store/records/followUps'
import { timestamp } from '../../../packages/runtime/src/store/records/records'
import { cargoBuilt, rust, typescript } from './compare'
import { folder } from './folders'
import { quiet } from './seeds'

/*
 * What one runtime owed and didn't finish, done by the other once the profile is switched to it
 * (docs/plans/native/runtime.md, 1.6). The person wrote to a task whose lead waits on them, and the runtime stopped
 * before it closed the lead's call and took back what its step waited on outside: whichever opens the profile next does
 * both, once, and writes the same. No agent has a
 * part in it.
 */

/** The TypeScript's store, launch and follow-ups, with none of what follows listening. */
const launch = (filename: string) =>
  FollowUps.layer.pipe(
    Layer.provideMerge(Instance.layer),
    Layer.provideMerge(Ledger.layer),
    Layer.provideMerge(Database.layer({ filename })),
    Layer.provideMerge(WebCrypto),
    Layer.provideMerge(Layer.succeed(RuntimeConfig, { worktreeRoot: folder('switch'), appVersion: 'test', deviceName: 'Host' })),
    Layer.provideMerge(backgroundLayer),
  )

interface Said {
  readonly projectId: ProjectId
  readonly threadId: string
  readonly inputId: string
}

/** The task's step waiting on something outside until long after, which its lead asked for before the person wrote. */
const waitsOutside = (taskId: string, projectId: ProjectId) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const createdAt = '2026-11-30T08:00:00.000Z'
    const instance = yield* Instance
    const [definitionId, workflowVersionId, policyId, runId, runAttemptId, executionId, nodeId, attemptId] = [
      yield* newId(Ids.workflowDefinition),
      yield* newId(Ids.workflowVersion),
      yield* newId(Ids.policy),
      yield* newId(Ids.run),
      yield* newId(Ids.runAttempt),
      yield* newId(Ids.workflowExecution),
      yield* newId(Ids.node),
      yield* newId(Ids.nodeAttempt),
    ]
    yield* sql`INSERT INTO workflow_definitions ${sql.insert({ id: definitionId, name: 'waits', createdAt })}`
    yield* sql`INSERT INTO workflow_versions ${sql.insert({
      id: workflowVersionId,
      definitionId,
      version: 1,
      contentHash: '0'.repeat(64),
      definition: '{}',
      createdAt,
    })}`
    yield* sql`INSERT INTO policies ${sql.insert({
      id: policyId,
      projectId,
      revision: 1_000,
      rules: '{}',
      createdByActorId: instance.personId,
      createdAt,
    })}`
    yield* sql`INSERT INTO runs ${sql.insert({ id: runId, projectId, taskId, workflowVersionId, policyId, state: 'running', createdAt })}`
    yield* sql`INSERT INTO run_attempts ${sql.insert({
      id: runAttemptId,
      projectId,
      runId,
      attemptNumber: 1,
      deviceId: instance.deviceId,
      controllerInstanceId: instance.id,
      state: 'active',
      startedAt: createdAt,
    })}`
    yield* sql`INSERT INTO workflow_executions ${sql.insert({ id: executionId, projectId, runId, workflowVersionId, state: 'running', createdAt })}`
    yield* sql`INSERT INTO nodes ${sql.insert({
      id: nodeId,
      projectId,
      executionId,
      nodeKey: 'implement',
      type: 'agent',
      addedInRevision: 1,
      state: 'running',
      createdAt,
    })}`
    const later = '2099-01-01T00:00:00.000Z'
    const externalWait = {
      reason: 'the release',
      conditions: [{ target: { kind: 'time', at: later }, seen: null }],
      mode: 'all',
      instructionCount: 0,
      since: createdAt,
      deadline: later,
      nextCheck: later,
      lastCheck: null,
      failures: 0,
      error: null,
    }
    yield* sql`INSERT INTO node_attempts ${sql.insert({
      id: attemptId,
      projectId,
      nodeId,
      attemptNumber: 1,
      runAttemptId,
      controllerGeneration: 1,
      state: 'held',
      holdReason: 'external',
      output: JSON.stringify({ externalWait }),
      admittedAt: createdAt,
    })}`
  })

/** The person's words to an open task, with two calls its lead had made for them before, and one it made after. */
const said = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [thread] = yield* sql<{ threadId: string; taskId: string; projectId: ProjectId }>`
    SELECT t.id AS thread_id, k.id AS task_id, k.project_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
    WHERE k.state = 'open' ORDER BY k.id LIMIT 1`
  if (thread === undefined) return assert.fail('no open task')
  const { threadId, taskId, projectId } = thread
  const call = (createdAt: string, why: string) =>
    Effect.flatMap(
      newId(Ids.attentionRequest),
      (id) =>
        sql`INSERT INTO attention_requests ${sql.insert({
          id,
          projectId,
          taskId,
          kind: 'stuck',
          payload: JSON.stringify({ why, detail: 'Which cent?' }),
          state: 'open',
          createdAt,
        })}`,
    )
  yield* call('2026-11-30T09:00:00.000Z', 'waiting_on_person')
  yield* call('2026-11-30T09:01:00.000Z', 'waiting_on_person')
  yield* call('2026-11-30T09:00:30.000Z', 'failed')
  yield* call('2026-11-30T11:00:00.000Z', 'waiting_on_person')
  const inputId = yield* newId(Ids.userInput)
  yield* sql`INSERT INTO user_inputs ${sql.insert({
    id: inputId,
    projectId,
    threadId,
    sequence: 1_000,
    commandId: yield* newId(Ids.command),
    disposition: 'after_current',
    body: 'The nearest one.',
    authorActorId: (yield* Instance).personId,
    state: 'queued',
    acceptedAt: '2026-11-30T10:00:00.000Z',
    senderKind: 'window',
    inputOrigin: 'system',
  })}`
  yield* waitsOutside(taskId, projectId)
  return { projectId, threadId, inputId } satisfies Said
})

/** What was done of it: its work item, the lead's calls, what the record and the feed say of them, and the task's card. */
const doneOn = (database: string, since: number) => {
  const db = new DatabaseSync(database, { readOnly: true })
  try {
    const all = (sql: string): ReadonlyArray<Readonly<Record<string, unknown>>> =>
      db
        .prepare(sql)
        .all()
        .map((row) => ({ ...row }))
    return {
      work: all(
        `SELECT kind, subject_id, payload, state, claimed_by_instance_id, lease_expires_at, attempts, last_error, revision FROM work_items`,
      ),
      calls: all(`SELECT id, payload, state, answered_at IS NOT NULL AS answered, revision FROM attention_requests ORDER BY created_at`),
      record: all(`SELECT type, aggregate_id, aggregate_revision, payload, actor_id, command_id, project_id FROM record_events
        WHERE type LIKE 'attention_request.%' OR type LIKE 'node_attempt.external%' ORDER BY sequence`),
      step: all(`SELECT id, state, hold_reason, output, revision FROM node_attempts`),
      feed: all(`SELECT l.aggregate_type, l.aggregate_id, l.aggregate_revision FROM change_log l WHERE l.cursor > ${since}
        AND (l.aggregate_type = 'attention_request' OR l.aggregate_id IN (SELECT i.id FROM thread_items i
          JOIN threads t ON t.id = i.thread_id AND t.kind = 'coordinator' JOIN attention_requests q ON q.task_id = i.subject_id)) ORDER BY l.cursor`),
    }
  } finally {
    db.close()
  }
}

/** A profile of its own on the store as it stands, what a runtime that stopped at once left in its log with it. */
const copyOf = (database: string) =>
  Effect.promise(async () => {
    const copy = join(folder('switched'), 'althar.sqlite')
    const from = new DatabaseSync(database, { readOnly: true })
    await backup(from, copy)
    from.close()
    return copy
  })

const cursorOf = (database: string) => {
  const db = new DatabaseSync(database, { readOnly: true })
  try {
    return Number(db.prepare('SELECT coalesce(max(cursor), 0) AS cursor FROM change_log').get()?.cursor)
  } finally {
    db.close()
  }
}

/** The profile as each runtime leaves it, once what was owed on it is done or two seconds have gone. */
const openedBy = {
  TypeScript: (database: string, worktreeRoot: string) => Effect.scoped(typescript(database, worktreeRoot)),
  Rust: (database: string, worktreeRoot: string) =>
    Effect.scoped(
      Effect.andThen(
        rust(join(database, '..'), worktreeRoot),
        Effect.promise(async () => {
          for (let looks = 0; looks < 40; looks += 1) {
            if (doneOn(database, 0).work.every((one) => one.state === 'done')) return
            await sleep(50)
          }
        }),
      ),
    ),
} as const

describe('what one runtime owed', () => {
  it.live('is done by the other, and by itself, and either writes the same', () =>
    Effect.gen(function* () {
      const { database, worktreeRoot } = yield* quiet
      // The TypeScript has opened it first, as a runtime that makes no profile needs, and nothing of its start is left to do.
      yield* openedBy.TypeScript(database, worktreeRoot)
      const waiting = yield* copyOf(database)
      const words = yield* Effect.scoped(said.pipe(Effect.provide(launch(waiting))))

      const leftByTypeScript = yield* copyOf(waiting)
      yield* Effect.scoped(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const followUps = yield* FollowUps
          const { projectId, threadId, inputId } = words
          yield* followUps.drop(yield* sql.withTransaction(followUps.owe(projectId, { _tag: 'PersonSaid', threadId, inputId })))
        }).pipe(Effect.provide(launch(leftByTypeScript))),
      )
      const leftByRust = yield* copyOf(waiting)
      execFileSync(cargoBuilt('owe', '-p', 'althar-rt-store', '--example', 'owe'), [
        leftByRust,
        words.projectId,
        words.threadId,
        words.inputId,
      ])

      const all: Record<string, ReturnType<typeof doneOn>> = {}
      for (const [left, by] of [
        [leftByTypeScript, 'TypeScript'],
        [leftByRust, 'Rust'],
      ] as const) {
        const { work } = doneOn(left, 0)
        assert.deepStrictEqual(
          work.map(({ claimed_by_instance_id: holder, lease_expires_at: until, ...one }): Readonly<Record<string, unknown>> => ({
            ...one,
            held: holder !== null && until !== null,
          })),
          [
            {
              kind: 'person_said',
              subject_id: words.inputId,
              payload: JSON.stringify({ threadId: words.threadId, inputId: words.inputId }),
              state: 'claimed',
              attempts: 1,
              last_error: null,
              revision: 1,
              held: true,
            },
          ],
          `left by ${by}`,
        )
        for (const opener of ['TypeScript', 'Rust'] as const) {
          const copy = yield* copyOf(left)
          const since = cursorOf(copy)
          yield* openedBy[opener](copy, worktreeRoot)
          all[`left by ${by}, opened by ${opener}`] = doneOn(copy, since)
        }
      }
      const [first, ...others] = Object.entries(all)
      if (first === undefined) return assert.fail('nothing opened')
      const [, done] = first
      assert.deepStrictEqual(
        done.calls.map((call) => call.state),
        ['answered', 'open', 'answered', 'open'],
      )
      assert.deepStrictEqual(
        done.work.map(({ state, attempts, claimed_by_instance_id }) => [state, attempts, claimed_by_instance_id]),
        [['done', 2, null]],
      )
      assert.deepStrictEqual(
        done.record.map((fact) => fact.type),
        ['attention_request.answered', 'attention_request.answered', 'node_attempt.external_cancelled'],
      )
      for (const [how, its] of others) assert.deepStrictEqual(its, done, `${how}, held to ${first[0]}`)
    }),
  )
})

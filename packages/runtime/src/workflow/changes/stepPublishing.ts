import { existsSync } from 'node:fs'

import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { commitOf } from '../../kit/git/git'
import type { InstanceInfo } from '../../store/instance/instance'
import { taskWorker } from '../../store/plans/workerExecution'
import { change } from '../../store/records/records'
import type { PublishInput, Published, Store } from './changeRecords'
import type { ChangeShippingDependencies, makeChangeShipping } from './shipping'

/*
 * What a run's `publish` step sends (`publishForStep`, workflow/runs/runs.ts): each branch up to the commit it was on as the
 * step first published, kept with its attempt. Tried again, as once the person put right what stopped it, the same goes up,
 * and what was committed since is held for Ship, as it is had the pull request opened the first time. So it is where the run
 * ends with no publishing, as the person going on without it.
 */

/** What a publish attempt keeps as its input. */
const Input = Schema.fromJsonString(Schema.Struct({ heads: Schema.Record(Schema.String, Schema.String) }))

/** What a run whose end stopped before its publish step kept that, keeps of it itself. */
const Parameters = Schema.fromJsonString(Schema.Struct({ sends: Schema.optionalKey(Schema.Record(Schema.String, Schema.String)) }))

/**
 * Whether the task's last run has yet to send what its step was to: its publishing waits on the person, or it was stopped
 * so. What is committed meanwhile is no step's, and nothing but the run sends any of it.
 */
export const stepOwes = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const owing = yield* sql`
      SELECT 1 FROM runs r WHERE r.id = (SELECT id FROM runs WHERE task_id = ${taskId} ORDER BY created_at DESC, rowid DESC LIMIT 1)
        AND r.state IN ('running', 'suspended') AND json_type(r.parameters, '$.ships') IS NULL
        AND (json_type(r.parameters, '$.sends') = 'object' OR EXISTS (SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
          JOIN workflow_executions e ON e.id = n.execution_id
          WHERE e.run_id = r.id AND n.node_key = 'publish' AND json_type(a.input, '$.heads') = 'object'))`
    return owing.length > 0
  })

type Shipping = ReturnType<typeof makeChangeShipping>

export interface StepPublishingDependencies {
  readonly aheadOf: ChangeShippingDependencies['aheadOf']
  readonly asCredited: ChangeShippingDependencies['asCredited']
  readonly behindAny: ChangeShippingDependencies['behindAny']
  readonly holdAfterTurn: Shipping['holdAfterTurn']
  readonly instance: InstanceInfo
  readonly openFrom: Shipping['openFrom']
  readonly overtaken: Shipping['overtaken']
  readonly publish: (input: PublishInput) => Effect.Effect<Published, unknown, Store>
  readonly takeUpIn: (taskId: string) => Effect.Effect<unknown, unknown, Store>
  readonly wakeNow: (taskId: string | null) => void
}

interface Row {
  readonly id: string
  readonly projectId: string
  readonly path: string
  readonly branch: string
}

export const makeStepPublishing = (dependencies: StepPublishingDependencies) => {
  const { aheadOf, asCredited, behindAny, holdAfterTurn, instance, openFrom, overtaken, publish, takeUpIn, wakeNow } = dependencies

  const rowsOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<Row>`
        SELECT id, project_id, path, branch FROM folders WHERE task_id = ${taskId} AND device_id = ${instance.deviceId}
          AND access = 'write' AND state = 'ready' AND branched_at IS NOT NULL ORDER BY created_at, rowid`
    })

  /** What a folder's open pull request has of its branch; none where it has no such pull request, or that can't be told. */
  const thereOf = (row: Row) =>
    Effect.gen(function* () {
      const open = existsSync(row.path) ? yield* openFrom(row) : undefined
      if (open === undefined) return undefined
      const here = yield* aheadOf(row.path, null, [open.sent, open.headSha])
      return here.kind === 'ahead' ? here.from : undefined
    })

  /** The commits a step sends, by folder: what it first was to, `before`, but where that can't go up any more, as its lead having mended the branch since. */
  const headsOf = (taskId: string, before: Readonly<Record<string, string>> | undefined) =>
    Effect.gen(function* () {
      const over = before === undefined ? [] : yield* overtaken(taskId, before)
      const heads: Record<string, string> = {}
      for (const row of yield* rowsOf(taskId)) {
        const pinned = before?.[row.id]
        if (before !== undefined && pinned === undefined) continue
        if (pinned === undefined || over.includes(row.id)) {
          heads[row.id] = yield* commitOf(row.path, `refs/heads/${row.branch}`)
          continue
        }
        // Sent already, by an earlier try or its lead since: nothing older goes there.
        const there = yield* thereOf(row)
        heads[row.id] = there !== undefined && (yield* behindAny(row.path, yield* asCredited(pinned), [there])) ? there : pinned
      }
      return heads
    })

  /** What the run's step was to send: as its last attempt to publish kept it, else as its end did when it stopped before that. */
  const sentBefore = (runId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [last] = yield* sql<{ input: string }>`
        SELECT a.input FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id
        WHERE e.run_id = ${runId} AND n.node_key = 'publish' AND json_type(a.input, '$.heads') = 'object'
        ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1`
      if (last !== undefined) return yield* Schema.decodeUnknownEffect(Input)(last.input)
      const [run] = yield* sql<{ parameters: string }>`SELECT parameters FROM runs WHERE id = ${runId}`
      const { sends } = run === undefined ? {} : yield* Schema.decodeUnknownEffect(Parameters)(run.parameters)
      return sends === undefined ? undefined : { heads: sends }
    })

  /**
   * Keeps what a run whose end stopped before its publishing could, on the run: each branch as it is now, before anything more
   * is committed. A task on a worker has its work there yet, so nothing here says what it was to send.
   */
  const keepSends = (taskId: string, runId: string) =>
    Effect.gen(function* () {
      if ((yield* sentBefore(runId)) !== undefined || (yield* taskWorker(taskId)) !== null) return
      const heads = yield* headsOf(taskId, undefined)
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE runs SET parameters = json_set(parameters, '$.sends', json(${JSON.stringify(heads)})), revision = revision + 1 WHERE id = ${runId}`
    })

  /** Holds for Ship, in every folder, what was committed past what the run's step was to send. None where that isn't known. */
  const holdPastStep = (taskId: string, runId: string) =>
    Effect.gen(function* () {
      const before = yield* sentBefore(runId)
      if (before === undefined) return
      const from: Record<string, string> = {}
      for (const row of yield* rowsOf(taskId)) {
        const pinned = before.heads[row.id]
        if (pinned === undefined) continue
        const sent = yield* asCredited(pinned)
        // Where it was as the step ended, nothing came since, though what is there may not have gone up.
        if (sent.includes(yield* commitOf(row.path, `refs/heads/${row.branch}`))) continue
        const there = yield* thereOf(row)
        from[row.id] = there !== undefined && (yield* behindAny(row.path, sent, [there])) ? there : (sent.at(-1) ?? pinned)
      }
      yield* holdAfterTurn(taskId, from)
    })

  /**
   * Publishes it, at the step's attempt. What it is given is locked for its task. What it opened is asked about once its run
   * says so (`publishes`, workflow/runs/runs.ts), or at once where the rest failed, as one of several repositories.
   */
  const publishStep = (input: PublishInput, attemptId: string) => {
    let one = false
    const opened = () => {
      one = true
    }
    return Effect.gen(function* () {
      yield* takeUpIn(input.taskId)
      const before = yield* sentBefore(input.runId)
      const heads = yield* headsOf(input.taskId, before?.heads)
      yield* change('node_attempts', attemptId, { input: JSON.stringify({ heads }) })
      const published = yield* publish({ ...input, upTo: { attemptId, heads, opened } })
      // Committed since an earlier try, it is held for Ship before anything else can send it.
      if (before !== undefined) yield* holdPastStep(input.taskId, input.runId)
      return published
    }).pipe(Effect.tapCause(() => Effect.sync(() => one && wakeNow(input.taskId))))
  }

  return { holdPastStep, keepSends, publishStep }
}

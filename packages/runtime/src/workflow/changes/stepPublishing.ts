import { existsSync } from 'node:fs'

import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { commitOf } from '../../kit/git/git'
import type { InstanceInfo } from '../../store/instance/instance'
import { change } from '../../store/records/records'
import type { PublishInput, Published, Store } from './changeRecords'
import type { ChangeShippingDependencies, makeChangeShipping } from './shipping'

/*
 * What a run's `publish` step sends (`publishForStep`, workflow/runs/runs.ts): each branch up to the commit it was on as the
 * step first published, kept with its attempt. Tried again, as once the person put right what stopped it, the same goes up,
 * and what was committed since is held for Ship, as it is had the pull request opened the first time.
 */

/** What a publish attempt keeps as its input. */
const Input = Schema.fromJsonString(Schema.Struct({ heads: Schema.Record(Schema.String, Schema.String) }))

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
}

interface Row {
  readonly id: string
  readonly projectId: string
  readonly path: string
  readonly branch: string
}

export const makeStepPublishing = (dependencies: StepPublishingDependencies) => {
  const { aheadOf, asCredited, behindAny, holdAfterTurn, instance, openFrom, overtaken, publish, takeUpIn } = dependencies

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

  /** Publishes it, at the step's attempt. What it is given is locked for its task. */
  const publishStep = (input: PublishInput, attemptId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* takeUpIn(input.taskId)
      const [last] = yield* sql<{ id: string; input: string }>`
        SELECT a.id, a.input FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id
        WHERE e.run_id = ${input.runId} AND n.node_key = 'publish' AND json_type(a.input, '$.heads') = 'object'
        ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1`
      const heads = yield* headsOf(
        input.taskId,
        last === undefined ? undefined : (yield* Schema.decodeUnknownEffect(Input)(last.input)).heads,
      )
      yield* change('node_attempts', attemptId, { input: JSON.stringify({ heads }) })
      const published = yield* publish({ ...input, upTo: { attemptId, heads } })
      // Committed since an earlier try, it is held for Ship before anything else can send it.
      if (last !== undefined && last.id !== attemptId) {
        const from: Record<string, string> = {}
        for (const row of yield* rowsOf(input.taskId)) {
          const pinned = heads[row.id]
          if (pinned !== undefined) from[row.id] = (yield* thereOf(row)) ?? (yield* asCredited(pinned)).at(-1) ?? pinned
        }
        yield* holdAfterTurn(input.taskId, from)
      }
      return published
    })

  return { publishStep }
}

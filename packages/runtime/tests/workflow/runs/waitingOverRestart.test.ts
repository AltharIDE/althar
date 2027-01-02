import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect, type Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Coordinator } from '../../../src/coordinator/coordinator'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Instance } from '../../../src/store/instance/instance'
import { atReset, later, onTestClock, repository, runtime, until } from '../../support/support'

/*
 * A message that waited for its agent's usage limit, with Althar quit meanwhile: at the reset the next launch starts
 * the thread's agent for it, as it was, on the model and effort the person picked (workflow/runs/recovery.ts).
 */

const sessionsOf = (threadId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ agentId: string; model: string | null; effort: string | null; state: string }>`
      SELECT agent_id, model, effort, state FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at, rowid`,
  )

const inputOf = (body: string) =>
  Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ state: string }>`SELECT state FROM user_inputs WHERE body = ${body}`)

const body = 'And how are rates rounded?'

/**
 * A coordinator on the model and effort the person picked, which runs out of usage with a message waiting for its reset;
 * Althar is quit, and `next` is what the launch after it sees.
 */
const leftWaiting = <A, E>(next: (threadId: string, back: number) => Effect.Effect<A, E, Layer.Success<ReturnType<typeof runtime>>>) => {
  const file = join(mkdtempSync(join(tmpdir(), 'althar-waiting-')), 'althar.sqlite')
  const limit: { until: number } = { until: 0 }
  const each = { each: { 'claude-code': { outOfUsage: limit } } }
  const back = later()
  return Effect.gen(function* () {
    const threadId = yield* Effect.gen(function* () {
      const sessions = yield* Sessions
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      yield* (yield* Policies).setUsageLimit(project.projectId, 'wait', (yield* Instance).personId)
      const thread = yield* (yield* Coordinator).thread(project.projectId)
      yield* sessions.start({ threadId: thread, agentId: 'claude-code', model: 'large', effort: 'high' })
      limit.until = back
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: thread, body }),
        threadId: thread,
        body,
        disposition: 'after_current',
      })
      const sql = yield* SqlClient.SqlClient
      yield* until(sql`SELECT id FROM turn_deliveries WHERE error_class = 'usage_limit'`, (rows) => rows.length === 1)
      yield* until(inputOf(body), (rows) => rows[0]?.state === 'queued')
      return thread
    }).pipe(Effect.provide(runtime(file, {}, each)))
    yield* next(threadId, back).pipe(Effect.provide(runtime(file, {}, each)))
  }).pipe(onTestClock)
}

describe('a message that waits for a usage limit over a restart', () => {
  it.effect('goes at the reset to its agent on the model and effort picked', () =>
    leftWaiting((threadId, back) =>
      Effect.gen(function* () {
        const before = yield* sessionsOf(threadId)
        yield* atReset(back)
        yield* until(inputOf(body), (rows) => rows[0]?.state === 'delivered')
        const [first, ...rest] = (yield* sessionsOf(threadId)).slice(before.length - 1)
        assert.deepInclude(first, { agentId: 'claude-code', model: 'large', effort: 'high' })
        assert.lengthOf(rest, 1)
        assert.deepInclude(rest[0], { agentId: 'claude-code', model: 'large', effort: 'high' })
      }),
    ),
  )

  it.effect('goes a while after the reset where its agent couldn’t start at it, in the same launch', () =>
    leftWaiting((threadId, back) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* sql`CREATE TRIGGER no_session BEFORE UPDATE ON provider_sessions WHEN NEW.state = 'active' BEGIN SELECT RAISE(ABORT, 'no'); END`
        yield* atReset(back)
        yield* until(sessionsOf(threadId), (rows) => rows.at(-1)?.state === 'failed')
        assert.deepStrictEqual(yield* inputOf(body), [{ state: 'queued' }])
        yield* sql`DROP TRIGGER no_session`
        yield* TestClock.adjust('10 seconds')
        yield* until(inputOf(body), (rows) => rows[0]?.state === 'delivered')
        const started = (yield* sessionsOf(threadId)).map(({ agentId, model, state }) => [agentId, model, state])
        assert.deepStrictEqual(started, [
          ['claude-code', 'large', 'completed'],
          ['claude-code', 'large', 'failed'],
          ['claude-code', 'large', 'active'],
        ])
      }),
    ),
  )
})

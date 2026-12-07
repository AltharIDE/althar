import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Exit, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { SessionFailed } from '../../src/kit/errors/errors'
import { Queries } from '../../src/read/queries/queries'
import { Sessions } from '../../src/sessions/sessions'
import { homeWith } from '../support/agentHome'
import { runtime, task, until } from '../support/support'

/*
 * A start that goes on says which step it is on (DEV-288): each step the runtime takes to start an agent's session is recorded
 * as it begins, in order, beside the session; one that fails says which step it failed on, in the cause the thread shows.
 */

const home = () =>
  homeWith({
    claude: {
      mcpServers: {
        linear: { type: 'http', url: 'https://mcp.linear.app/mcp' },
        local: { type: 'stdio', command: 'srv' },
      },
    },
  })

const configs = () => ({ agentConfigs: { homeDir: home(), folder: mkdtempSync(join(tmpdir(), 'althar-steps-')), env: {} } })

/** The steps recorded for the session, in the order they began. */
const recorded = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const rows = yield* sql<{ payload: string }>`
    SELECT payload FROM record_events WHERE type = 'provider_session.start_step' ORDER BY sequence`
  return rows.map((row) => JSON.parse(row.payload) as { step: string; servers?: { total: number } })
})

describe('a slow start', () => {
  it.live('records each step as it begins, in order, with the servers it loads', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code' })
      const steps = yield* recorded
      assert.deepStrictEqual(
        steps.map((one) => one.step),
        ['sign_in', 'agent', 'servers', 'model'],
      )
      assert.strictEqual(steps.find((one) => one.step === 'servers')?.servers?.total, 2)
    }).pipe(Effect.provide(runtime(':memory:', {}, { ...configs(), each: { 'claude-code': { slowStart: 30 } } }))),
  )

  it.live('opens the session where it loads no servers of the person’s', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      assert.deepStrictEqual(
        (yield* recorded).map((one) => one.step),
        ['sign_in', 'agent', 'session', 'model'],
      )
    }).pipe(Effect.provide(runtime(':memory:', {}, { each: { codex: { slowStart: 30 } } }))),
  )

  it.live('names the step a failing start stopped on, in the cause the thread shows', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      const exit = yield* Effect.exit(sessions.start({ threadId: created.threadId, agentId: 'claude-code' }))
      assert.isTrue(Exit.isFailure(exit))
      if (Exit.isSuccess(exit)) return
      const failure = exit.cause.reasons.find(Cause.isFailReason)
      assert.isTrue(failure?.error instanceof SessionFailed)
      const summary = (failure?.error as SessionFailed).summary
      assert.isTrue(summary.startsWith('It failed while loading 2 MCP servers. '), summary)
      const sql = yield* SqlClient.SqlClient
      const [failed] = yield* sql<{ payload: string }>`SELECT payload FROM record_events WHERE type = 'provider_session.failed'`
      assert.strictEqual(JSON.parse(failed?.payload ?? '{}').step, 'servers')
    }).pipe(
      Effect.provide(
        runtime(
          ':memory:',
          {},
          {
            ...configs(),
            each: {
              'claude-code': {
                beforeNewSession: async () => {
                  throw new Error('the Linear server never answered')
                },
              },
            },
          },
        ),
      ),
    ),
  )
})

describe('the thread of a start going on', () => {
  it.live('reads the step it is on, and none once it has started', () => {
    let held!: () => void
    const opening = new Promise<void>((resolve) => (held = resolve))
    let entered!: () => void
    const reached = new Promise<void>((resolve) => (entered = resolve))
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const queries = yield* Queries
      const { task: created } = yield* task()
      const started = yield* Effect.forkChild(sessions.start({ threadId: created.threadId, agentId: 'claude-code' }))
      yield* Effect.promise(() => reached)
      const during = yield* until(queries.thread(created.threadId), (snapshot) => snapshot.session?.starting?.step === 'servers')
      assert.strictEqual(during.session?.state, 'starting')
      assert.deepStrictEqual(during.session?.starting?.servers, { total: 2, waiting: ['linear', 'local'] })
      held()
      yield* Fiber.join(started)
      assert.isUndefined((yield* queries.thread(created.threadId)).session?.starting)
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(
              ':memory:',
              {},
              {
                ...configs(),
                each: {
                  'claude-code': {
                    beforeNewSession: async () => {
                      entered()
                      await opening
                    },
                  },
                },
              },
            ),
          ),
        ),
      ),
    )
  })
})

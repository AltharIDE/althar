import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { vi } from 'vitest'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Background } from '../../../src/kit/background/background'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Sessions } from '../../../src/sessions/sessions'
import * as Runtime from '../../../src/runtime'
import { knownModels } from '../../support/knownModels'
import { repository, runtime, until } from '../../support/support'

const refresh = vi.hoisted(() => ({
  watch: false,
  fail: false,
  fetches: 0,
  failures: 0,
  holdRetry: undefined as Promise<void> | undefined,
}))
vi.mock('../../../src/kit/machine/spawner', async (original) => {
  const real = await original<typeof import('../../../src/kit/machine/spawner')>()
  return {
    ...real,
    startApart: (command: import('../../../src/kit/machine/spawner').Command, cap?: number) => {
      if (!refresh.watch || command.command !== 'git' || !command.args.includes('fetch') || !command.args.includes('--prune'))
        return real.startApart(command, cap)
      refresh.fetches += 1
      if (refresh.fetches === 2 && refresh.holdRetry !== undefined) {
        const started = real.startApart(command, cap)
        return { ...started, result: Promise.all([started.result, refresh.holdRetry]).then(([result]) => result) }
      }
      if (!refresh.fail || refresh.failures > 0) return real.startApart(command, cap)
      refresh.failures += 1
      return {
        result: Promise.resolve({
          code: 128,
          signal: null,
          error: null,
          stdout: '',
          over: false,
          stderr: 'fatal: Could not read from remote repository.\n',
        }),
        stop: () => undefined,
      }
    },
  }
})

for (const { rotate, fail, move } of [
  { rotate: false, fail: true, move: false },
  { rotate: true, fail: true, move: false },
  { rotate: true, fail: false, move: false },
  { rotate: true, fail: true, move: true },
])
  it.live(
    move
      ? 'rebuilds the copies before takeover when the host moved during its retry'
      : fail
        ? `carries the coordinator to ${rotate ? 'its next account' : 'the next agent'} while its copies refresh with a failed fetch`
        : 'reuses the refresh already started when the coordinator moves to its next account',
    () => {
      let releaseRetry = () => {}
      const held = move ? new Promise<void>((resolve) => (releaseRetry = resolve)) : undefined
      Object.assign(refresh, { watch: false, fail, fetches: 0, failures: 0, holdRetry: held })
      const home = mkdtempSync(join(tmpdir(), 'althar-takeover-config-'))
      const work = join(home, 'work')
      mkdirSync(work)
      return Effect.gen(function* () {
        const accounts = yield* Accounts
        const account = rotate ? yield* accounts.add({ agentId: 'claude-code', name: 'work', folder: work }) : undefined
        yield* knownModels
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        if (rotate) yield* (yield* Policies).setAccounts(project.projectId, { rotate: true }, (yield* Instance).personId)
        const coordinator = yield* Coordinator
        const threadId = yield* coordinator.thread(project.projectId)
        yield* coordinator.say({
          envelope: yield* Runtime.envelope('thread.send', {}),
          threadId,
          body: 'Is the checkout slow?',
          disposition: 'after_current',
        })
        if (held !== undefined) {
          yield* until(
            Effect.sync(() => refresh.fetches),
            (fetches) => fetches >= 2,
          )
          yield* (yield* Sessions).hostMoved(project.projectId)
          const work = yield* (yield* Background).running
          assert.isFalse(
            work.some((one) => one.name === 'Sessions.copiesMoved'),
            'the retry owns the refresh',
          )
          releaseRetry()
        }
        const sql = yield* SqlClient.SqlClient
        const seen = yield* until(
          Effect.gen(function* () {
            return {
              replies: yield* sql<{ agentId: string; accountId: string; content: string }>`
              SELECT s.agent_id, s.account_id, i.content FROM thread_items i JOIN provider_sessions s ON s.id = i.provider_session_id
              WHERE i.thread_id = ${threadId} AND i.kind = 'agent_message' ORDER BY i.sequence`,
              sessions: yield* sql`SELECT agent_id, state FROM provider_sessions WHERE thread_id = ${threadId}`,
              turns: yield* sql`SELECT state, error_class FROM turn_deliveries WHERE thread_id = ${threadId}`,
              inputs: yield* sql`SELECT state, input_origin FROM user_inputs WHERE thread_id = ${threadId}`,
              notices: yield* sql`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'notice'`,
              refresh: { ...refresh },
            }
          }),
          (one) => one.replies.length > 0,
        )
        const [reply] = seen.replies
        assert.strictEqual(reply?.agentId, rotate ? 'claude-code' : 'codex')
        if (account !== undefined) assert.strictEqual(reply?.accountId, account.id)
        assert.include(reply?.content ?? '', 'Is the checkout slow?')
        assert.strictEqual(refresh.failures, fail ? 1 : 0)
        assert.strictEqual(refresh.fetches, move ? 3 : fail ? 2 : 1)
      }).pipe(
        Effect.provide(
          Queries.layer.pipe(
            Layer.provideMerge(
              runtime(
                ':memory:',
                {
                  // Count the refreshes the replacement waited for, before its own turn can start another.
                  promptAsked: () => {
                    refresh.watch = false
                  },
                },
                {
                  each: {
                    'claude-code@usual': {
                      outOfUsage: {
                        until: Date.now() + 3_600_000,
                        beforeLimit: async () => {
                          refresh.watch = true
                        },
                      },
                    },
                  },
                },
              ),
            ),
          ),
        ),
        Effect.ensuring(
          Effect.sync(() => {
            refresh.watch = false
            releaseRetry()
          }),
        ),
      )
    },
  )

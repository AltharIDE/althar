import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { childEnvironment, type SessionOptions } from '@althar/provider-adapters'
import { afterEach, assert, describe, it, vi } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import * as Runtime from '../../../src/runtime'
import { AgentTelemetry } from '../../../src/store/instance/agentTelemetry'
import { type AgentEntry, Agents } from '../../../src/store/instance/config'

/*
 * The person's switch for the agents' telemetry, and what the runtime starts each agent with, as its sessions, models'
 * listing and permission judge take it (`transport`): off by default, in a profile from before the switch too. What each
 * agent's own entry starts is provider-adapters' `telemetry.test.ts`.
 */

afterEach(() => vi.unstubAllEnvs())

const folder = () => mkdtempSync(join(tmpdir(), 'althar-telemetry-'))

/** The app's own runtime, with the registry's agents, over a profile. */
const real = (database: string) =>
  Runtime.layer({
    database,
    appVersion: '0.1.0',
    deviceName: 'Test Mac',
    worktreeRoot: folder(),
    agentSearch: { env: {}, dirs: [] },
  })

/** How a session of each role is started: a lead's or a helper's, the coordinator's or the judge's, and a review's lead's, offline too. */
const ROLES: Readonly<Record<string, SessionOptions>> = {
  lead: { web: true },
  reader: {},
  review: { untrusted: true },
  offline: { untrusted: true, offline: true },
}
/** What an agent's process is started with in every role, in an account's home of its own. */
const startedWith = (agent: AgentEntry, home: Readonly<Record<string, string>> = {}) =>
  Object.entries(ROLES).flatMap(([role, options]) => {
    const transport = agent.transport(folder(), home, options)
    return transport._tag === 'Process' ? [{ role, env: childEnvironment(transport.spec) }] : []
  })

const CLAUDE = { DISABLE_TELEMETRY: '1', DISABLE_ERROR_REPORTING: '1', CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY: '1' }
const analytics = (env: Readonly<Record<string, string>>) => JSON.parse(env.CODEX_CONFIG ?? '{}') as Readonly<Record<string, unknown>>

describe('the person’s switch for the agents’ telemetry', () => {
  it.live('is off until they turn it on, for every role, from each agent’s next start, and is kept', () =>
    Effect.gen(function* () {
      const database = join(folder(), 'althar.sqlite')
      const home = { CODEX_HOME: folder(), CLAUDE_CONFIG_DIR: folder() }
      const sends = Effect.gen(function* () {
        const agents = yield* Agents
        const claude = startedWith(yield* agents.get('claude-code'), home)
        const codex = startedWith(yield* agents.get('codex'), home)
        assert.lengthOf(claude, 4)
        const quiet = [
          ...claude.map(({ env }) => Object.entries(CLAUDE).every(([name, value]) => env[name] === value)),
          ...codex.map(({ env }) => analytics(env)['analytics.enabled'] === false),
        ]
        // Codex's joins what its config carries already.
        for (const { env } of codex) assert.isFalse(analytics(env)['features.multi_agent'])
        assert.lengthOf(new Set(quiet), 1)
        return !quiet[0]
      })
      yield* Effect.gen(function* () {
        assert.isFalse((yield* AgentTelemetry).on())
        assert.isFalse(yield* sends)
        yield* (yield* AgentTelemetry).set(true)
        assert.isTrue(yield* sends)
      }).pipe(Effect.provide(real(database)))
      yield* Effect.gen(function* () {
        assert.isTrue(yield* sends)
        yield* (yield* AgentTelemetry).set(false)
        assert.isFalse(yield* sends)
        const sql = yield* SqlClient.SqlClient
        assert.deepStrictEqual(yield* sql`SELECT key FROM settings WHERE key = 'agent_telemetry'`, [])
      }).pipe(Effect.provide(real(database)))
    }),
  )

  it.live('never sends over DO_NOT_TRACK where Althar started, or over an agent’s own opt-out', () =>
    Effect.gen(function* () {
      vi.stubEnv('DO_NOT_TRACK', '1')
      yield* Effect.gen(function* () {
        const telemetry = yield* AgentTelemetry
        yield* telemetry.set(true)
        assert.isTrue(telemetry.on() && telemetry.held)
        assert.isFalse(telemetry.sends())
        for (const { env, role } of startedWith(yield* (yield* Agents).get('claude-code'), { CLAUDE_CONFIG_DIR: folder() }))
          assert.deepInclude(env, { ...CLAUDE, DO_NOT_TRACK: '1' }, role)
      }).pipe(Effect.provide(real(':memory:')))

      vi.stubEnv('DO_NOT_TRACK', '')
      vi.stubEnv('DISABLE_ERROR_REPORTING', '1')
      // The coordinator and a review's lead load no settings file, so an opt-out kept in the account's is handed to them.
      const home = folder()
      writeFileSync(join(home, 'settings.json'), JSON.stringify({ env: { DISABLE_TELEMETRY: '1', ANTHROPIC_API_KEY: 'never' } }))
      yield* Effect.gen(function* () {
        yield* (yield* AgentTelemetry).set(true)
        for (const { env, role } of startedWith(yield* (yield* Agents).get('claude-code'), { CLAUDE_CONFIG_DIR: home })) {
          assert.deepInclude(env, { DISABLE_TELEMETRY: '1', DISABLE_ERROR_REPORTING: '1' }, role)
          assert.notProperty(env, 'CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY')
          assert.notProperty(env, 'ANTHROPIC_API_KEY')
        }
      }).pipe(Effect.provide(real(':memory:')))
    }),
  )
})

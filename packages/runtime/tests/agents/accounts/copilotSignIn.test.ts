import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { until } from '@althar/testing/effect'
import { connect } from '@althar/provider-adapters'
import { describe, expect, it } from '@effect/vitest'
import { Duration, Effect, Layer, Stream } from 'effect'
import { TestClock } from 'effect/testing'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { AccountSignIns, NoSignInHere } from '../../../src/agents/accounts/accountSignIns'
import { Agents } from '../../../src/store/instance/config'
import * as Runtime from '../../../src/runtime'
import { Secrets, SecretsUnavailable } from '../../../src/connections/secrets'
import { SignIns } from '../../../src/agents/accounts/signIns'
import { Sessions } from '../../../src/sessions/sessions'
import { Policies } from '../../../src/policy/policies'
import { Instance } from '../../../src/store/instance/instance'
import { fakeConnectors, items, onTestClock, task, turns } from '../../support/support'

const fixture = (
  withCommand: boolean | string = false,
  options: {
    failure?: 'copilot' | 'keyring' | 'storage' | 'defect' | 'remove'
    openBrowser?: boolean
    noApp?: boolean
    enterpriseApps?: Readonly<Record<string, string>>
  } = {},
) => {
  const root = mkdtempSync(join(tmpdir(), 'althar-copilot-'))
  const kept = new Map<string, string>()
  const opened: string[] = []
  const calls: string[] = []
  const bodies: string[] = []
  const prompted = new Set<string>()
  const layer = Runtime.layer({
    database: ':memory:',
    appVersion: '0.0.0-test',
    deviceName: 'Test computer',
    worktreeRoot: join(root, 'worktrees'),
    accountsRoot: join(root, 'accounts'),
    ...(options.noApp ? { clientIds: { github: 'althar-github-app' } } : { copilotClientId: 'althar-test-app' }),
    ...(options.enterpriseApps === undefined ? {} : { copilotEnterpriseClientIds: options.enterpriseApps }),
    ...(options.openBrowser === false
      ? {}
      : {
          openUrl: (url: string) =>
            Effect.sync(() => {
              opened.push(url)
              return true
            }),
        }),
    fetch: async (url, input) => {
      calls.push(url)
      bodies.push(typeof input?.body === 'string' ? input.body : '')
      if (url.endsWith('/login/device/code'))
        return Response.json({
          device_code: 'test-device',
          user_code: 'ABCD-1234',
          verification_uri: `https://${new URL(url).hostname}/login/device`,
          expires_in: 900,
          interval: 1,
        })
      if (url.endsWith('/login/oauth/access_token')) return Response.json({ access_token: 'test-token', scope: 'read:user' })
      if (url.endsWith('/copilot_internal/user')) return Response.json({ chat_enabled: options.failure !== 'copilot' })
      if (url.endsWith('/models'))
        return Response.json({
          data: [
            {
              id: 'model',
              name: 'Model',
              capabilities: { supports: { tool_calls: true }, limits: { max_prompt_tokens: 128_000, max_output_tokens: 4096 } },
            },
          ],
        })
      throw new Error(`Unexpected test URL: ${url}`)
    },
    agents: Layer.succeed(
      Agents,
      Agents.from(
        Agents.fromRegistry(undefined, undefined, () => ({
          models: async () => [{ id: 'model', name: 'Model', context: 128_000, output: 4096, images: true }],
          complete: async (request) => {
            if (withCommand && !prompted.has(request.sessionId)) {
              prompted.add(request.sessionId)
              return {
                text: '',
                tools: [
                  {
                    id: 'native-command',
                    name: 'run_command',
                    input: { command: typeof withCommand === 'string' ? withCommand : 'echo native-command' },
                  },
                ],
              }
            }
            return { text: 'Ready', tools: [] }
          },
        })).list.filter((entry) => entry.definition.id === 'copilot-direct'),
      ),
    ),
    secrets:
      options.failure === undefined || options.failure === 'copilot'
        ? Secrets.memory(kept)
        : Layer.succeed(
            Secrets,
            Secrets.of({
              get: () => Effect.succeed(null),
              set: () =>
                options.failure === 'remove'
                  ? Effect.void
                  : options.failure === 'defect'
                    ? Effect.die(new Error('Internal storage defect'))
                    : Effect.fail(
                        new SecretsUnavailable({
                          reason:
                            options.failure === 'keyring'
                              ? 'Unlock your keychain and try again.'
                              : 'Internal storage path must not be shown.',
                          ...(options.failure === 'keyring' ? { keyring: true } : {}),
                        }),
                      ),
              remove: () =>
                options.failure === 'remove' ? Effect.fail(new SecretsUnavailable({ reason: 'Storage refused removal.' })) : Effect.void,
            }),
          ),
    connectors: fakeConnectors({}),
  })
  return { layer, kept, opened, calls, bodies, root }
}

describe('native Copilot sign-in in the runtime', () => {
  it.live('requires Althar sign-in when no native account provider is connected, without launching an external engine', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const cwd = mkdtempSync(join(tmpdir(), 'althar-native-no-auth-'))
        const entry = Agents.fromRegistry().list.find((entry) => entry.definition.native === 'copilot')
        if (!entry) throw new Error('Missing native Copilot')
        const transport = entry.transport(cwd)
        expect(transport._tag).toBe('InProcess')
        const connection = yield* connect({ transport, onPermission: () => Effect.die(new Error('No tools should run while signed out.')) })
        const error = yield* Effect.flip(connection.newSession({ cwd, mode: 'ask' }))
        expect(JSON.stringify(error)).toContain('authentication required. Sign in through Althar.')
      }),
    ),
  )

  it.effect.each([
    ['copilot', 'This account does not have Copilot Chat access.'],
    ['keyring', 'Unlock your keychain and try again.'],
    ['storage', 'Althar could not keep this sign-in securely. Try again.'],
    ['defect', 'Althar could not complete Copilot sign-in. Try again.'],
  ] as const)('shows an actionable sign-in failure after %s fails, without exposing internal storage details', ([failure, message]) => {
    const { layer, kept } = fixture(false, { failure })
    return Effect.gen(function* () {
      const account = yield* (yield* Accounts).add({ agentId: 'copilot-direct', name: 'Work' })
      const signing = yield* AccountSignIns
      const { flowId } = yield* signing.start({ accountId: account.id, way: 'browser' })
      yield* until(signing.get(flowId), (state) => state.state === 'device')
      yield* TestClock.adjust(Duration.seconds(1))
      const state = yield* until(signing.get(flowId), (state) => state.state === 'failed')
      expect(state).toMatchObject({ state: 'failed', message: expect.stringContaining(message) })
      expect(JSON.stringify(state)).not.toContain('Internal storage')
      expect(kept.size).toBe(0)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('replaces a pending device flow and still offers its code when opening a browser is unavailable', () => {
    const { layer, calls, opened } = fixture(false, { openBrowser: false })
    return Effect.gen(function* () {
      const account = yield* (yield* Accounts).add({ agentId: 'copilot-direct', name: 'Work' })
      const signing = yield* AccountSignIns
      expect(yield* Effect.flip(signing.start({ accountId: account.id, way: 'device' }))).toBeInstanceOf(NoSignInHere)
      const first = yield* signing.start({ accountId: account.id, way: 'browser' })
      yield* until(signing.get(first.flowId), (state) => state.state === 'device')
      const second = yield* signing.start({ accountId: account.id, way: 'browser' })
      expect(second.flowId).not.toBe(first.flowId)
      expect(yield* until(signing.get(second.flowId), (state) => state.state === 'device')).toMatchObject({
        code: 'ABCD-1234',
        page: 'https://github.com/login/device',
      })
      expect(yield* signing.get(first.flowId)).toMatchObject({ state: 'failed' })
      yield* signing.cancel(second.flowId)
      yield* TestClock.adjust(Duration.seconds(5))
      expect(opened).toEqual([])
      expect(calls.some((url) => url.endsWith('/login/oauth/access_token'))).toBe(false)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('keeps an account removable when deleting its secure credential fails, and explains how to retry', () => {
    const { layer } = fixture(false, { failure: 'remove' })
    return Effect.gen(function* () {
      const accounts = yield* Accounts
      const account = yield* accounts.add({ agentId: 'copilot-direct', name: 'Work' })
      expect(yield* Effect.flip(accounts.remove(account.id))).toMatchObject({
        _tag: 'SignOutFailed',
        line: 'Remove this account again in Althar.',
      })
      expect((yield* accounts.get(account.id)).name).toBe('Work')
    }).pipe(Effect.provide(layer))
  })

  it.effect('removes a retired engine’s usual account directly, even before it has been listed and migrated', () => {
    const { layer } = fixture()
    return Effect.gen(function* () {
      const accounts = yield* Accounts
      const account = yield* accounts.add({ agentId: 'copilot-direct', name: 'Previous account' })
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE agent_accounts SET home = NULL WHERE id = ${account.id}`
      yield* accounts.remove(account.id)
      expect(yield* accounts.of('copilot-direct')).toEqual([])
    }).pipe(Effect.provide(layer))
  })

  it.effect('never signs in with Althar’s GitHub App, whose tokens Copilot doesn’t take, where it has no app of its own', () => {
    const { layer, calls } = fixture(false, { noApp: true })
    return Effect.gen(function* () {
      const account = yield* (yield* Accounts).add({ agentId: 'copilot-direct', name: 'Work' })
      const signing = yield* AccountSignIns
      const { flowId } = yield* signing.start({ accountId: account.id, way: 'browser' })
      const state = yield* until(signing.get(flowId), (now) => now.state === 'failed' || now.state === 'device')
      expect(JSON.stringify(state)).toContain('Copilot sign-in is not available in this build.')
      expect(calls).toEqual([])
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.live('carries Althar’s Git guards into native shell commands and removes personal configuration for untrusted reviews', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const cwd = mkdtempSync(join(tmpdir(), 'althar-native-git-'))
        for (const untrusted of [false, true]) {
          let result = ''
          let count = 0
          const entry = Agents.fromRegistry(undefined, undefined, () => ({
            models: async () => [{ id: 'test', name: 'Test', context: 32_000, output: 4096, images: false }],
            complete: async (request) => {
              if (++count === 1)
                return {
                  text: '',
                  tools: [
                    {
                      id: 'git-guard',
                      name: 'run_command',
                      input: { command: 'git config --get branch.autoSetupMerge && git config --get safe.bareRepository' },
                    },
                  ],
                }
              const content = request.messages.at(-1)?.content
              result =
                typeof content === 'string'
                  ? content
                  : (content?.flatMap((part) => (part.type === 'text' ? [part.text] : [])).join('\n') ?? '')
              return { text: 'Checked.', tools: [] }
            },
          })).list.find((entry) => entry.definition.native === 'copilot')
          if (!entry) throw new Error('Missing native Copilot')
          const connection = yield* connect({
            transport: entry.transport(cwd, {}, { untrusted }),
            onPermission: () => Effect.succeed({ decision: 'allow' as const }),
          })
          const session = yield* connection.newSession({ cwd, mode: 'ask' })
          yield* Stream.runDrain(session.prompt('Check Git settings.'))
          expect(result).toContain('false')
          if (untrusted) expect(result).toContain('explicit')
        }
      }),
    ),
  )

  it.effect('has no external default account and leaves none behind after removal', () => {
    const { layer } = fixture()
    return Effect.gen(function* () {
      const accounts = yield* Accounts
      expect(yield* accounts.of('copilot-direct')).toEqual([])
      expect(yield* (yield* SignIns).of('copilot-direct')).toBe('signed_out')
      const account = yield* accounts.add({ agentId: 'copilot-direct', name: 'Personal' })
      yield* accounts.remove(account.id)
      expect(yield* accounts.of('copilot-direct')).toEqual([])
    }).pipe(Effect.provide(layer))
  })

  it.effect('keeps the retired engine account’s identity while making it removable, without adopting its credentials', () => {
    const { layer, root, kept } = fixture()
    return Effect.gen(function* () {
      const accounts = yield* Accounts
      const account = yield* accounts.add({ agentId: 'copilot-direct', name: 'Existing work account' })
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE agent_accounts SET home = NULL WHERE id = ${account.id}`
      const [migrated] = yield* accounts.of('copilot-direct')
      expect(migrated).toMatchObject({
        id: account.id,
        name: 'Existing work account',
        home: join(root, 'accounts', 'copilot-direct-usual'),
      })
      expect(kept.size).toBe(0)
      expect(yield* (yield* SignIns).of('copilot-direct')).toBe('signed_out')
      yield* accounts.remove(account.id)
      expect(yield* accounts.of('copilot-direct')).toEqual([])
    }).pipe(Effect.provide(layer))
  })
  it.effect('runs a task through Althar’s native transport and session supervisor', () => {
    const { layer } = fixture(true)
    return Effect.gen(function* () {
      const account = yield* (yield* Accounts).add({ agentId: 'copilot-direct', name: 'Work' })
      const signing = yield* AccountSignIns
      const { flowId } = yield* signing.start({ accountId: account.id, way: 'browser' })
      yield* until(signing.get(flowId), (state) => state.state === 'device')
      yield* TestClock.adjust(Duration.seconds(1))
      yield* until(signing.get(flowId), (state) => state.state === 'done')
      const { task: created, project } = yield* task('Check the native Copilot connection')
      yield* (yield* Policies).set(project.projectId, { allowEverything: true }, (yield* Instance).personId)
      yield* (yield* Sessions).start({ threadId: created.threadId, agentId: 'copilot-direct' })
      yield* until(turns(created.threadId), (all) => all.some((turn) => turn.state === 'completed'))
      expect((yield* items(created.threadId)).some((item) => item.kind === 'agent_message' && item.content.text === 'Ready')).toBe(true)
      const sql = yield* SqlClient.SqlClient
      const processes = yield* sql<{ state: string; pid: number | null; purpose: string }>`
        SELECT p.state, p.pid, p.purpose FROM processes p JOIN provider_sessions s ON s.id = p.provider_session_id
        WHERE s.thread_id = ${created.threadId}`
      expect(processes).toHaveLength(1)
      expect(processes[0]).toMatchObject({ state: 'exited', purpose: 'other' })
      expect(processes[0]?.pid).toBeGreaterThan(0)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.live('stops an active native command and records its owned process as killed', () => {
    const { layer } = fixture(`${process.platform === 'win32' ? '' : 'exec '}node -e "setInterval(() => {}, 1000)"`)
    return Effect.gen(function* () {
      const account = yield* (yield* Accounts).add({ agentId: 'copilot-direct', name: 'Work' })
      const signing = yield* AccountSignIns
      const { flowId } = yield* signing.start({ accountId: account.id, way: 'browser' })
      yield* until(signing.get(flowId), (state) => state.state === 'done')
      const { task: created, project } = yield* task('Stop a native command')
      yield* (yield* Policies).set(project.projectId, { allowEverything: true }, (yield* Instance).personId)
      const sessions = yield* Sessions
      yield* sessions.start({ threadId: created.threadId, agentId: 'copilot-direct' })
      const sql = yield* SqlClient.SqlClient
      const children = sql<{ state: string; endedAt: string | null; signal: string | null }>`
        SELECT p.state, p.ended_at, p.signal FROM processes p JOIN provider_sessions s ON s.id = p.provider_session_id
        WHERE s.thread_id = ${created.threadId}`
      yield* until(children, (rows) => rows.some((row) => row.state === 'running'))
      yield* sessions.stop(created.threadId)
      const stopped = yield* until(children, (rows) => rows.some((row) => row.state === 'killed'))
      expect(stopped).toHaveLength(1)
      expect(stopped[0]?.endedAt).not.toBeNull()
      expect(stopped[0]?.signal).not.toBe('none')
    }).pipe(Effect.provide(layer))
  })
  it.effect('owns the device flow and stores the selected account securely without an external engine', () => {
    const { layer, kept, opened } = fixture()
    return Effect.gen(function* () {
      const accounts = yield* Accounts
      const account = yield* accounts.add({ agentId: 'copilot-direct', name: 'Work' })
      expect(accounts.env(account)).toEqual({ ALTHAR_COPILOT_ACCOUNT: account.id })
      const signIns = yield* AccountSignIns
      const { flowId } = yield* signIns.start({ accountId: account.id, way: 'browser' })
      expect(yield* until(signIns.get(flowId), (state) => state.state === 'device')).toMatchObject({
        state: 'device',
        code: 'ABCD-1234',
        page: 'https://github.com/login/device',
      })
      yield* TestClock.adjust(Duration.seconds(1))
      expect(yield* until(signIns.get(flowId), (state) => state.state === 'done')).toMatchObject({
        state: 'done',
        plan: 'Copilot subscription',
      })
      expect(opened).toEqual(['https://github.com/login/device'])
      expect((yield* (yield* SignIns).account(account, true)).status).toBe('signed_in')
      expect(kept.has(`copilot-${account.id}`)).toBe(true)
      yield* accounts.remove(account.id)
      expect(kept.has(`copilot-${account.id}`)).toBe(false)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('validates the enterprise address and cancels the selected flow without keeping credentials', () => {
    const { layer, kept, calls, opened, bodies } = fixture(false, { enterpriseApps: { 'company.ghe.com': 'althar-enterprise-app' } })
    return Effect.gen(function* () {
      const account = yield* (yield* Accounts).add({ agentId: 'copilot-direct', name: 'Work' })
      const signIns = yield* AccountSignIns
      expect(yield* Effect.flip(signIns.start({ accountId: account.id, way: 'browser', host: 'http://wrong.example' }))).toBeInstanceOf(
        NoSignInHere,
      )
      const { flowId } = yield* signIns.start({ accountId: account.id, way: 'browser', host: 'https://Company.GHE.com/' })
      expect(yield* until(signIns.get(flowId), (state) => state.state === 'device')).toMatchObject({
        page: 'https://company.ghe.com/login/device',
      })
      expect(bodies[0]).toContain('client_id=althar-enterprise-app')
      yield* signIns.cancel(flowId)
      yield* TestClock.adjust(Duration.seconds(5))
      expect(yield* signIns.get(flowId)).toMatchObject({ state: 'failed' })
      expect(opened).toEqual(['https://company.ghe.com/login/device'])
      expect(calls.some((url) => url.endsWith('/login/oauth/access_token'))).toBe(false)
      expect(kept.size).toBe(0)
    }).pipe(Effect.provide(layer), onTestClock)
  })
})

import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { Api, clientProtocol } from '@althar/contracts'
import { Agents } from '@althar/runtime'
import { authenticateApiClient, LocalApiEndpoint, openApiSocket } from '@althar/transport-node'
import { agents as registry } from '@althar/provider-adapters'
import { fakeAgent, codexLikeMeanings } from '@althar/provider-adapters/testing'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Exit, Fiber, Layer, Schema, Scope } from 'effect'
import { RpcClient } from 'effect/rpc'

import { initializeWorkspace, serveWorkspace, type WorkspaceReady, type HostDependencies } from '../../src/workspace/workspace'
import { parseOptions } from '../../src/config/options'
import { hostStatus } from '../../src/service/status'
import { temporary } from '../support'

const fixture = () => {
  const root = temporary()
  const repo = join(root, 'source')
  execFileSync('git', ['init', '-b', 'main', repo], { stdio: 'ignore' })
  execFileSync(
    'git',
    ['-c', 'user.name=Host Fixture', '-c', 'user.email=balazs@otakomaiya.com', 'commit', '--allow-empty', '-m', 'Initial'],
    { cwd: repo, stdio: 'ignore' },
  )
  const options = parseOptions(
    ['init', '--profile', join(root, 'profile'), '--key-file', join(root, 'keys/master'), '--project', repo],
    {},
    root,
  )
  return {
    root,
    options,
    dependencies: {
      agents: Layer.succeed(Agents, Agents.from([])),
      agentConfigs: { homeDir: join(root, 'agent-home'), folder: join(root, 'agent-sync') },
    },
  }
}
const start = (options: ReturnType<typeof fixture>['options'], dependencies: HostDependencies) =>
  Effect.gen(function* () {
    const ready = yield* Deferred.make<WorkspaceReady, unknown>()
    const fiber = yield* Effect.forkScoped(
      serveWorkspace(options, (value) => Effect.asVoid(Deferred.succeed(ready, value)), dependencies).pipe(
        Effect.catchCause((cause) => Effect.andThen(Deferred.failCause(ready, cause), Effect.failCause(cause))),
      ),
    )
    return { fiber, info: yield* Deferred.await(ready) }
  })
const client = (profile: string) =>
  Effect.gen(function* () {
    const endpoint = Schema.decodeUnknownSync(LocalApiEndpoint)(JSON.parse(readFileSync(join(profile, 'api/endpoint.json'), 'utf8')))
    const port = yield* openApiSocket(endpoint.address)
    yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })
    const protocol = yield* Layer.build(clientProtocol(port))
    return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
  })

describe('a persistent headless workspace', () => {
  it.live('keeps serving after clients leave, preserves identity and work on restart, and releases the single-writer lock', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { options, dependencies } = fixture()
        const initialized = yield* initializeWorkspace(options, dependencies)
        const workspace = yield* start(options, dependencies)
        assert.strictEqual(workspace.info.workspaceId, initialized.workspaceId)
        assert.strictEqual((yield* hostStatus(options.profile)).workspaceId, initialized.workspaceId)
        const busy = yield* Effect.flip(initializeWorkspace({ ...options, projects: [] }, dependencies))
        assert.strictEqual(busy._tag, 'DatabaseInUse')
        const scope = yield* Scope.make()
        const api = yield* Effect.gen(function* () {
          const endpoint = Schema.decodeUnknownSync(LocalApiEndpoint)(
            JSON.parse(readFileSync(join(options.profile, 'api/endpoint.json'), 'utf8')),
          )
          const port = yield* openApiSocket(endpoint.address)
          yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })
          const protocol = yield* Layer.build(clientProtocol(port))
          return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
        }).pipe(Scope.provide(scope))
        const projectId = initialized.projects[0]
        if (projectId === undefined) throw new Error('Missing provisioned project')
        assert.strictEqual((yield* hostStatus(options.profile, false, projectId)).workspaceId, initialized.workspaceId)
        const unknownProject = yield* Effect.flip(hostStatus(options.profile, false, `proj_${'0'.repeat(32)}`))
        assert.strictEqual(unknownProject.code, 'InvalidConfig')
        const task = yield* api.CreateTask({ commandId: `cmd_${'1'.repeat(32)}`, projectId, title: 'Work persists' })
        yield* Scope.close(scope, Exit.void)
        assert.strictEqual((yield* hostStatus(options.profile)).state, 'ready')
        yield* Fiber.interrupt(workspace.fiber)
        assert.isFalse(existsSync(join(options.profile, 'api/endpoint.json')))
        const resumed = yield* start(options, dependencies)
        assert.strictEqual(resumed.info.workspaceId, workspace.info.workspaceId)
        const endpoint = Schema.decodeUnknownSync(LocalApiEndpoint)(
          JSON.parse(readFileSync(join(options.profile, 'api/endpoint.json'), 'utf8')),
        )
        const port = yield* openApiSocket(endpoint.address)
        yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })
        const protocol = yield* Layer.build(clientProtocol(port))
        const again = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
        const restored = yield* again.GetThread({ threadId: task.threadId })
        assert.strictEqual(restored.task.title, 'Work persists')
      }),
    ),
  )

  it.live('signs a window in to GitHub and GitLab by a code typed in any browser, and never by Linear’s or Trello’s loopback', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { options, dependencies } = fixture()
        // The ids as a release gives them, read by the workspace itself, which the workspace's environment would override.
        const given = {
          ALTHAR_GITHUB_CLIENT_ID: 'Iv23.fake-github',
          ALTHAR_GITLAB_CLIENT_ID: 'fake-gitlab',
          ALTHAR_LINEAR_CLIENT_ID: 'fake-linear',
          ALTHAR_TRELLO_CLIENT_ID: 'fake-trello',
        }
        const before = Object.fromEntries(Object.keys(given).map((name) => [name, process.env[name]]))
        yield* Effect.acquireRelease(
          Effect.sync(() => Object.assign(process.env, given)),
          () =>
            Effect.sync(() => {
              for (const [name, value] of Object.entries(before)) {
                if (value === undefined) delete process.env[name]
                else process.env[name] = value
              }
            }),
        )
        const asked: Array<string> = []
        const answers: Readonly<Record<string, unknown>> = {
          'https://github.com/login/device/code': {
            device_code: 'gh-device',
            user_code: 'WDJB-MJHT',
            verification_uri: 'https://github.com/login/device',
            expires_in: 900,
            interval: 0,
          },
          'https://github.com/login/oauth/access_token': { access_token: 'ghu_home', refresh_token: 'ghr_home', expires_in: 28_800 },
          'https://api.github.com/user': { id: 5, login: 'you', name: 'You' },
          'https://gitlab.com/oauth/authorize_device': {
            device_code: 'gl-device',
            user_code: 'GLAB-CODE',
            verification_uri: 'https://gitlab.com/oauth/device',
            verification_uri_complete: 'https://gitlab.com/oauth/device?user_code=GLAB-CODE',
            expires_in: 900,
            interval: 0,
          },
          'https://gitlab.com/oauth/token': { access_token: 'glo_home', refresh_token: 'glr_home', expires_in: 7200 },
          'https://gitlab.com/api/v4/user': { id: 9, username: 'you', name: 'You' },
        }
        yield* initializeWorkspace(options, dependencies)
        yield* start(options, {
          ...dependencies,
          fetch: async (url: string) => {
            asked.push(url)
            const answer = answers[url.replace(/\?.*$/, '')]
            return answer === undefined ? Response.json({ message: 'Not Found' }, { status: 404 }) : Response.json(answer)
          },
        })
        const api = yield* client(options.profile)
        const offered = Object.fromEntries((yield* api.ListConnections()).products.map((option) => [option.product, option.browserSignIn]))
        assert.deepInclude(offered, { github: true, gitlab: true, linear: false, trello: false })

        // Each code as the window shows it, approved elsewhere: the connection made, kept on the workspace, and working there.
        const signIn = (product: 'github' | 'gitlab', commandId: string) =>
          Effect.gen(function* () {
            const started = yield* api.StartSignIn({ commandId, product })
            const [state] = yield* until(
              Effect.map(
                Effect.suspend(() => api.GetSignIn({ flowId: started.flowId })),
                (one) => [one],
              ),
              (states) => states[0]?.state !== 'waiting',
            )
            assert.strictEqual(state?.state, 'done')
            const connectionId = state?.state === 'done' ? state.connectionId : ''
            const check = yield* api.CheckConnection({ connectionId })
            assert.deepInclude(check.lines[0], { need: 'account', state: 'ok', fact: 'you' })
            return started
          })
        const github = yield* signIn('github', `cmd_${'2'.repeat(32)}`)
        assert.deepInclude(github, { kind: 'device', userCode: 'WDJB-MJHT', verificationUri: 'https://github.com/login/device' })
        const gitlab = yield* signIn('gitlab', `cmd_${'3'.repeat(32)}`)
        assert.deepInclude(gitlab, {
          kind: 'device',
          userCode: 'GLAB-CODE',
          verificationUri: 'https://gitlab.com/oauth/device?user_code=GLAB-CODE',
        })
        assert.deepStrictEqual(
          (yield* api.ListConnections()).connections.map((one) => [one.product, one.auth, one.state, one.account.login]),
          [
            ['github', 'device_flow', 'ready', 'you'],
            ['gitlab', 'device_flow', 'ready', 'you'],
          ],
        )
        assert.includeMembers(asked, ['https://github.com/login/oauth/access_token', 'https://gitlab.com/oauth/token'])
      }),
    ),
  )

  it.live('fails closed before publishing an endpoint when the encryption key is wrong', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { options, dependencies } = fixture()
        yield* initializeWorkspace(options, dependencies)
        const original = readFileSync(options.keyFile)
        writeFileSync(options.keyFile, Buffer.alloc(32, 9))
        const error = yield* Effect.flip(serveWorkspace(options, () => Effect.die('reported ready with the wrong key'), dependencies))
        assert.strictEqual(error._tag, 'HostError')
        assert.isFalse(existsSync(join(options.profile, 'api/endpoint.json')))
        writeFileSync(options.keyFile, original)
        yield* start(options, dependencies)
      }),
    ),
  )

  it.live('keeps an agent turn alive after its client disconnects and retains the result across restart', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const at = fixture()
        let waiting = false
        let released = false
        const agents = Layer.succeed(
          Agents,
          Agents.from([
            {
              definition: {
                id: 'codex',
                name: 'Host fixture',
                source: 'bundled',
                launch: () => ({ command: process.execPath, args: ['-e', ''] }),
                modes: { ask: 'ask', readOnly: 'read-only', reader: 'read-only' },
                options: { mode: 'mode', model: 'model', effort: 'effort' },
                signIn: {
                  status: () => ({ command: process.execPath, args: ['-e', 'process.stdout.write("signed-in")'] }),
                  read: () => true,
                  paidBy: () => 'plan',
                  login: 'fixture-only',
                },
                home: { variable: 'HOST_FIXTURE_HOME', usual: () => join(at.root, 'provider'), shared: () => [] },
                permissions: codexLikeMeanings,
                ownHelpers: { off: true, how: 'Fixture', kept: 'None' },
                skills: null,
                knownGaps: [],
                // Codex's ways, whose id it takes.
                strategy: registry.codex.strategy,
              },
              transport: () => ({
                _tag: 'InProcess',
                agent: fakeAgent({
                  holds: {
                    has: (marker) => marker === '[answers-after:5s]',
                    open: () => {
                      released = true
                    },
                    opened: () => {
                      waiting = true
                      return released
                    },
                  },
                }),
              }),
            },
          ]),
        )
        const dependencies = { ...at.dependencies, agents }
        const initialized = yield* initializeWorkspace(at.options, dependencies)
        const host = yield* start(at.options, dependencies)
        const scope = yield* Scope.make()
        const api = yield* client(at.options.profile).pipe(Scope.provide(scope))
        const projectId = initialized.projects[0]
        if (projectId === undefined) throw new Error('Missing provisioned project')
        const task = yield* api.CreateTask({ commandId: `cmd_${'2'.repeat(32)}`, projectId, title: 'Independent work' })
        yield* api.StartSession({ commandId: `cmd_${'3'.repeat(32)}`, threadId: task.threadId, agentId: 'codex' })
        yield* until(api.GetThread({ threadId: task.threadId }), (thread) => thread.session !== null && !thread.session.turnRunning)
        yield* api.Send({
          commandId: `cmd_${'4'.repeat(32)}`,
          threadId: task.threadId,
          body: '[answers-after:5s]',
          disposition: 'after_current',
        })
        yield* until(
          Effect.sync(() => waiting),
          Boolean,
        )
        yield* Scope.close(scope, Exit.void)
        released = true
        const reconnectedScope = yield* Scope.make()
        const reconnected = yield* client(at.options.profile).pipe(Scope.provide(reconnectedScope))
        const finished = yield* until(
          reconnected.GetThread({ threadId: task.threadId }),
          (thread) =>
            thread.session !== null &&
            !thread.session.turnRunning &&
            thread.items.some((item) => 'text' in item.content && item.content.text?.startsWith('Looked into it:')),
        )
        assert.isFalse(finished.session?.turnRunning)
        yield* Scope.close(reconnectedScope, Exit.void)
        yield* Fiber.interrupt(host.fiber)
        yield* start(at.options, dependencies)
        const restored = yield* (yield* client(at.options.profile)).GetThread({ threadId: task.threadId })
        assert.isTrue(restored.items.some((item) => 'text' in item.content && item.content.text?.startsWith('Looked into it:')))
      }),
    ),
  )
})
